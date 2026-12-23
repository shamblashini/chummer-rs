//! The campaign authority: the GM's copy of every character, which decides
//! the order of all changes.
//!
//! [`Authority`] is plain data and synchronous: no networking, no clock
//! except the one it is given, so it can be tested directly and driven by
//! any transport (the authority server's [`crate::hub::CampaignHub`]).
//!
//! Per character it keeps the live [`Character`], its version (commands
//! applied), the hash of its canonical form, a window of the last
//! [`LOG_WINDOW`] log entries (with the hash after each, so a client's base
//! can be checked and short pushes sent) and the outcome of the last
//! [`SEEN_LIMIT`] operation ids (so a resubmitted or replayed command runs
//! once and gets the same answer). The window is the compaction: older
//! entries are dropped, and a client further behind gets a snapshot.
//!
//! Submitting ([`Authority::submit`]): each command runs on the current
//! state. When the client's base is the current version this is a plain
//! apply; otherwise it is the rebase of the design (commands are intents:
//! "raise Pistols" still works after the GM gave karma). A command the
//! engine refuses (not enough karma any more) is rejected with the reason.
//! Nothing is refused for being "not allowed": the only access rule is
//! that a player submits for their own characters.
//!
//! Dice rolls ([`Authority::submit_rolls`], [`Authority::add_gm_roll`])
//! are a log next to the characters, not changes to them: the last
//! [`ROLL_LOG`] are kept, each logged once by its id. Who sees which
//! follows the campaign's [`RollSettings`]: the GM sees every roll, a
//! player sees the GM's open rolls and (when the GM allows it) the other
//! players'. Players keep their own rolls themselves.
//!
//! Rulesets (settings presets): the campaign keeps its own
//! ([`Authority::put_ruleset`], [`Authority::add_rulesets`]), saved with
//! it; nothing outside the campaign changes them. Its characters resolve
//! their preset among them (and the built-ins), here as at every member:
//! each member's membership carries the rulesets its characters and the
//! campaign's rules use, and is sent again as soon as one changes. A write
//! names the version it started from, so an edit made on an old copy is
//! refused instead of overwriting a newer one.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

use chummer_core::campaign::RollSettings;
use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, Rejected};
use chummer_core::dice::{RollRecord, Rng};
use chummer_core::engine::Engine;
use chummer_core::hidden;
use chummer_core::items::bundle;
use chummer_core::settings::{CampaignSource, CharacterSettings, SettingsLibrary};
use std::collections::BTreeSet;

use chummer_net::invite::{CampaignId, InviteId, Role};
use chummer_net::wire::DenyReason;
use chummer_net::{EndpointId, PublicKey};
use serde::{Deserialize, Serialize};

use crate::feed;
use crate::handover;
use crate::invites::{Claim, Invite};
use crate::msg::{CampaignRules, 
    Accepted, Ack, Audience, CharacterId, CharacterInfo, ChatBody, ChatLine, ChatPost, Entry, FeedEntry, GmState, Hash, Have, InviteInfo, MemberInfo, MemberState, Membership, Op, OpId,
    PresetHash, Push, PushBody, RejectedOp, ResyncRequest, RollId, RollReport, ServerMessage, SharedPreset, SubmitBatch, TableRoll,
};
use crate::persist::{self, PersistError};
use crate::side::{Side, StoredSide};

/// Log entries kept per character for incremental pushes.
pub const LOG_WINDOW: usize = 256;

/// Operation ids remembered per character for de-duplication.
pub const SEEN_LIMIT: usize = 20_000;

/// How far ahead of the authority a member's version may claim to be
/// before [`CharState::catch_up`] stops believing it.
const MAX_VERSION_JUMP: u64 = 1 << 32;

/// Entries carried in a snapshot push for the feed.
const RECENT_IN_SNAPSHOT: usize = 20;

/// Dice rolls kept in the roll log (the campaign file keeps as many).
pub const ROLL_LOG: usize = chummer_core::campaign::ROLLS_KEPT;

/// Chat lines kept.
pub const CHAT_LOG: usize = 500;

/// Roll ids remembered for de-duplication. A client resends a roll only
/// until it is answered, so this is far more than ever in flight.
pub const ROLL_SEEN_LIMIT: usize = 10_000;

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A member of the campaign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub role: Role,
    pub name: String,
    /// The invite this member claimed; `None` for members the GM added by
    /// node id (they prove themselves by their node key).
    pub invite: Option<InviteId>,
    /// Unix seconds: the last time this member connected.
    pub last_seen: Option<u64>,
    /// The built-in settings presets the member's app has (from its last
    /// join): those with the GM's content are sent without their XML.
    pub builtins: Vec<PresetHash>,
}

impl Member {
    pub fn new(role: Role, name: impl Into<String>) -> Member {
        Member { role, name: name.into(), invite: None, last_seen: None, builtins: Vec::new() }
    }
}

/// What [`Authority::admit`] let in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted {
    pub role: Role,
    /// The invite's label (or the member's name).
    pub label: String,
    /// This admission claimed an invite (a new member).
    pub claimed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Outcome {
    Accepted(Accepted),
    Rejected(RejectedOp),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LogItem {
    entry: Entry,
    /// The hash after this entry.
    hash: Hash,
}

#[derive(Debug, Clone, Default)]
struct Seen {
    order: VecDeque<OpId>,
    map: HashMap<OpId, Outcome>,
}

impl Seen {
    fn get(&self, id: &OpId) -> Option<&Outcome> {
        self.map.get(id)
    }

    fn insert(&mut self, id: OpId, o: Outcome) {
        if self.map.insert(id, o).is_none() {
            self.order.push_back(id);
        }
        while self.order.len() > SEEN_LIMIT {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            }
        }
    }
}

struct CharState {
    name: String,
    owner: Option<EndpointId>,
    ch: Character,
    version: u64,
    hash: Hash,
    log: VecDeque<LogItem>,
    /// The hash at `version - log.len()`.
    base_hash: Hash,
    /// The character at `version - log.len()`, for reverting entries in
    /// the window; and its snapshot, made on the first save after it moved.
    base: Character,
    base_snapshot: Option<Vec<u8>>,
    seen: Seen,
    /// The last snapshot made, and its version (compressing is slow).
    snapshot: Option<(u64, Vec<u8>)>,
    /// What its player has of it, since something was hidden on it.
    side: Option<Side>,
}

impl CharState {
    fn new(name: String, owner: Option<EndpointId>, ch: Character, engine: &Engine) -> CharState {
        let hash = command::state_hash(&ch);
        let side = hidden::any(&ch).then(|| {
            let mut s = Side::begin(&ch, engine, hash, &[]);
            s.restart();
            s
        });
        CharState { side, name, owner, base: ch.clone(), ch, version: 0, hash, log: VecDeque::new(), base_hash: hash, base_snapshot: None, seen: Seen::default(), snapshot: None }
    }

    fn window_base(&self) -> u64 {
        self.version - self.log.len() as u64
    }

    fn hash_at(&self, v: u64) -> Option<Hash> {
        let base = self.window_base();
        if v == base {
            Some(self.base_hash)
        } else if v > base && v <= self.version {
            Some(self.log[(v - base - 1) as usize].hash)
        } else {
            None
        }
    }

    fn snapshot(&mut self) -> Vec<u8> {
        match &self.snapshot {
            Some((v, b)) if *v == self.version => b.clone(),
            _ => {
                let b = command::snapshot(&self.ch);
                self.snapshot = Some((self.version, b.clone()));
                b
            }
        }
    }

    fn push_log(&mut self, engine: &Engine, item: LogItem) {
        self.log.push_back(item);
        while self.log.len() > LOG_WINDOW {
            let old = self.log.pop_front().expect("not empty");
            // Commands are deterministic: the base moves forward exactly as
            // the live state did.
            if command::apply(&mut self.base, engine, &old.entry.env).is_err() {
                tracing::warn!("the log window's base did not take an entry it applied before");
            }
            self.base_hash = old.hash;
            self.base_snapshot = None;
            if let Some(s) = &mut self.side {
                s.trim();
            }
        }
    }

    /// The hash at version `v` of what a member has: the player's view
    /// (`player`) or the character.
    fn hash_seen(&self, player: bool, v: u64) -> Option<Hash> {
        match self.side.as_ref().filter(|_| player) {
            Some(s) => s.hash_back(usize::try_from(self.version.checked_sub(v)?).ok()?),
            None => self.hash_at(v),
        }
    }

    fn hash_now(&self, player: bool) -> Hash {
        self.side.as_ref().filter(|_| player).map_or(self.hash, Side::hash)
    }

    /// Whether the snapshot such a member is sent is made.
    fn has_snapshot(&self, player: bool) -> bool {
        match self.side.as_ref().filter(|_| player) {
            Some(s) if !s.has_snapshot(self.version) => false,
            Some(s) if s.secrets().is_empty() || !std::ptr::eq(s.character(&self.ch), &self.ch) => true,
            _ => matches!(&self.snapshot, Some((v, _)) if *v == self.version),
        }
    }

    /// A member has `claimed` (a version, with what it contains), which is
    /// newer than ours: this authority went back to an older save (it
    /// crashed between acknowledging changes and saving them). Versions
    /// only go forward, so move past theirs: the current state becomes
    /// that newer version with an empty log window, and every copy gets
    /// it as a snapshot, which it takes because it is newer. Absurd claims
    /// (more than [`MAX_VERSION_JUMP`] ahead) are ignored.
    fn catch_up(&mut self, id: &CharacterId, claimed: u64) {
        if claimed <= self.version || claimed - self.version > MAX_VERSION_JUMP {
            return;
        }
        tracing::warn!("{id}: a member has version {claimed}, this authority only {}; it lost changes (a crash before saving?) and moves on to {}", self.version, claimed + 1);
        self.version = claimed + 1;
        self.log.clear();
        self.base = self.ch.clone();
        self.base_hash = self.hash;
        self.base_snapshot = None;
        self.snapshot = None;
        if let Some(s) = &mut self.side {
            s.restart();
        }
    }

    fn base_snapshot(&mut self) -> Vec<u8> {
        self.base_snapshot.get_or_insert_with(|| command::snapshot(&self.base)).clone()
    }

    /// From `from` (with hash `from_hash`, when known) to now: the entries
    /// when the window reaches back that far, else a snapshot.
    /// To a `player`, what they may see.
    fn push_from(&mut self, id: &CharacterId, player: bool, from: u64, from_hash: Option<Hash>, force_snapshot: bool) -> Push {
        if player && self.side.is_some() {
            return self.push_side(id, from, from_hash, force_snapshot);
        }
        let fits = !force_snapshot && self.hash_at(from).is_some_and(|h| from_hash.is_none_or(|f| f == h));
        let body = if fits {
            let base = self.window_base();
            PushBody::Entries(self.log.iter().skip((from - base) as usize).map(|i| i.entry.clone()).collect())
        } else {
            let recent = self.log.iter().rev().take(RECENT_IN_SNAPSHOT).rev().map(|i| i.entry.clone()).collect();
            PushBody::Snapshot { bytes: self.snapshot(), recent }
        };
        Push { character: id.clone(), name: self.name.clone(), from_version: if fits { from } else { self.version }, body, version: self.version, hash: self.hash }
    }

    fn push_side(&mut self, id: &CharacterId, from: u64, from_hash: Option<Hash>, force_snapshot: bool) -> Push {
        let fits = !force_snapshot && self.hash_seen(true, from).is_some_and(|h| from_hash.is_none_or(|f| f == h));
        let side = self.side.as_mut().expect("checked by the caller");
        let entries = if fits { side.entries((self.version - from) as usize, self.log.iter().map(|i| &i.entry)) } else { None };
        let fits = entries.is_some();
        let body = match entries {
            Some(e) => PushBody::Entries(e),
            None => {
                let recent = side.recent(RECENT_IN_SNAPSHOT, self.log.iter().map(|i| &i.entry));
                let bytes = side.snapshot(self.version);
                PushBody::Snapshot { bytes: bytes.unwrap_or_else(|| self.snapshot()), recent }
            }
        };
        Push { character: id.clone(), name: self.name.clone(), from_version: if fits { from } else { self.version }, body, version: self.version, hash: self.hash_now(true) }
    }
}

/// A snapshot to make without holding the authority's lock
/// ([`Authority::save_snapshot_work`]).
#[derive(Debug, Clone)]
pub struct SnapshotJob {
    id: CharacterId,
    what: Which,
    /// The version it is of.
    version: u64,
    ch: Character,
}

/// Which of a character's states a snapshot is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Now,
    /// The log window's base.
    Base,
    /// The player's view.
    View,
}

/// A made [`SnapshotJob`], for [`Authority::put_snapshots`].
#[derive(Debug, Clone)]
pub struct MadeSnapshot {
    id: CharacterId,
    what: Which,
    version: u64,
    bytes: Vec<u8>,
}

impl SnapshotJob {
    /// Compresses the character (slow: call it without the lock).
    pub fn make(self) -> MadeSnapshot {
        MadeSnapshot { bytes: command::snapshot(&self.ch), id: self.id, what: self.what, version: self.version }
    }
}

/// What a submission did, for the transport to deliver.
#[derive(Debug, Clone)]
pub struct Submitted {
    pub ack: Ack,
    /// Other members who see this character and should get a push
    /// ([`Authority::push_for`]).
    pub notify: Vec<EndpointId>,
}

/// What [`Authority::revert`] did.
#[derive(Debug, Clone)]
pub struct Reverted {
    pub applied: LocalApplied,
    /// The versions taken back.
    pub reverted: std::ops::RangeInclusive<u64>,
    /// Later changes that no longer applied ("Raised Pistols to 6 (12
    /// karma) (not enough karma)").
    pub dropped: Vec<String>,
    /// Items that changed hands since, and stay where they are now: what
    /// is not as in the version asked for.
    pub stayed: Vec<String>,
}

/// What a player reads when only something hidden stands in the way.
const SECRET_REFUSAL: &str = "this can't be done now: ask the GM";

/// Where a change comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Via {
    /// A member's app, made on their copy.
    Member,
    /// The server, on a member's behalf.
    Server,
    /// The journal: taken before.
    Journal,
}

/// A GM edit made at the authority.
#[derive(Debug, Clone)]
pub struct LocalApplied {
    pub accepted: Accepted,
    pub notify: Vec<EndpointId>,
}

/// The campaign authority. See the module documentation.
pub struct Authority {
    campaign: CampaignId,
    /// The campaign's name, shown to members.
    name: String,
    /// The GM running this authority.
    me: EndpointId,
    origin: [u8; 16],
    next_seq: u64,
    seeds: Rng,
    clock: fn() -> i64,
    members: BTreeMap<EndpointId, Member>,
    /// The GM's "Learning the rules" suggestions, by member.
    learning: BTreeMap<EndpointId, bool>,
    invites: BTreeMap<InviteId, Invite>,
    /// Nodes that were members and were revoked, removed or replaced by a
    /// re-issued link: refused, and not made members again from the
    /// campaign file's owners.
    retired: BTreeSet<EndpointId>,
    /// Characters whose owner the authority changed (a claim) and the
    /// campaign file has not taken yet ([`Authority::take_owner_changes`]).
    owner_changes: BTreeSet<CharacterId>,
    chars: BTreeMap<CharacterId, CharState>,
    /// The version of each character each member has been sent.
    delivered: BTreeMap<(EndpointId, CharacterId), u64>,
    /// Counts membership changes; `membership_sent` is what each member
    /// has been told.
    membership_rev: u64,
    membership_sent: BTreeMap<EndpointId, u64>,
    /// The campaign's rulesets, by key.
    rulesets: BTreeMap<String, Ruleset>,
    /// The built-in presets as members are sent them, by key
    /// ([`Authority::set_presets`]). Not saved: the host sets them.
    presets: Option<Arc<SettingsLibrary>>,
    preset_docs: BTreeMap<String, SharedPreset>,
    /// The presets each member's last membership carried.
    presets_sent: BTreeMap<EndpointId, Vec<PresetHash>>,
    feed: VecDeque<FeedEntry>,
    /// Log entries made since [`Authority::take_applied`] (for the
    /// journal; not saved).
    applied: Vec<(CharacterId, Entry)>,
    /// The roll log, in the order taken (oldest first), and the last
    /// `seq` given out.
    rolls: VecDeque<TableRoll>,
    roll_seq: u64,
    /// The GM's own roll ids count up from here.
    next_roll: u64,
    /// Ids of rolls taken (oldest first), so none is logged twice.
    roll_seen: VecDeque<RollId>,
    roll_seen_set: std::collections::HashSet<RollId>,
    /// The last roll `seq` each member has been sent.
    roll_cursor: BTreeMap<EndpointId, u64>,
    roll_settings: RollSettings,
    /// The campaign's rules (its settings preset).
    rules: Option<CampaignRules>,
    /// Rolls taken since [`Authority::take_rolled`] (for the journal).
    rolled: Vec<TableRoll>,
    /// The chat, oldest first, the last `seq` given out, the post ids
    /// taken and the last line each member was sent.
    chat: VecDeque<ChatLine>,
    chat_seq: u64,
    chat_seen: VecDeque<RollId>,
    chat_cursor: BTreeMap<EndpointId, u64>,
    /// Counts changes to what [`GmState`] shows; `gm_sent` is what each GM
    /// device has been sent. Not saved: a restart sends it again.
    gm_rev: u64,
    gm_sent: BTreeMap<EndpointId, (u64, u64)>,
    /// The GM's campaign document and its version (0: none), and the
    /// version each GM device was sent (not saved).
    doc: Option<(u64, Vec<u8>)>,
    doc_sent: BTreeMap<EndpointId, u64>,
}

impl std::fmt::Debug for Authority {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Authority").field("campaign", &self.campaign).field("me", &self.me).field("members", &self.members).field("characters", &self.chars.keys().collect::<Vec<_>>()).finish()
    }
}

impl Authority {
    /// A new campaign hosted by `gm` (this machine's node id).
    pub fn new(campaign: CampaignId, gm: EndpointId, gm_name: impl Into<String>) -> Authority {
        let mut members = BTreeMap::new();
        members.insert(gm, Member::new(Role::Gm, gm_name));
        Authority {
            campaign,
            name: String::new(),
            me: gm,
            origin: chummer_net::invite::random_id(),
            next_seq: 0,
            seeds: Rng::from_time(),
            clock: now_ms,
            members,
            learning: BTreeMap::new(),
            invites: BTreeMap::new(),
            retired: BTreeSet::new(),
            owner_changes: BTreeSet::new(),
            chars: BTreeMap::new(),
            delivered: BTreeMap::new(),
            membership_rev: 0,
            membership_sent: BTreeMap::new(),
            rulesets: BTreeMap::new(),
            presets: None,
            preset_docs: BTreeMap::new(),
            presets_sent: BTreeMap::new(),
            feed: VecDeque::new(),
            applied: Vec::new(),
            rolls: VecDeque::new(),
            roll_seq: 0,
            next_roll: 0,
            roll_seen: VecDeque::new(),
            roll_seen_set: Default::default(),
            roll_cursor: BTreeMap::new(),
            roll_settings: RollSettings::default(),
            rules: None,
            rolled: Vec::new(),
            chat: VecDeque::new(),
            chat_seq: 0,
            chat_seen: VecDeque::new(),
            chat_cursor: BTreeMap::new(),
            gm_rev: 0,
            gm_sent: BTreeMap::new(),
            doc: None,
            doc_sent: BTreeMap::new(),
        }
    }

    /// Another server keeps the campaign now (moved, or a backup brought
    /// in): it is the server's own member, under its id.
    pub fn rehome(&mut self, server: EndpointId) {
        if server == self.me {
            return;
        }
        if let Some(m) = self.members.remove(&self.me) {
            self.members.insert(server, m);
        }
        self.me = server;
        self.membership_rev += 1;
        self.gm_rev += 1;
    }

    /// Use another clock (Unix milliseconds) for the GM's own commands.
    pub fn with_clock(mut self, clock: fn() -> i64) -> Authority {
        self.clock = clock;
        self
    }

    pub fn campaign(&self) -> CampaignId {
        self.campaign
    }

    pub fn gm(&self) -> EndpointId {
        self.me
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Renames the campaign (members are told with the next membership).
    /// The campaign is another one now (a copy of it, restored from a
    /// backup beside it).
    pub fn set_campaign(&mut self, id: CampaignId) {
        self.campaign = id;
        let scope = id.to_string();
        for c in self.chars.values_mut() {
            c.ch.settings_scope = Some(scope.clone());
            c.base.settings_scope = Some(scope.clone());
            if let Some(s) = &mut c.side {
                s.set_scope(&scope);
            }
        }
        self.membership_rev += 1;
        self.gm_rev += 1;
    }

    pub fn set_name(&mut self, name: &str) {
        if self.name != name {
            self.name = name.to_owned();
            self.membership_rev += 1;
        }
    }

    // ----- members and invites -----

    pub fn members(&self) -> &BTreeMap<EndpointId, Member> {
        &self.members
    }

    pub fn role(&self, peer: &EndpointId) -> Option<Role> {
        self.members.get(peer).map(|m| m.role)
    }

    /// Adds a member directly by node id (the GM adding a known player, or
    /// a campaign file naming them as an owner). They prove themselves by
    /// their node key. A retired node is let back in (callers that act on
    /// their own, like [`crate::hosted::reconcile`], check
    /// [`Authority::is_retired`] first).
    pub fn add_member(&mut self, peer: EndpointId, role: Role, name: impl Into<String>) {
        self.retired.remove(&peer);
        self.members.insert(peer, Member::new(role, name));
        self.membership_rev += 1;
    }

    /// Forgets that `peer` was taken out, without making it a member (the
    /// GM's own node leaving a campaign taken back from a server).
    pub fn forget_retired(&mut self, peer: &EndpointId) {
        self.retired.remove(peer);
    }

    /// Whether `peer` was a member and was revoked, removed or replaced.
    pub fn is_retired(&self, peer: &EndpointId) -> bool {
        self.retired.contains(peer)
    }

    /// Takes `peer` out of the campaign: refused from now on (until a new
    /// invite of theirs is claimed). Their characters keep them as owner
    /// (the GM gives them to someone else). Returns whether they were a
    /// member.
    pub fn remove_member(&mut self, peer: &EndpointId) -> bool {
        if *peer == self.me {
            return false;
        }
        let gone = self.members.remove(peer);
        self.learning.remove(peer);
        if let Some(id) = gone.as_ref().and_then(|m| m.invite) {
            if let Some(i) = self.invites.get_mut(&id) {
                if i.claimed.as_ref().is_some_and(|c| c.node == *peer) && i.revoked.is_none() {
                    i.revoked = Some(now_secs());
                }
            }
        }
        self.retire(peer);
        gone.is_some()
    }

    fn retire(&mut self, peer: &EndpointId) {
        if *peer == self.me {
            return;
        }
        self.members.remove(peer);
        self.retired.insert(*peer);
        self.delivered.retain(|(p, _), _| p != peer);
        self.membership_sent.remove(peer);
        self.presets_sent.remove(peer);
        self.roll_cursor.remove(peer);
        self.chat_cursor.remove(peer);
        self.gm_sent.remove(peer);
        self.doc_sent.remove(peer);
        self.membership_rev += 1;
    }

    pub fn invites(&self) -> &BTreeMap<InviteId, Invite> {
        &self.invites
    }

    pub fn invite(&self, id: &InviteId) -> Option<&Invite> {
        self.invites.get(id)
    }

    /// The invite `peer` claimed, if any.
    pub fn invite_of(&self, peer: &EndpointId) -> Option<&Invite> {
        self.members.get(peer).and_then(|m| m.invite).and_then(|i| self.invites.get(&i))
    }

    /// What to call `peer` (proving `key`, if any) in a notice: the
    /// member's name, or the label of the invite its key belongs to.
    pub fn who(&self, peer: &EndpointId, key: Option<&PublicKey>) -> Option<String> {
        if let Some(m) = self.members.get(peer) {
            let label = self.invite_of(peer).map(|i| i.label.clone()).unwrap_or_default();
            return Some(if m.name.is_empty() { label } else { m.name.clone() }).filter(|n| !n.is_empty());
        }
        let key = key?;
        self.invites.values().find(|i| i.key() == *key || i.superseded.contains(key)).map(|i| i.label.clone()).filter(|l| !l.is_empty())
    }

    /// A new invite (link) for one player.
    pub fn create_invite(&mut self, role: Role, label: &str, assign: Option<CharacterId>, expires: Option<u64>, now: u64) -> &Invite {
        let i = Invite::new(role, label, assign, expires, now);
        let id = i.id;
        self.invites.insert(id, i);
        &self.invites[&id]
    }

    /// Adds an invite made elsewhere (`chummer-authority invite create`).
    /// Returns false when its id is known already.
    pub fn insert_invite(&mut self, invite: Invite) -> bool {
        if self.invites.contains_key(&invite.id) {
            return false;
        }
        self.invites.insert(invite.id, invite);
        true
    }

    /// Revokes an invite: its key no longer joins, and the device
    /// that claimed it is out (returned, to hang up on).
    pub fn revoke_invite(&mut self, id: &InviteId, now: u64) -> Result<Option<EndpointId>, String> {
        let i = self.invites.get_mut(id).ok_or("no such invite")?;
        if i.revoked.is_none() {
            i.revoked = Some(now);
        }
        let node = i.claimed.as_ref().map(|c| c.node);
        if let Some(n) = node {
            self.retire(&n);
        }
        Ok(node)
    }

    /// A new link for the same member (a new device): a new key; the old
    /// link and the node that claimed it (returned, to hang up on) stop
    /// working. Whoever claims the new link gets that node's characters.
    pub fn reissue_invite(&mut self, id: &InviteId, expires: Option<u64>, now: u64) -> Result<Option<EndpointId>, String> {
        let i = self.invites.get_mut(id).ok_or("no such invite")?;
        let node = i.reissue(expires, now);
        if let Some(n) = node {
            self.retire(&n);
        }
        Ok(node)
    }

    /// As [`Authority::reissue_invite`] with the key made elsewhere.
    pub fn reissue_invite_with(&mut self, id: &InviteId, secret: chummer_net::invite::MemberSecret, expires: Option<u64>, now: u64) -> Result<Option<EndpointId>, String> {
        let i = self.invites.get(id).ok_or("no such invite")?;
        if i.secret == secret {
            return Ok(None); // applied already
        }
        let node = self.reissue_invite(id, expires, now)?;
        self.invites.get_mut(id).expect("checked").secret = secret;
        Ok(node)
    }

    /// Deletes an invite from the list; the node that claimed it is out
    /// (returned).
    pub fn remove_invite(&mut self, id: &InviteId) -> Option<EndpointId> {
        let i = self.invites.remove(id)?;
        let node = i.claimed.map(|c| c.node);
        if let Some(n) = node {
            self.retire(&n);
        }
        node
    }

    /// Lets `peer` in. `key` is the public half of the member key from
    /// its invite link (its join carries the key). A member is let
    /// in with its invite's current key (or, added by node id, without
    /// one); a new node with an active invite's key claims it. Records
    /// when the member was last seen.
    pub fn admit(&mut self, peer: EndpointId, campaign: CampaignId, key: Option<PublicKey>, now: u64) -> Result<Admitted, DenyReason> {
        if campaign != self.campaign {
            return Err(DenyReason::NoSuchCampaign);
        }
        if let Some(m) = self.members.get(&peer) {
            let (role, mut label, invite) = (m.role, m.name.clone(), m.invite);
            if let Some(id) = invite {
                let i = self.invites.get(&id).ok_or(DenyReason::Revoked)?;
                if i.revoked.is_some() {
                    return Err(DenyReason::Revoked);
                }
                match key {
                    Some(k) if k == i.key() => {}
                    Some(k) if i.superseded.contains(&k) => return Err(DenyReason::Superseded),
                    _ => return Err(DenyReason::BadProof),
                }
                label = i.label.clone();
            }
            self.members.get_mut(&peer).expect("member").last_seen = Some(now);
            return Ok(Admitted { role, label, claimed: false });
        }
        let Some(key) = key else {
            return Err(if self.retired.contains(&peer) { DenyReason::Revoked } else { DenyReason::NotInvited });
        };
        let Some(id) = self.invites.values().find(|i| i.key() == key).map(|i| i.id) else {
            if self.invites.values().any(|i| i.superseded.contains(&key)) {
                return Err(DenyReason::Superseded);
            }
            return Err(if self.retired.contains(&peer) { DenyReason::Revoked } else { DenyReason::NotInvited });
        };
        let i = &self.invites[&id];
        if let Some(r) = i.refusal(&peer, now) {
            return Err(r);
        }
        if i.claimed.is_some() {
            // Claimed by this node, which was then taken out.
            return Err(DenyReason::Revoked);
        }
        // Claim it.
        let i = self.invites.get_mut(&id).expect("found");
        i.claimed = Some(Claim { node: peer, at: now });
        let (role, label, previous, assign) = (i.role, i.label.clone(), i.previous.take(), i.assign.take());
        self.retired.remove(&peer);
        self.members.insert(peer, Member { role, name: label.clone(), invite: Some(id), last_seen: Some(now), builtins: Vec::new() });
        self.membership_rev += 1;
        if let Some(old) = previous {
            let theirs: Vec<CharacterId> = self.chars.iter().filter(|(_, c)| c.owner == Some(old)).map(|(id, _)| id.clone()).collect();
            for c in theirs {
                self.set_owner(&c, Some(peer));
                self.owner_changes.insert(c);
            }
        }
        if let Some(c) = assign.filter(|c| self.chars.contains_key(c)) {
            self.set_owner(&c, Some(peer));
            self.owner_changes.insert(c);
        }
        Ok(Admitted { role, label, claimed: true })
    }

    /// Notes that `peer` was heard from.
    pub fn seen(&mut self, peer: &EndpointId, now: u64) {
        if let Some(m) = self.members.get_mut(peer) {
            m.last_seen = Some(now);
        }
    }

    /// Characters whose owner a claim changed since the last call, for
    /// the campaign file.
    pub fn take_owner_changes(&mut self) -> BTreeSet<CharacterId> {
        std::mem::take(&mut self.owner_changes)
    }

    pub fn has_owner_changes(&self) -> bool {
        !self.owner_changes.is_empty()
    }

    /// Whether a claim changed `id`'s owner and the campaign file has not
    /// taken it yet.
    pub fn has_owner_change(&self, id: &CharacterId) -> bool {
        self.owner_changes.contains(id)
    }

    pub(crate) fn member_infos(&self) -> Vec<MemberInfo> {
        self.members.iter().map(|(id, m)| MemberInfo { id: *id, role: m.role, name: if m.name.is_empty() { feed::short_name(id) } else { m.name.clone() }, learning: self.learning.get(id).copied() }).collect()
    }

    /// The GM's suggestion for a member's "Learning the rules" switch.
    pub fn set_learning(&mut self, member: &EndpointId, on: Option<bool>) -> bool {
        if !self.members.contains_key(member) {
            return false;
        }
        let old = match on {
            Some(v) => self.learning.insert(*member, v),
            None => self.learning.remove(member),
        };
        if old != on {
            self.membership_rev += 1;
        }
        true
    }

    /// What `peer` is told about the campaign.
    pub fn membership(&self, peer: &EndpointId) -> Option<Membership> {
        let role = self.role(peer)?;
        let characters = self
            .chars
            .iter()
            .filter(|(_, c)| self.sees(peer, role, c))
            .map(|(id, c)| CharacterInfo { id: id.clone(), name: c.name.clone(), owner: c.owner, version: c.version })
            .collect();
        let label = self.invite_of(peer).map(|i| i.label.clone()).unwrap_or_default();
        let builtins = self.members.get(peer).map(|m| m.builtins.as_slice()).unwrap_or_default();
        let presets = self
            .wanted_presets(peer)
            .into_iter()
            .map(|d| {
                let same = builtins.iter().any(|b| b.key == d.key && b.hash == d.hash);
                SharedPreset { xml: if same { None } else { d.xml }, ..d }
            })
            .collect();
        Some(Membership { campaign: self.campaign, campaign_name: self.name.clone(), you: *peer, role, label, members: self.member_infos(), characters, presets, rules: self.rules.clone() })
    }

    // ----- settings presets -----

    /// The built-in presets (the host's game data): a character on one of
    /// them resolves it among the built-ins, and members whose app has
    /// other content for it are sent it.
    pub fn set_presets(&mut self, lib: Arc<SettingsLibrary>) {
        self.preset_docs = lib.presets.iter().filter(|p| p.is_builtin()).map(|p| (p.key(), SharedPreset { key: p.key(), name: p.name(), hash: p.content_hash(), xml: Some(p.raw.to_xml_string()) })).collect();
        self.presets = Some(lib);
    }

    /// The engine scope of the campaign's rulesets here: its characters
    /// carry it ([`Character::settings_scope`]) and resolve their preset
    /// among them.
    pub fn presets_scope(&self) -> String {
        self.campaign.to_string()
    }

    /// The campaign's rulesets, by key.
    pub fn rulesets(&self) -> impl Iterator<Item = &Ruleset> {
        self.rulesets.values()
    }

    /// The rulesets as presets of the campaign's scope
    /// ([`Authority::presets_scope`]), for the engine.
    pub fn ruleset_presets(&self) -> Vec<CharacterSettings> {
        let scope = self.presets_scope();
        self.rulesets
            .values()
            .filter_map(|r| {
                let raw = chummer_core::xml::parse(&r.xml).ok()?;
                Some(CharacterSettings { raw, file: None, campaign: Some(Arc::new(CampaignSource { scope: scope.clone(), campaign: self.name.clone(), key: r.key.clone(), hash: r.hash })) })
            })
            .collect()
    }

    /// Whether `key` names a preset the campaign's characters can use:
    /// one of its rulesets or a built-in.
    pub fn knows_preset(&self, key: &str) -> bool {
        self.ruleset_for(key).is_some() || self.builtin_doc(key).is_some()
    }

    /// The ruleset a character's `<settings>` names: by key, then GUID,
    /// then name (as presets resolve, `SettingsLibrary::find_in`).
    fn ruleset_for(&self, key: &str) -> Option<&Ruleset> {
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        self.rulesets.get(key).or_else(|| self.rulesets.values().find(|r| !r.id.is_empty() && r.id.eq_ignore_ascii_case(key))).or_else(|| self.rulesets.values().find(|r| r.name == key))
    }

    fn builtin_doc(&self, key: &str) -> Option<&SharedPreset> {
        let lib = self.presets.as_ref()?;
        let p = lib.presets.iter().filter(|p| p.is_builtin()).find(|p| p.key() == key || p.id().eq_ignore_ascii_case(key) || p.name() == key)?;
        self.preset_docs.get(&p.key())
    }

    /// The GM writes ruleset `key` (see [`crate::msg::AdminRequest::PutRuleset`]).
    /// Returns whether it changed.
    pub fn put_ruleset(&mut self, key: &str, xml: &str, base: Option<Hash>) -> Result<bool, String> {
        let r = Ruleset::new(key, xml)?;
        match (self.rulesets.get(key), base) {
            (Some(old), _) if old.hash == r.hash => return Ok(false),
            (Some(old), Some(b)) if old.hash == b => {}
            (Some(_), _) => return Err(format!("{} changed meanwhile (on another device?): open it again and redo your change", r.name)),
            (None, Some(_)) => return Err(format!("the campaign no longer has {}", r.name)),
            (None, None) => {}
        }
        self.rulesets.insert(key.to_owned(), r);
        self.membership_rev += 1;
        self.gm_rev += 1;
        Ok(true)
    }

    /// Rulesets for the campaign to keep (those of characters brought
    /// in): new keys are added, none replaced. `strict` (a player's):
    /// the key of one the campaign has with other rules is refused.
    /// Everything is checked before anything is added. Returns whether
    /// any was added.
    pub fn add_rulesets(&mut self, presets: &[SharedPreset], strict: bool) -> Result<bool, String> {
        let mut new = Vec::new();
        for p in presets {
            let Some(xml) = &p.xml else { continue };
            let r = Ruleset::new(&p.key, xml)?;
            match self.rulesets.get(&p.key) {
                Some(old) if old.hash != r.hash && strict => return Err(format!("the campaign already has settings named {} with other rules: rename yours (Character Settings) and try again", p.key)),
                Some(_) => {}
                None => new.push(r),
            }
        }
        let added = !new.is_empty();
        for r in new {
            self.rulesets.insert(r.key.clone(), r);
        }
        if added {
            self.membership_rev += 1;
            self.gm_rev += 1;
        }
        Ok(added)
    }

    /// Fills the rulesets of a campaign saved before it kept its own: the
    /// rules' preset and those its characters use, from `lib` (the
    /// server's settings folder, where they were kept before). Returns
    /// whether any was added, and the presets named that the folder does
    /// not have (their characters fall back to Standard).
    pub fn seed_rulesets(&mut self, lib: &SettingsLibrary) -> (bool, Vec<String>) {
        if !self.rulesets.is_empty() {
            return (false, Vec::new());
        }
        let keys: Vec<String> = self.rules.iter().map(|r| r.preset.clone()).chain(self.chars.values().map(|c| c.ch.field("settings"))).filter(|k| !k.trim().is_empty()).collect();
        let (mut added, mut missing) = (false, Vec::new());
        for key in keys {
            match lib.find(&key) {
                Some(p) if p.is_builtin() => {}
                // Under its file name; characters naming it by GUID or
                // name still find it.
                Some(p) if !self.rulesets.contains_key(&p.key()) => match Ruleset::new(&p.key(), &p.raw.to_xml_string()) {
                    Ok(r) => {
                        self.rulesets.insert(r.key.clone(), r);
                        added = true;
                    }
                    Err(e) => missing.push(format!("{key} ({e})")),
                },
                Some(_) => {}
                None if !missing.contains(&key) => missing.push(key),
                None => {}
            }
        }
        if added {
            self.membership_rev += 1;
        }
        (added, missing)
    }

    /// The built-in presets `peer`'s app has (its join says).
    pub fn note_builtins(&mut self, peer: &EndpointId, builtins: Vec<PresetHash>) {
        if let Some(m) = self.members.get_mut(peer) {
            m.builtins = builtins;
        }
    }

    /// The presets `peer` needs, by key: the campaign's rules and those
    /// of the characters it sees (the GM: every ruleset).
    fn wanted_presets(&self, peer: &EndpointId) -> Vec<SharedPreset> {
        let mut keys: Vec<String> = self.rules.as_ref().map(|r| r.preset.clone()).into_iter().collect();
        keys.extend(self.visible(peer).into_iter().map(|id| self.chars[&id].ch.field("settings")));
        if self.role(peer) == Some(Role::Gm) {
            keys.extend(self.rulesets.keys().cloned());
        }
        let mut out: Vec<SharedPreset> = Vec::new();
        for key in keys {
            let doc = match self.ruleset_for(&key) {
                Some(r) => Some(r.shared()),
                None => self.builtin_doc(&key).cloned(),
            };
            if let Some(d) = doc {
                if !out.iter().any(|o| o.key == d.key) {
                    out.push(d);
                }
            }
        }
        out.sort_by(|a, b| a.key.cmp(&b.key));
        out
    }

    fn wanted_hashes(&self, peer: &EndpointId) -> Vec<PresetHash> {
        self.wanted_presets(peer).into_iter().map(|d| PresetHash { key: d.key, hash: d.hash }).collect()
    }

    /// The presets `peer`'s membership carries now (key and hash).
    pub fn presets_for(&self, peer: &EndpointId) -> Vec<PresetHash> {
        self.wanted_hashes(peer)
    }

    /// Whether `peer` is not a GM: hidden things are hidden from it.
    fn is_player(&self, peer: &EndpointId) -> bool {
        self.role(peer) != Some(Role::Gm)
    }

    /// Character `id` as its player has it.
    pub fn seen_character(&self, id: &CharacterId) -> Option<&Character> {
        self.chars.get(id).map(|c| c.side.as_ref().map_or(&c.ch, |s| s.character(&c.ch)))
    }

    /// Whether `peer` may hear of the change of `id` that made `version`,
    /// described as `text`.
    pub fn may_tell(&self, peer: &EndpointId, id: &CharacterId, version: u64, text: &str) -> bool {
        !self.is_player(peer) || self.chars.get(id).and_then(|c| c.side.as_ref()).is_none_or(|s| s.may_tell(version, text))
    }

    /// What is hidden from the players, each character's.
    pub fn hidden_from(&self, peer: &EndpointId) -> Vec<hidden::Secrets> {
        if !self.is_player(peer) {
            return Vec::new();
        }
        self.chars.values().filter_map(|c| c.side.as_ref()).map(|s| s.secrets()).filter(|s| !s.is_empty()).cloned().collect()
    }

    /// Whether `what` names something hidden from the player of `id`.
    fn names_hidden<T: Serialize>(&self, id: &CharacterId, what: &T) -> bool {
        let Some(side) = self.chars.get(id).and_then(|c| c.side.as_ref()).filter(|s| !s.secrets().is_empty()) else { return false };
        side.secrets().in_text(&serde_json::to_string(what).unwrap_or_default())
    }

    /// The characters (with their players) whose hidden things `what`
    /// names.
    pub fn named_in<T: Serialize>(&self, what: &T) -> Vec<(CharacterId, EndpointId)> {
        self.chars.iter().filter_map(|(id, c)| Some((id.clone(), c.owner?))).filter(|(id, _)| self.names_hidden(id, what)).collect()
    }

    /// Tells the GM, in a chat line of theirs, that the players of `of`
    /// don't see what was just posted as the GM does.
    pub fn tell_withheld(&mut self, of: &[CharacterId], blank: bool, at: i64) {
        let names: Vec<&str> = of.iter().filter_map(|c| self.chars.get(c)).filter(|c| c.owner.is_some()).map(|c| c.name.as_str()).collect();
        let who = match names.as_slice() {
            [] => return,
            [one] => format!("{one}'s player"),
            [first @ .., last] => format!("The players of {} and {last}", first.join(", ")),
        };
        let text = match (blank, names.len()) {
            (false, _) => format!("{who} can't see this: it names something hidden"),
            (true, 1) => format!("{who} sees \"Unknown\" on this attack: it names something hidden"),
            (true, _) => format!("{who} see \"Unknown\" on this attack: it names something hidden"),
        };
        // (An attack is a roll and a card: said once.)
        if self.chat.back().is_some_and(|l| l.audience == Audience::Gm && matches!(l.body, ChatBody::System(_)) && l.character.as_ref() == of.first() && (at - l.at).abs() < 10_000) {
            return;
        }
        self.system_line(text, Audience::Gm, of.first().cloned(), at);
    }

    fn sees(&self, peer: &EndpointId, role: Role, c: &CharState) -> bool {
        role == Role::Gm || c.owner.as_ref() == Some(peer)
    }

    /// Whether `peer` may see and edit `id`.
    pub fn can_see(&self, peer: &EndpointId, id: &CharacterId) -> bool {
        match (self.role(peer), self.chars.get(id)) {
            (Some(role), Some(c)) => self.sees(peer, role, c),
            _ => false,
        }
    }

    /// The characters `peer` sees.
    pub fn visible(&self, peer: &EndpointId) -> Vec<CharacterId> {
        let Some(role) = self.role(peer) else { return Vec::new() };
        self.chars.iter().filter(|(_, c)| self.sees(peer, role, c)).map(|(id, _)| id.clone()).collect()
    }

    /// Members other than this authority's GM who see `id`: its owner and
    /// any other GMs.
    pub fn interested(&self, id: &CharacterId) -> Vec<EndpointId> {
        let Some(c) = self.chars.get(id) else { return Vec::new() };
        self.members.iter().filter(|(p, m)| **p != self.me && (m.role == Role::Gm || c.owner.as_ref() == Some(*p))).map(|(p, _)| *p).collect()
    }

    // ----- characters -----

    /// Adds a character to the campaign, owned by `owner` (`None`: the
    /// GM's own). It is normalised through its canonical form first, so it
    /// is exactly what a client restores from a snapshot. Returns the
    /// members to send it to.
    pub fn add_character(&mut self, engine: &Engine, id: CharacterId, owner: Option<EndpointId>, ch: Character) -> Result<Vec<EndpointId>, command::RestoreError> {
        // `restore(snapshot(ch))` without the compression (seconds for a
        // character with big mugshots): the same canonical text, parsed.
        let mut ch = Character::from_str(&command::canonical(&ch)).map_err(command::RestoreError::Load)?;
        // (Required campaign rules: the caller switches it to them, a
        // logged change.)
        ch.settings_scope = Some(self.presets_scope());
        let name = ch.display_name();
        self.chars.insert(id.clone(), CharState::new(name, owner, ch, engine));
        self.delivered.retain(|(_, c), _| *c != id);
        self.membership_rev += 1;
        Ok(self.interested(&id))
    }

    /// Gives a character to another player (or to the GM with `None`).
    pub fn set_owner(&mut self, id: &CharacterId, owner: Option<EndpointId>) -> bool {
        let Some(c) = self.chars.get_mut(id) else { return false };
        if let Some(old) = c.owner {
            self.delivered.remove(&(old, id.clone()));
        }
        c.owner = owner;
        self.membership_rev += 1;
        true
    }

    pub fn remove_character(&mut self, id: &CharacterId) -> Option<Character> {
        let c = self.chars.remove(id)?;
        self.delivered.retain(|(_, k), _| k != id);
        self.membership_rev += 1;
        Some(c.ch)
    }

    pub fn characters(&self) -> impl Iterator<Item = &CharacterId> {
        self.chars.keys()
    }

    /// The name the GM's campaign file gave character `id`.
    pub fn character_name(&self, id: &CharacterId) -> Option<&str> {
        self.chars.get(id).map(|c| c.name.as_str())
    }

    pub fn character(&self, id: &CharacterId) -> Option<&Character> {
        self.chars.get(id).map(|c| &c.ch)
    }

    pub fn owner(&self, id: &CharacterId) -> Option<EndpointId> {
        self.chars.get(id).and_then(|c| c.owner)
    }

    pub fn version(&self, id: &CharacterId) -> Option<u64> {
        self.chars.get(id).map(|c| c.version)
    }

    pub fn hash(&self, id: &CharacterId) -> Option<Hash> {
        self.chars.get(id).map(|c| c.hash)
    }

    /// The log window of a character, oldest first.
    pub fn log(&self, id: &CharacterId) -> Vec<Entry> {
        self.chars.get(id).map(|c| c.log.iter().map(|i| i.entry.clone()).collect()).unwrap_or_default()
    }

    /// The activity feed, oldest first: every applied and refused command.
    pub fn feed(&self) -> &VecDeque<FeedEntry> {
        &self.feed
    }

    // ----- applying -----

    fn run_op(&mut self, engine: &Engine, id: &CharacterId, author: EndpointId, op: &Op, rebased: bool, via: Via) -> Outcome {
        // Required campaign rules: a player does not switch away from them.
        // Nor back to a version on other settings.
        if let Some(r) = self.rules.as_ref().filter(|r| r.required && self.role(&author) != Some(Role::Gm)) {
            let to = match &op.env.cmd {
                command::Command::SwitchSettings { key } => Some(key.clone()),
                command::Command::Revert { snapshot, .. } => command::restore(snapshot).ok().map(|c| c.field("settings")),
                _ => None,
            };
            if to.is_some_and(|k| k != r.preset) {
                return Outcome::Rejected(RejectedOp { op: op.id, reason: format!("this campaign's characters use the GM's settings ({})", self.ruleset_name(&r.preset)), confirm: false });
            }
        }
        let members = self.member_infos();
        let player = self.is_player(&author) && via != Via::Journal;
        let c = self.chars.get_mut(id).expect("checked by the caller");
        if let Some(o) = c.seen.get(&op.id) {
            return o.clone();
        }
        let mut env = op.env.clone();
        env.author = author.to_string();
        let (author_name, author_role) = feed::member_label(&members, &author);
        let mut tried = None;
        let mut before = None;
        let mut refused = (player && env.cmd.gm_only()).then(|| Rejected::new("only the GM may do that"));
        if let Some(side) = &c.side {
            if player {
                match &mut env.cmd {
                    // Back to an older version: what is hidden stays.
                    Command::Revert { snapshot, .. } => match command::restore(snapshot) {
                        Ok(mut state) => {
                            state.settings_scope = c.ch.settings_scope.clone();
                            hidden::keep(&mut state, &c.ch, side.secrets(), engine);
                            *snapshot = command::snapshot(&state);
                        }
                        Err(e) => refused = Some(Rejected::new(e.to_string())),
                    },
                    _ if refused.is_some() || via != Via::Member => {}
                    _ => match side.try_own(engine, &env) {
                        Ok(Some((t, _))) if !t.changed => {
                            let o = Outcome::Accepted(Accepted { op: op.id, version: c.version, hash: c.hash_now(true), changed: false, rebased, description: String::new() });
                            c.seen.insert(op.id, o.clone());
                            return o;
                        }
                        Ok(Some((t, full))) => (tried, env) = (Some(t), full),
                        Ok(None) => {}
                        Err(e) => refused = Some(e),
                    },
                }
            }
            before = Some(c.ch.clone());
        }
        let hash_seen = |c: &CharState| c.hash_now(player);
        let outcome = match refused.map_or_else(|| command::apply(&mut c.ch, engine, &env), Err) {
            Ok(applied) if applied.changed => {
                c.version += 1;
                c.hash = command::state_hash(&c.ch);
                let entry = Entry { version: c.version, op: op.id, env, author, description: applied.description.clone() };
                let line = feed::from_entry(&members, id, &c.name, &entry);
                self.applied.push((id.clone(), entry.clone()));
                match c.log.back() {
                    Some(prev) if feed::coalesces(&prev.entry, &entry) => feed::merge(&mut self.feed, line, prev.entry.version),
                    _ => feed::push(&mut self.feed, line),
                }
                self.gm_rev += 1;
                // The player's side of it, once anything is hidden.
                if c.side.is_none() && hidden::any(&c.ch) {
                    let log: Vec<(&Entry, Hash)> = c.log.iter().map(|i| (&i.entry, i.hash)).collect();
                    c.side = Some(Side::begin(&c.ch, engine, c.base_hash, &log));
                    before = Some(applied.before.as_ref().clone());
                }
                let mut description = applied.description;
                if let Some(side) = &mut c.side {
                    if let Some(t) = &tried {
                        description = t.description.clone();
                    }
                    side.step(engine, before.as_ref().unwrap_or(&c.ch), &c.ch, c.hash, &entry, tried);
                    if player && side.secrets().in_text(&description) {
                        description = String::new();
                    }
                }
                c.push_log(engine, LogItem { entry, hash: c.hash });
                if let Some(name) = Some(c.ch.display_name()).filter(|n| *n != c.name) {
                    c.name = name;
                    self.membership_rev += 1;
                }
                Outcome::Accepted(Accepted { op: op.id, version: c.version, hash: hash_seen(c), changed: true, rebased, description })
            }
            Ok(_) => Outcome::Accepted(Accepted { op: op.id, version: c.version, hash: hash_seen(c), changed: false, rebased, description: String::new() }),
            Err(Rejected { reason, confirm }) => {
                self.gm_rev += 1;
                feed::push(
                    &mut self.feed,
                    FeedEntry {
                        at: env.at,
                        character: id.clone(),
                        character_name: c.name.clone(),
                        author,
                        author_name,
                        author_role,
                        text: describe_intent(&env),
                        version: None,
                        rejected: Some(reason.clone()),
                        revert: false,
                    },
                );
                // Only the hidden part of the character refuses it: that
                // is all the player may know.
                let secret = player && c.side.as_ref().is_some_and(|s| tried.is_some() || s.secrets().in_text(&reason));
                let (reason, confirm) = if secret { (SECRET_REFUSAL.to_owned(), false) } else { (reason, confirm) };
                Outcome::Rejected(RejectedOp { op: op.id, reason, confirm })
            }
        };
        c.seen.insert(op.id, outcome.clone());
        outcome
    }

    fn check_access(&self, peer: &EndpointId, id: &CharacterId) -> Result<(), String> {
        if self.role(peer).is_none() {
            return Err("not a member of this campaign".into());
        }
        if !self.chars.contains_key(id) {
            return Err(format!("no character {id} in this campaign"));
        }
        if !self.can_see(peer, id) {
            return Err(format!("character {id} is not yours"));
        }
        Ok(())
    }

    /// Runs a member's batch. `Err` means the batch could not be handled
    /// at all (not a member, not their character); rejections of single
    /// commands are in the [`Ack`].
    pub fn submit(&mut self, engine: &Engine, peer: EndpointId, batch: SubmitBatch) -> Result<Submitted, String> {
        self.check_access(&peer, &batch.character)?;
        let id = batch.character.clone();
        self.chars.get_mut(&id).expect("checked").catch_up(&id, batch.base_version);
        let player = self.is_player(&peer);
        let (start, diverged) = {
            let c = &self.chars[&id];
            (c.version, c.hash_seen(player, batch.base_version).is_none_or(|h| h != batch.base_hash))
        };
        let rebased = start != batch.base_version || diverged;
        let (mut accepted, mut rejected) = (Vec::new(), Vec::new());
        for op in &batch.ops {
            match self.run_op(engine, &id, peer, op, rebased, Via::Member) {
                Outcome::Accepted(a) => accepted.push(a),
                Outcome::Rejected(r) => rejected.push(r),
            }
        }
        let c = self.chars.get_mut(&id).expect("checked");
        let changed = c.version != start;
        let update = c.push_from(&id, player, batch.base_version, Some(batch.base_hash), diverged);
        let version = c.version;
        self.mark_delivered(peer, &id, version);
        let notify = if changed { self.interested(&id).into_iter().filter(|p| *p != peer).collect() } else { Vec::new() };
        Ok(Submitted { ack: Ack { character: id, accepted, rejected, update }, notify })
    }

    /// A GM edit made at this authority: applied at once and logged with
    /// the GM as author.
    pub fn apply_local(&mut self, engine: &Engine, id: &CharacterId, cmd: Command) -> Result<LocalApplied, Rejected> {
        let env = Envelope::new(cmd, self.seeds.next_u64(), (self.clock)(), self.me.to_string());
        self.apply_local_envelope(engine, id, env)
    }

    /// As [`Authority::apply_local`], with an envelope made by the caller.
    pub fn apply_local_envelope(&mut self, engine: &Engine, id: &CharacterId, env: Envelope) -> Result<LocalApplied, Rejected> {
        let me = self.me;
        self.apply_envelope_by(engine, id, env, me)
    }

    /// Applies a change made at the authority on `author`'s behalf (a
    /// revert or restore a member asked for), logged with them as author.
    pub fn apply_envelope_by(&mut self, engine: &Engine, id: &CharacterId, env: Envelope, author: EndpointId) -> Result<LocalApplied, Rejected> {
        if !self.chars.contains_key(id) {
            return Err(Rejected::new(format!("no character {id} in this campaign")));
        }
        self.next_seq += 1;
        let op = Op { id: OpId { origin: self.origin, seq: self.next_seq }, env };
        match self.run_op(engine, id, author, &op, false, Via::Server) {
            Outcome::Accepted(accepted) => {
                let notify = if accepted.changed { self.interested(id) } else { Vec::new() };
                Ok(LocalApplied { accepted, notify })
            }
            Outcome::Rejected(r) => Err(Rejected { reason: r.reason, confirm: r.confirm }),
        }
    }

    /// Moves the item `guid` of `from` to `to` ([`crate::msg::AdminRequest::MoveItem`]).
    /// Both changes, or neither. Returns the members to tell.
    pub fn move_item(&mut self, engine: &Engine, from: &CharacterId, to: &CharacterId, guid: &str, hint: Option<String>, author: EndpointId) -> Result<Vec<EndpointId>, String> {
        let there = |a: &Authority, id: &CharacterId| a.chars.get(id).map(|c| bundle::can_move(&c.ch, guid)).ok_or_else(|| format!("no character {id} in this campaign"));
        let (has, had) = (there(self, from)?, there(self, to)?);
        if from == to || !has && had {
            // Asked before.
            return Ok(Vec::new());
        }
        let item = bundle::pack(&self.chars[from].ch, guid)?;
        // The server stopped halfway the first time.
        let half = had && self.chars[to].log.iter().any(|l| matches!(&l.entry.env.cmd, Command::ReceiveItem { item: i, .. } if *i == item));
        let run = |a: &mut Authority, id: &CharacterId, cmd: Command| {
            let env = Envelope::new(cmd, a.seeds.next_u64(), (a.clock)(), author.to_string());
            a.apply_envelope_by(engine, id, env, author).map_err(|r| r.reason)
        };
        // Whether it can go is known before anything changes: taking an
        // item that packs never fails.
        let mut notify = Vec::new();
        if !half {
            notify.extend(run(self, to, Command::ReceiveItem { item, hidden: hint })?.notify);
        }
        notify.extend(run(self, from, Command::TakeItem { guid: guid.to_owned() })?.notify);
        Ok(notify)
    }

    /// Which log entries reverting `version` takes back: the entry and the
    /// earlier ones of its burst (a text box or spinner edited in one go,
    /// which the feed shows as one line). `None` when `version` is not in
    /// the log window.
    pub fn revert_range(&self, id: &CharacterId, version: u64) -> Option<std::ops::RangeInclusive<u64>> {
        let c = self.chars.get(id)?;
        let base = c.window_base();
        if version <= base || version > c.version {
            return None;
        }
        let at = |v: u64| &c.log[(v - base - 1) as usize].entry;
        let mut first = version;
        while first > base + 1 && feed::coalesces(at(first - 1), at(first)) {
            first -= 1;
        }
        Some(first..=version)
    }

    /// Whether the change that made `version` can still be reverted.
    pub fn can_revert(&self, id: &CharacterId, version: u64) -> bool {
        self.revert_range(id, version).is_some()
    }

    /// The GM reverts the change that made `version` (with the rest of its
    /// burst, [`Authority::revert_range`]): the state before it is rebuilt
    /// from the log window's base, every later entry is applied again on
    /// top (a rebase; entries that no longer apply are dropped and named),
    /// and the result becomes a new version through a
    /// [`Command::Revert`] logged with the GM as author. Versions only go
    /// forward, so replicas take it like any other entry.
    pub fn revert(&mut self, engine: &Engine, id: &CharacterId, version: u64) -> Result<Reverted, String> {
        let me = self.me;
        self.revert_by(engine, id, version, me, &[])
    }

    /// [`Authority::revert`] on `author`'s behalf (logged with them as
    /// author). `history`: older changes of the other characters
    /// ([`Authority::restore_to`]).
    pub fn revert_by(&mut self, engine: &Engine, id: &CharacterId, version: u64, author: EndpointId, history: &[(CharacterId, Entry)]) -> Result<Reverted, String> {
        let range = self.revert_range(id, version).ok_or_else(|| format!("this change is too old to revert (only the last {LOG_WINDOW} changes of a character can be)"))?;
        let player = self.is_player(&author);
        let env = Envelope::new(Command::TakeItem { guid: String::new() }, self.seeds.next_u64(), (self.clock)(), author.to_string());
        let c = self.chars.get(id).expect("checked");
        let side = c.side.as_ref().filter(|_| player);
        if side.is_some_and(|s| range.clone().any(|v| !s.may_tell(v, ""))) {
            return Err("there is no such change".into());
        }
        let base = c.window_base();
        let entries: Vec<&Entry> = c.log.iter().map(|i| &i.entry).collect();
        // An item handed over is in one place: taking back one side of it
        // would lose the item, or make a second one.
        for v in range.clone() {
            match &entries[(v - base - 1) as usize].env.cmd {
                Command::ReceiveItem { .. } => return Err("the GM gave this item: the GM takes it back to the stash".into()),
                Command::TakeItem { .. } => return Err("this item was handed over: the GM can give it back from the stash".into()),
                _ => {}
            }
        }
        // Which entries are taken back: this range, and those of earlier
        // reverts that are still in force (newest first, so reverting a
        // revert brings its entries back).
        // What changed hands since stays done, whatever was taken back.
        let received = handover::received(entries.iter().copied());
        let mut excluded: std::collections::BTreeSet<u64> = range.clone().collect();
        let mut standing = std::collections::BTreeSet::new();
        for e in entries.iter().rev() {
            if let Command::Revert { from, to, .. } = &e.env.cmd {
                if !excluded.contains(&e.version) && *from > base {
                    let by_player = self.is_player(&e.author);
                    for v in *from..=*to {
                        let stands = handover::stands(&entries[(v - base - 1) as usize].env.cmd, &received, by_player);
                        if stands { &mut standing } else { &mut excluded }.insert(v);
                    }
                }
            }
        }
        // Rebuild from the window's base without them. A revert reaching
        // behind the base is kept as it is (its state is all we have).
        let receipts = if handover::taken(entries.iter().copied()) { self.receipts(id, history) } else { Vec::new() };
        let mut walk = handover::Walk::new(engine, &receipts);
        let mut state = c.base.clone();
        let mut dropped = Vec::new();
        for e in &entries {
            let skip = excluded.contains(&e.version) || matches!(&e.env.cmd, Command::Revert { from, .. } if *from > base);
            if skip {
                continue;
            }
            if let Err(r) = walk.step(&mut state, &e.env) {
                if standing.contains(&e.version) {
                    continue;
                }
                let text = feed::text(&e.env, &e.description);
                dropped.push(match side {
                    Some(s) if !s.may_tell(e.version, &text) => continue,
                    Some(s) if s.secrets().in_text(&r.reason) => text,
                    _ => format!("{text} ({})", r.reason),
                });
            }
        }
        let stayed = walk.finish(&mut state, &c.ch, &env);
        let last = entries[(*range.end() - base - 1) as usize];
        let mut what = match &last.env.cmd {
            Command::Revert { what, .. } => format!("the revert of {what}"),
            _ => feed::text(&last.env, &last.description),
        };
        if !dropped.is_empty() {
            what = format!("{what}, and {} later change{} that needed it", dropped.len(), if dropped.len() == 1 { "" } else { "s" });
        }
        let reverted = range;
        let cmd = Command::Revert { snapshot: command::snapshot(&state), what, from: *reverted.start(), to: *reverted.end() };
        let env = Envelope::new(cmd, self.seeds.next_u64(), (self.clock)(), author.to_string());
        if side.is_some_and(|s| s.secrets().in_text(env.cmd.revert_text())) {
            return Err("this change can't be reverted".into());
        }
        let applied = self.apply_envelope_by(engine, id, env, author).map_err(|r| r.reason)?;
        let stayed = self.tellable(id, player, stayed);
        if !applied.accepted.changed {
            return Err(match handover::stayed(&stayed) {
                Some(s) => format!("reverting it changes nothing: {s}"),
                None => "reverting it changes nothing (a later change already undid it)".into(),
            });
        }
        Ok(Reverted { applied, reverted, dropped, stayed })
    }

    /// The character as it was at `version`, when that is in the log
    /// window (or is the window's base): the base with the entries up to
    /// it applied again.
    pub fn state_at(&self, engine: &Engine, id: &CharacterId, version: u64) -> Option<Character> {
        let c = self.chars.get(id)?;
        let base = c.window_base();
        if version < base || version > c.version {
            return None;
        }
        if version == c.version {
            return Some(c.ch.clone());
        }
        let mut state = c.base.clone();
        for i in c.log.iter().take((version - base) as usize) {
            if command::apply(&mut state, engine, &i.entry.env).is_err() {
                return None;
            }
        }
        Some(state)
    }

    /// The current state of `id` as a snapshot, and its version (made once
    /// per version).
    pub fn current_snapshot(&mut self, id: &CharacterId) -> Option<(u64, Vec<u8>)> {
        let c = self.chars.get_mut(id)?;
        let v = c.version;
        Some((v, c.snapshot()))
    }

    /// The oldest version [`Authority::state_at`] can rebuild.
    pub fn window_base(&self, id: &CharacterId) -> Option<u64> {
        self.chars.get(id).map(CharState::window_base)
    }

    /// Sets character `id` to `state` (how it was at `version`) as a new
    /// version on `author`'s behalf: everything after `version` is taken
    /// back, and nothing is lost (the history keeps it, and a revert of
    /// this brings it back). But what changed hands since stays where it
    /// is now ([`crate::handover`]). `history`: the changes that may be
    /// older than the log windows, of this character after `version` and
    /// of the others.
    pub fn restore_to(&mut self, engine: &Engine, id: &CharacterId, version: u64, state: &Character, author: EndpointId, history: &[(CharacterId, Entry)]) -> Result<Reverted, String> {
        let current = self.version(id).ok_or_else(|| format!("no character {id} in this campaign"))?;
        if version >= current {
            return Err("that is the current version".into());
        }
        let what = format!("everything after version {version}");
        let player = self.is_player(&author);
        let env = Envelope::new(Command::TakeItem { guid: String::new() }, self.seeds.next_u64(), (self.clock)(), author.to_string());
        let (mut state, c) = (state.clone(), &self.chars[id]);
        let base = c.window_base();
        let older = history.iter().filter(|(i, e)| i == id && e.version > version && e.version <= base).map(|(_, e)| e);
        let since: Vec<&Entry> = older.chain(c.log.iter().map(|i| &i.entry).filter(|e| e.version > version)).collect();
        let receipts = if handover::taken(since.iter().copied()) { self.receipts(id, history) } else { Vec::new() };
        let stayed = handover::settle(engine, &mut state, &c.ch, &since, &receipts, &env);
        let cmd = Command::Revert { snapshot: command::snapshot(&state), what, from: version + 1, to: current };
        let env = Envelope::new(cmd, self.seeds.next_u64(), (self.clock)(), author.to_string());
        let applied = self.apply_envelope_by(engine, id, env, author).map_err(|r| r.reason)?;
        let stayed = self.tellable(id, player, stayed);
        if !applied.accepted.changed {
            return Err(match handover::stayed(&stayed) {
                Some(s) => format!("going back to that version changes nothing: {s}"),
                None => "going back to that version changes nothing".into(),
            });
        }
        Ok(Reverted { applied, reverted: version + 1..=current, dropped: Vec::new(), stayed })
    }

    /// What the characters other than `id` received, as far as it is
    /// known here or in `history`.
    fn receipts(&self, id: &CharacterId, history: &[(CharacterId, Entry)]) -> Vec<Entry> {
        let here = self.chars.iter().flat_map(|(i, c)| c.log.iter().map(move |l| (i, &l.entry)));
        here.chain(history.iter().map(|(i, e)| (i, e))).filter(|(i, e)| *i != id && matches!(e.env.cmd, Command::ReceiveItem { .. })).map(|(_, e)| e.clone()).collect()
    }

    /// Of the items `names`, those the one who asked may read of.
    fn tellable(&self, id: &CharacterId, player: bool, mut names: Vec<String>) -> Vec<String> {
        if let Some(side) = self.chars.get(id).and_then(|c| c.side.as_ref()).filter(|_| player) {
            names.retain(|n| !side.secrets().in_text(n));
        }
        names
    }

    /// The log entries made since the last call, oldest first (what
    /// [`crate::journal`] keeps until the next save).
    pub fn take_applied(&mut self) -> Vec<(CharacterId, Entry)> {
        std::mem::take(&mut self.applied)
    }

    /// Applies a journal entry again after a restart: `Ok(true)` when it
    /// was the next change of its character, `Ok(false)` when the saved
    /// state already has it (or the character is gone), `Err` when it
    /// does not fit (a gap, or it no longer applies the same way).
    pub fn replay(&mut self, engine: &Engine, id: &CharacterId, entry: &Entry) -> Result<bool, String> {
        let Some(c) = self.chars.get(id) else { return Ok(false) };
        if entry.version <= c.version {
            return Ok(false);
        }
        if entry.version != c.version + 1 {
            return Err(format!("{id}: the journal has version {} but the saved state is at {}", entry.version, c.version));
        }
        if entry.op.origin == self.origin {
            self.next_seq = self.next_seq.max(entry.op.seq);
        }
        let op = Op { id: entry.op, env: entry.env.clone() };
        match self.run_op(engine, id, entry.author, &op, false, Via::Journal) {
            Outcome::Accepted(a) if a.changed && a.version == entry.version => Ok(true),
            other => Err(format!("{id}: version {} did not apply again ({other:?})", entry.version)),
        }
    }

    // ----- dice rolls -----

    /// The roll log, oldest first.
    pub fn rolls(&self) -> &VecDeque<TableRoll> {
        &self.rolls
    }

    /// The `seq` of the newest roll taken (0 before the first).
    pub fn roll_seq(&self) -> u64 {
        self.roll_seq
    }

    pub fn roll_settings(&self) -> RollSettings {
        self.roll_settings
    }

    /// Who sees which rolls from now on (the campaign file's settings).
    /// The campaign's rules (`None`: none). Returns the characters that
    /// required rules must switch (the caller switches them with a
    /// command, so the change is logged and reaches everyone).
    pub fn set_rules(&mut self, rules: Option<CampaignRules>) -> Vec<CharacterId> {
        self.rules = rules.filter(|r| !r.preset.trim().is_empty());
        self.membership_rev += 1;
        match self.rules.as_ref().filter(|r| r.required) {
            Some(r) => self.chars.iter().filter(|(_, c)| c.ch.field("settings") != r.preset).map(|(id, _)| id.clone()).collect(),
            None => Vec::new(),
        }
    }

    pub fn rules(&self) -> Option<&CampaignRules> {
        self.rules.as_ref()
    }

    /// The name of the preset `key` names, for messages.
    fn ruleset_name(&self, key: &str) -> String {
        self.ruleset_for(key).map(|r| r.name.clone()).or_else(|| self.builtin_doc(key).map(|d| d.name.clone())).unwrap_or_else(|| key.to_owned())
    }

    pub fn set_roll_settings(&mut self, s: RollSettings) {
        self.roll_settings = s;
    }

    fn roll_seen(&self, id: &RollId) -> bool {
        self.roll_seen_set.contains(id)
    }

    /// Logs a roll: newest last, the oldest dropped past [`ROLL_LOG`].
    fn log_roll(&mut self, mut r: TableRoll) -> TableRoll {
        self.roll_seq += 1;
        r.seq = self.roll_seq;
        self.rolls.push_back(r.clone());
        while self.rolls.len() > ROLL_LOG {
            self.rolls.pop_front();
        }
        if self.roll_seen_set.insert(r.id) {
            self.roll_seen.push_back(r.id);
        }
        while self.roll_seen.len() > ROLL_SEEN_LIMIT {
            if let Some(old) = self.roll_seen.pop_front() {
                self.roll_seen_set.remove(&old);
            }
        }
        self.rolled.push(r.clone());
        r
    }

    /// A member's rolls. Each is logged once (one delivered again is only
    /// answered), with the character's name as the GM has it; one whose
    /// dice do not fit its pool, or for a character that is not theirs,
    /// is dropped (and answered, so it is not sent forever). Returns the
    /// answer and the members to tell.
    pub fn submit_rolls(&mut self, peer: EndpointId, reports: Vec<RollReport>) -> Result<(Vec<RollId>, Vec<EndpointId>), String> {
        let role = self.role(&peer).ok_or("not a member of this campaign")?;
        let (author_name, _) = feed::member_label(&self.member_infos(), &peer);
        let mut taken = Vec::new();
        let mut any = false;
        for rep in reports {
            taken.push(rep.id);
            if self.roll_seen(&rep.id) {
                continue;
            }
            if let Err(e) = rep.roll.check() {
                tracing::warn!("{}: dropped a roll whose dice do not add up ({e})", peer.fmt_short());
                continue;
            }
            let who = match &rep.character {
                Some(c) if self.can_see(&peer, c) => self.chars[c].name.clone(),
                Some(c) => {
                    tracing::warn!("{}: dropped a roll for character {c}, which is not theirs", peer.fmt_short());
                    continue;
                }
                None => author_name.clone(),
            };
            let who = match (&rep.character, rep.who.as_deref().map(str::trim)) {
                (None, Some(w)) if role == Role::Gm && !w.is_empty() => w.to_owned(),
                _ => who,
            };
            // To chosen players: members only, each once.
            let mut to = if rep.private { Vec::new() } else { rep.to };
            to.sort();
            to.dedup();
            if to.len() > 100 || to.iter().any(|m| self.role(m).is_none()) {
                tracing::warn!("{}: dropped a roll for someone not in the campaign", peer.fmt_short());
                continue;
            }
            let r = self.log_roll(TableRoll { seq: 0, id: rep.id, author: peer, author_name: author_name.clone(), author_role: role, character: rep.character, who, open: !rep.private, roll: rep.roll, request: rep.request, to });
            if let Some(c) = r.character.filter(|c| role == Role::Gm && r.open && self.names_hidden(c, &r.roll)) {
                let at = (self.clock)();
                self.tell_withheld(&[c], false, at);
            }
            any = true;
        }
        let notify = if any { self.members.keys().copied().filter(|p| *p != peer && *p != self.me).collect() } else { Vec::new() };
        Ok((taken, notify))
    }

    /// A roll of the GM's at this authority: for `character` (an NPC or a
    /// player's character; `None` for a combatant without one), shown as
    /// `who`; `open` shows it to players. Returns it as logged and the
    /// members to tell.
    pub fn add_gm_roll(&mut self, character: Option<CharacterId>, who: &str, open: bool, roll: RollRecord) -> (TableRoll, Vec<EndpointId>) {
        self.next_roll += 1;
        let id = RollId { origin: self.origin, seq: self.next_roll };
        let (author_name, _) = feed::member_label(&self.member_infos(), &self.me);
        let character = character.filter(|c| self.chars.contains_key(c));
        let r = self.log_roll(TableRoll { seq: 0, id, author: self.me, author_name, author_role: Role::Gm, character, who: who.to_owned(), open, roll, request: None, to: Vec::new() });
        let notify = if open { self.members.keys().copied().filter(|p| *p != self.me).collect() } else { Vec::new() };
        (r, notify)
    }

    /// Whether `peer` (with `role`) is sent `r`: a GM every roll but their
    /// own, a player the GM's open rolls and, when the settings allow it,
    /// the other players' open ones. Nobody is sent their own rolls back.
    fn sees_roll(&self, peer: &EndpointId, role: Role, r: &TableRoll) -> bool {
        if r.author == *peer {
            return false;
        }
        // Rolled with something its player must not know of.
        if role != Role::Gm && r.character.as_ref().is_some_and(|c| self.names_hidden(c, &r.roll)) {
            return false;
        }
        // To chosen players: they (and the GM) see it, whatever the settings.
        if r.open && !r.to.is_empty() {
            return role == Role::Gm || r.to.contains(peer);
        }
        match (role, r.author_role) {
            (Role::Gm, _) => true,
            (_, Role::Gm) => r.open,
            _ => r.open && self.roll_settings.players_see_each_other,
        }
    }

    /// The rolls `peer` may see and was not sent yet, as it may see them
    /// (without the id of a character it does not see).
    pub fn rolls_for(&self, peer: &EndpointId) -> Vec<TableRoll> {
        let Some(role) = self.role(peer) else { return Vec::new() };
        let from = self.roll_cursor.get(peer).copied().unwrap_or(0);
        self.rolls
            .iter()
            .filter(|r| r.seq > from && self.sees_roll(peer, role, r))
            .map(|r| {
                let mut r = r.clone();
                if r.character.as_ref().is_some_and(|c| !self.can_see(peer, c)) {
                    r.character = None;
                }
                r
            })
            .collect()
    }

    fn has_rolls_for(&self, peer: &EndpointId) -> bool {
        let Some(role) = self.role(peer) else { return false };
        let from = self.roll_cursor.get(peer).copied().unwrap_or(0);
        self.rolls.iter().rev().take_while(|r| r.seq > from).any(|r| self.sees_roll(peer, role, r))
    }

    /// The rolls taken since the last call, oldest first (what
    /// [`crate::journal`] keeps until the next save).
    pub fn take_rolled(&mut self) -> Vec<TableRoll> {
        std::mem::take(&mut self.rolled)
    }

    /// Takes a journaled roll again after a restart: `true` when the
    /// saved state did not have it.
    pub fn replay_roll(&mut self, r: &TableRoll) -> bool {
        if self.roll_seen(&r.id) {
            return false;
        }
        if r.id.origin == self.origin {
            self.next_roll = self.next_roll.max(r.id.seq);
        }
        self.log_roll(r.clone());
        true
    }

    // ----- the chat -----

    /// The chat, oldest first.
    pub fn chat(&self) -> &VecDeque<ChatLine> {
        &self.chat
    }

    fn log_chat(&mut self, mut line: ChatLine) -> ChatLine {
        self.chat_seq += 1;
        line.seq = self.chat_seq;
        self.chat.push_back(line.clone());
        while self.chat.len() > CHAT_LOG {
            self.chat.pop_front();
        }
        self.chat_seen.push_back(line.id);
        while self.chat_seen.len() > ROLL_SEEN_LIMIT {
            self.chat_seen.pop_front();
        }
        line
    }

    /// A member's chat post. A roll request is the GM's only, addressed to
    /// the players of its characters; a private line goes to the GM. A
    /// free roll's dice must fit its expression. Returns the line (`None`
    /// when this post was taken before) and the members to tell.
    pub fn post_chat(&mut self, peer: EndpointId, post: ChatPost, at: i64) -> Result<(Option<ChatLine>, Vec<EndpointId>), String> {
        let role = self.role(&peer).ok_or("not a member of this campaign")?;
        if self.chat_seen.contains(&post.id) {
            return Ok((None, Vec::new()));
        }
        let (author_name, _) = feed::member_label(&self.member_infos(), &peer);
        let character = post.character.filter(|c| self.can_see(&peer, c));
        let who = character.as_ref().map(|c| self.chars[c].name.clone()).unwrap_or_else(|| author_name.clone());
        let audience = match &post.body {
            ChatBody::Text(t) | ChatBody::Emote(t) | ChatBody::Whisper { text: t, .. } if t.trim().is_empty() => return Err("an empty message".into()),
            ChatBody::Text(t) | ChatBody::Emote(t) | ChatBody::Whisper { text: t, .. } if t.len() > 4000 => return Err("the message is too long".into()),
            // A whisper: the one member (the GM and the author see every
            // line they may).
            ChatBody::Whisper { to, .. } => {
                if self.role(to).is_none() {
                    return Err("no such member to whisper to".into());
                }
                Audience::Members(vec![*to])
            }
            ChatBody::Dice(r) if !r.is_valid() => return Err("the dice do not fit the roll".into()),
            ChatBody::System(_) => return Err("only the server writes system lines".into()),
            ChatBody::Request(ask) => {
                if role != Role::Gm {
                    return Err("only the GM asks for rolls".into());
                }
                let mut to: Vec<EndpointId> = ask.characters.iter().filter_map(|c| self.owner(c)).collect();
                to.sort();
                to.dedup();
                Audience::Members(to)
            }
            _ if post.private => Audience::Gm,
            // To chosen players: members only, each once.
            _ if !post.to.is_empty() => {
                let mut to = post.to.clone();
                to.sort();
                to.dedup();
                if to.len() > 100 || to.iter().any(|m| self.role(m).is_none()) {
                    return Err("no such member to write to".into());
                }
                Audience::Members(to)
            }
            _ => Audience::Everyone,
        };
        let line = self.log_chat(ChatLine { seq: 0, at, id: post.id, author: peer, author_name, author_role: role, character, who, audience, body: post.body });
        let notify = self.members.keys().copied().filter(|p| *p != peer && *p != self.me && self.sees_chat(p, &line)).collect();
        if role == Role::Gm && line.audience != Audience::Gm {
            let of: Vec<CharacterId> = match &line.body {
                ChatBody::Request(ask) if ask.characters.iter().any(|c| self.names_hidden(c, ask)) => ask.characters.clone(),
                ChatBody::Dice(r) => line.character.iter().filter(|c| self.names_hidden(c, r)).cloned().collect(),
                _ => Vec::new(),
            };
            self.tell_withheld(&of, false, at);
        }
        Ok((Some(line), notify))
    }

    /// A line from the server itself ("Anna joined").
    pub fn system_chat(&mut self, text: &str, at: i64) -> Vec<EndpointId> {
        let me = self.me;
        let line = self.system_line(text.to_owned(), Audience::Everyone, None, at);
        self.members.keys().copied().filter(|p| *p != me && self.sees_chat(p, &line)).collect()
    }

    fn system_line(&mut self, text: String, audience: Audience, character: Option<CharacterId>, at: i64) -> ChatLine {
        let id = RollId { origin: self.origin, seq: self.chat_seq + (1 << 40) };
        self.log_chat(ChatLine { seq: 0, at, id, author: self.me, author_name: String::new(), author_role: Role::Gm, character, who: String::new(), audience, body: ChatBody::System(text) })
    }

    fn sees_chat(&self, peer: &EndpointId, line: &ChatLine) -> bool {
        let Some(role) = self.role(peer) else { return false };
        if line.author == *peer || role == Role::Gm {
            return true;
        }
        let secret = match &line.body {
            ChatBody::Dice(r) => line.character.as_ref().is_some_and(|c| self.names_hidden(c, r)),
            ChatBody::Request(ask) => ask.characters.iter().any(|c| self.names_hidden(c, ask)),
            _ => false,
        };
        if secret {
            return false;
        }
        match &line.audience {
            Audience::Everyone => true,
            Audience::Gm => false,
            Audience::Members(m) => m.contains(peer),
        }
    }

    /// The chat lines `peer` may see and was not sent yet (their own
    /// included, so every app shows the server's order).
    pub fn chat_for(&self, peer: &EndpointId) -> Vec<ChatLine> {
        let from = self.chat_cursor.get(peer).copied().unwrap_or(0);
        self.chat.iter().filter(|l| l.seq > from && self.sees_chat(peer, l)).cloned().collect()
    }

    fn has_chat_for(&self, peer: &EndpointId) -> bool {
        let from = self.chat_cursor.get(peer).copied().unwrap_or(0);
        self.chat.iter().rev().take_while(|l| l.seq > from).any(|l| self.sees_chat(peer, l))
    }

    // ----- the GM's view -----

    /// Something [`GmState`] shows changed: GM devices are sent it again.
    pub fn gm_changed(&mut self) {
        self.gm_rev += 1;
    }

    /// Whether `peer` is a GM device that was not sent the latest
    /// [`GmState`].
    pub fn gm_state_stale(&self, peer: &EndpointId) -> bool {
        *peer != self.me && self.role(peer) == Some(Role::Gm) && self.gm_sent.get(peer) != Some(&(self.gm_rev, self.membership_rev))
    }

    /// Marks [`GmState`] as sent to `peer`.
    pub fn mark_gm_state_sent(&mut self, peer: EndpointId) {
        self.gm_sent.insert(peer, (self.gm_rev, self.membership_rev));
    }

    /// The campaign document's version (0: none) and the document.
    pub fn campaign_doc(&self) -> (u64, &[u8]) {
        self.doc.as_ref().map_or((0, &[][..]), |(v, d)| (*v, d.as_slice()))
    }

    /// The GM writes the campaign document (see
    /// [`crate::msg::AdminRequest::PutCampaignDoc`]): `Ok(new version)`,
    /// or `Err` with the current version when `base` is not it.
    pub fn put_campaign_doc(&mut self, base: u64, doc: Vec<u8>) -> Result<u64, u64> {
        let now = self.doc.as_ref().map_or(0, |(v, _)| *v);
        if base != now {
            return Err(now);
        }
        self.doc = Some((now + 1, doc));
        Ok(now + 1)
    }

    /// Marks campaign document `version` as had by `peer`.
    pub fn mark_campaign_doc_sent(&mut self, peer: EndpointId, version: u64) {
        self.doc_sent.insert(peer, version);
    }

    /// The campaign document for `peer` when it is a GM device that was
    /// not sent the current one.
    pub fn campaign_doc_for(&self, peer: &EndpointId) -> Option<ServerMessage> {
        let (version, doc) = self.doc.as_ref()?;
        (*peer != self.me && self.role(peer) == Some(Role::Gm) && self.doc_sent.get(peer) != Some(version)).then(|| ServerMessage::CampaignDoc { version: *version, doc: doc.clone() })
    }

    /// The GM's view of the campaign; `online` are the connected devices.
    pub fn gm_state(&self, online: &[EndpointId]) -> GmState {
        let invites = self
            .invites
            .values()
            .map(|i| InviteInfo { id: i.id, label: i.label.clone(), member: i.secret.clone(), created: i.created, expires: i.expires, assign: i.assign.clone(), claimed: i.claimed.as_ref().map(|c| (c.node, c.at)), revoked: i.revoked })
            .collect();
        let members = self
            .members
            .iter()
            .filter(|(p, _)| **p != self.me)
            .map(|(p, m)| MemberState { id: *p, role: m.role, name: if m.name.is_empty() { feed::short_name(p) } else { m.name.clone() }, invite: m.invite, last_seen: m.last_seen, online: online.contains(p) })
            .collect();
        let revertible_from = self.chars.iter().map(|(id, c)| (id.clone(), c.window_base() + 1)).collect();
        GmState { invites, members, feed: self.feed.iter().rev().take(300).rev().cloned().collect(), roll_settings: self.roll_settings, revertible_from, ai_keys: Vec::new() }
    }

    // ----- what members are sent -----

    /// A member joined (or rejoined) with what they have. Returns the
    /// membership and a push for every visible character they are behind
    /// on, and counts both as delivered.
    pub fn join(&mut self, peer: EndpointId, name: &str, have: &[Have]) -> Result<(Membership, Vec<Push>), String> {
        if !name.trim().is_empty() && peer != self.me {
            if let Some(m) = self.members.get_mut(&peer) {
                if m.name != name.trim() {
                    m.name = name.trim().to_owned();
                    self.membership_rev += 1;
                }
            }
        }
        let membership = self.membership(&peer).ok_or("not a member of this campaign")?;
        self.mark_membership_sent(peer);
        // A (new) copy of the GM's: sent the campaign document again.
        self.doc_sent.remove(&peer);
        let mut pushes = Vec::new();
        let player = self.is_player(&peer);
        for id in self.visible(&peer) {
            let c = self.chars.get_mut(&id).expect("visible");
            if let Some(h) = have.iter().find(|h| h.character == id) {
                c.catch_up(&id, h.version);
            }
            let push = match have.iter().find(|h| h.character == id) {
                Some(h) if h.version == c.version && h.hash == c.hash_now(player) => None,
                Some(h) => Some(c.push_from(&id, player, h.version, Some(h.hash), false)),
                None => Some(c.push_from(&id, player, 0, None, true)),
            };
            let v = c.version;
            if let Some(p) = push {
                pushes.push(p);
            }
            self.mark_delivered(peer, &id, v);
        }
        Ok((membership, pushes))
    }

    /// A snapshot for a client whose copy drifted.
    pub fn resync(&mut self, peer: EndpointId, req: &ResyncRequest) -> Result<Push, String> {
        self.check_access(&peer, &req.character)?;
        let player = self.is_player(&peer);
        let c = self.chars.get_mut(&req.character).expect("checked");
        c.catch_up(&req.character, req.have_version);
        let push = c.push_from(&req.character, player, req.have_version, None, true);
        let v = c.version;
        self.mark_delivered(peer, &req.character, v);
        Ok(push)
    }

    /// The push that brings `peer` up to date on `id` from what it was
    /// last sent, if it is behind. Call [`Authority::mark_delivered`] once
    /// it was sent.
    pub fn push_for(&mut self, peer: &EndpointId, id: &CharacterId) -> Option<Push> {
        if !self.can_see(peer, id) {
            return None;
        }
        let have = self.delivered.get(&(*peer, id.clone())).copied();
        let player = self.is_player(peer);
        let c = self.chars.get_mut(id)?;
        match have {
            Some(v) if v >= c.version => None,
            Some(v) => Some(c.push_from(id, player, v, None, false)),
            None => Some(c.push_from(id, player, 0, None, true)),
        }
    }

    pub fn mark_delivered(&mut self, peer: EndpointId, id: &CharacterId, version: u64) {
        let e = self.delivered.entry((peer, id.clone())).or_insert(0);
        *e = (*e).max(version);
    }

    /// Whether `peer` has not been told the latest membership (or the
    /// presets its characters use changed).
    pub fn membership_stale(&self, peer: &EndpointId) -> bool {
        self.membership_sent.get(peer).is_none_or(|v| *v < self.membership_rev) || self.presets_sent.get(peer).map_or(&[][..], Vec::as_slice) != self.wanted_hashes(peer).as_slice()
    }

    pub fn mark_membership_sent(&mut self, peer: EndpointId) {
        self.membership_sent.insert(peer, self.membership_rev);
        let sent = self.wanted_hashes(&peer);
        self.presets_sent.insert(peer, sent);
    }

    /// Everything `peer` has not been sent yet: the membership when it
    /// changed, pushes, rolls and chat lines. Call [`Authority::mark_sent`] for each message that was
    /// delivered and [`Authority::requeue`] for each that was not.
    pub fn outgoing_for(&mut self, peer: &EndpointId) -> Vec<ServerMessage> {
        let mut out = Vec::new();
        if self.role(peer).is_none() || *peer == self.me {
            return out;
        }
        if self.membership_stale(peer) {
            if let Some(m) = self.membership(peer) {
                out.push(ServerMessage::Membership(m));
            }
        }
        for id in self.visible(peer) {
            if let Some(p) = self.push_for(peer, &id) {
                out.push(ServerMessage::Push(p));
            }
        }
        let rolls = self.rolls_for(peer);
        if !rolls.is_empty() {
            out.push(ServerMessage::Rolls(rolls));
        }
        let chat = self.chat_for(peer);
        if !chat.is_empty() {
            out.push(ServerMessage::Chat(chat));
        }
        out
    }

    /// Whether [`Authority::outgoing_for`] would return anything.
    pub fn has_outgoing(&self, peer: &EndpointId) -> bool {
        if self.role(peer).is_none() || *peer == self.me {
            return false;
        }
        self.membership_stale(peer)
            || self.has_chat_for(peer)
            || self.visible(peer).iter().any(|id| self.delivered.get(&(*peer, id.clone())).is_none_or(|v| *v < self.chars[id].version))
            || self.has_rolls_for(peer)
    }

    /// `msg` reached `peer`: count what it carried as
    /// delivered.
    pub fn mark_sent(&mut self, peer: EndpointId, msg: &ServerMessage) {
        match msg {
            ServerMessage::Membership(m) | ServerMessage::Joined { membership: m, .. } => {
                self.membership_sent.insert(peer, self.membership_rev);
                self.presets_sent.insert(peer, m.presets.iter().map(|p| PresetHash { key: p.key.clone(), hash: p.hash }).collect());
            }
            ServerMessage::Push(p) => self.mark_delivered(peer, &p.character, p.version),
            ServerMessage::Ack(a) => self.mark_delivered(peer, &a.character, a.update.version),
            ServerMessage::Rolls(rolls) => {
                if let Some(last) = rolls.iter().map(|r| r.seq).max() {
                    let c = self.roll_cursor.entry(peer).or_insert(0);
                    *c = (*c).max(last);
                }
            }
            ServerMessage::Chat(lines) => {
                if let Some(last) = lines.iter().map(|l| l.seq).max() {
                    let c = self.chat_cursor.entry(peer).or_insert(0);
                    *c = (*c).max(last);
                }
            }
            ServerMessage::GmState(_) => {
                self.gm_sent.insert(peer, (self.gm_rev, self.membership_rev));
            }
            ServerMessage::CampaignDoc { version, .. } => {
                self.doc_sent.insert(peer, *version);
            }
            ServerMessage::Error(_) | ServerMessage::Denied(_) | ServerMessage::RollsTaken(_) | ServerMessage::Admin(_) | ServerMessage::History(_) | ServerMessage::Scenes(_) | ServerMessage::BlobToken { .. } | ServerMessage::Ping(_) | ServerMessage::Knowledge(_) | ServerMessage::Notes(_) | ServerMessage::Commlink(_) => {}
        }
    }

    /// Forget what `peer` was sent of `id`, so the next push is a
    /// snapshot.
    pub fn forget_delivered(&mut self, peer: &EndpointId, id: &CharacterId) {
        self.delivered.remove(&(*peer, id.clone()));
    }

    /// Members (other than this GM) with something not yet sent.
    pub fn members_behind(&self) -> Vec<EndpointId> {
        self.members.keys().copied().filter(|p| self.has_outgoing(p)).collect()
    }

    // ----- snapshots outside the lock -----

    /// The snapshots [`Authority::to_bytes`] would have to make. A host
    /// makes them ([`SnapshotJob::make`]) without holding its lock, then
    /// hands them back with [`Authority::put_snapshots`]: compressing a
    /// character takes up to seconds, and everything else waits for the
    /// lock meanwhile.
    pub fn save_snapshot_work(&self) -> Vec<SnapshotJob> {
        let mut out = Vec::new();
        for (id, c) in &self.chars {
            if c.base_snapshot.is_none() {
                out.push(SnapshotJob { id: id.clone(), what: Which::Base, version: c.window_base(), ch: c.base.clone() });
            }
            if !matches!(&c.snapshot, Some((v, _)) if *v == c.version) {
                out.push(SnapshotJob { id: id.clone(), what: Which::Now, version: c.version, ch: c.ch.clone() });
            }
        }
        out
    }

    /// The snapshots a push to `peer` would make: of the characters it
    /// sees (or only `only`) that it has no usable base for. `have` is
    /// what it says it has (a join); `None` goes by what it was sent.
    /// `force`: a snapshot in any case (a resync).
    pub fn push_snapshot_work(&self, peer: &EndpointId, only: Option<&CharacterId>, have: Option<&[Have]>, force: bool) -> Vec<SnapshotJob> {
        let mut out = Vec::new();
        let player = self.is_player(peer);
        for id in self.visible(peer) {
            if only.is_some_and(|o| *o != id) {
                continue;
            }
            let Some(c) = self.chars.get(&id) else { continue };
            if c.has_snapshot(player) {
                continue;
            }
            let from = match have {
                Some(have) => have.iter().find(|h| h.character == id).map(|h| (h.version, Some(h.hash))),
                None => self.delivered.get(&(*peer, id.clone())).map(|v| (*v, None)),
            };
            let needs = force
                || match from {
                    None => true,
                    Some((v, h)) => !c.hash_seen(player, v).is_some_and(|x| h.is_none_or(|h| h == x)),
                };
            if needs {
                let seen = c.side.as_ref().filter(|_| player).map(|s| s.character(&c.ch)).filter(|v| !std::ptr::eq(*v, &c.ch));
                out.push(SnapshotJob { id: id.clone(), what: if seen.is_some() { Which::View } else { Which::Now }, version: c.version, ch: seen.unwrap_or(&c.ch).clone() });
            }
        }
        out
    }

    /// Takes snapshots made outside the lock (those of a state that is
    /// gone meanwhile are dropped).
    pub fn put_snapshots(&mut self, made: Vec<MadeSnapshot>) {
        for m in made {
            let Some(c) = self.chars.get_mut(&m.id) else { continue };
            match m.what {
                Which::Base => {
                    if c.base_snapshot.is_none() && c.window_base() == m.version {
                        c.base_snapshot = Some(m.bytes);
                    }
                }
                Which::Now if c.version == m.version => c.snapshot = Some((m.version, m.bytes)),
                Which::View if c.version == m.version => {
                    if let Some(s) = &mut c.side {
                        s.put_snapshot(m.version, m.bytes);
                    }
                }
                _ => {}
            }
        }
    }

    // ----- persistence -----

    pub fn to_bytes(&mut self) -> Vec<u8> {
        for c in self.chars.values_mut() {
            c.base_snapshot();
        }
        let file = AuthorityFile {
            campaign: self.campaign,
            name: self.name.clone(),
            me: self.me,
            origin: self.origin,
            next_seq: self.next_seq,
            members: self.members.iter().map(|(k, v)| (*k, v.clone())).collect(),
            invites: self.invites.values().cloned().collect(),
            retired: self.retired.iter().copied().collect(),
            owner_changes: self.owner_changes.iter().cloned().collect(),
            characters: self
                .chars
                .iter()
                .map(|(id, c)| StoredCharacter {
                    id: id.clone(),
                    name: c.name.clone(),
                    owner: c.owner,
                    snapshot: match &c.snapshot {
                        Some((v, b)) if *v == c.version => b.clone(),
                        _ => command::snapshot(&c.ch),
                    },
                    version: c.version,
                    hash: c.hash,
                    base_hash: c.base_hash,
                    base: c.base_snapshot.clone().expect("made above"),
                    log: c.log.iter().cloned().collect(),
                    side: c.side.as_ref().map(Side::store),
                    seen: c.seen.order.iter().filter_map(|id| c.seen.map.get(id).map(|o| (*id, o.clone()))).collect(),
                })
                .collect(),
            delivered: self.delivered.iter().map(|((p, c), v)| (*p, c.clone(), *v)).collect(),
            membership_rev: self.membership_rev,
            membership_sent: self.membership_sent.iter().map(|(k, v)| (*k, *v)).collect(),
            presets_sent: self.presets_sent.iter().map(|(k, v)| (*k, v.clone())).collect(),
            feed: self.feed.iter().cloned().collect(),
            rolls: self.rolls.iter().cloned().collect(),
            roll_seq: self.roll_seq,
            next_roll: self.next_roll,
            roll_seen: self.roll_seen.iter().copied().collect(),
            roll_cursor: self.roll_cursor.iter().map(|(k, v)| (*k, *v)).collect(),
            roll_settings: self.roll_settings,
            rules: self.rules.clone(),
            rulesets: self.rulesets.values().cloned().collect(),
            chat: self.chat.iter().cloned().collect(),
            chat_seq: self.chat_seq,
            chat_seen: self.chat_seen.iter().copied().collect(),
            chat_cursor: self.chat_cursor.iter().map(|(k, v)| (*k, *v)).collect(),
            campaign_doc: self.doc.as_ref().map(|(v, d)| CampaignDocFile { version: *v, doc: d.clone() }),
            learning: self.learning.iter().map(|(k, v)| (*k, *v)).collect(),
        };
        persist::to_bytes(MAGIC, FORMAT, &file)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Authority, PersistError> {
        let f: AuthorityFile = persist::from_bytes(MAGIC, "campaign authority", FORMAT, LEGACY, bytes)?;
        let mut chars = BTreeMap::new();
        for s in f.characters {
            let mut ch = command::restore(&s.snapshot)?;
            let mut base = command::restore(&s.base)?;
            ch.settings_scope = Some(f.campaign.to_string());
            base.settings_scope = ch.settings_scope.clone();
            let mut seen = Seen::default();
            for (id, o) in s.seen {
                seen.insert(id, o);
            }
            let side = s.side.map(|x| Side::load(x, ch.settings_scope.clone())).transpose()?;
            chars.insert(
                s.id,
                CharState {
                    side,
                    name: s.name,
                    owner: s.owner,
                    ch,
                    version: s.version,
                    hash: s.hash,
                    log: s.log.into(),
                    base_hash: s.base_hash,
                    base,
                    base_snapshot: Some(s.base),
                    seen,
                    snapshot: Some((s.version, s.snapshot)),
                },
            );
        }
        Ok(Authority {
            campaign: f.campaign,
            name: f.name,
            me: f.me,
            origin: f.origin,
            next_seq: f.next_seq,
            seeds: Rng::from_time(),
            clock: now_ms,
            members: f.members.into_iter().collect(),
            learning: f.learning.into_iter().collect(),
            invites: f.invites.into_iter().map(|i| (i.id, i)).collect(),
            retired: f.retired.into_iter().collect(),
            owner_changes: f.owner_changes.into_iter().collect(),
            chars,
            delivered: f.delivered.into_iter().map(|(p, c, v)| ((p, c), v)).collect(),
            membership_rev: f.membership_rev,
            membership_sent: f.membership_sent.into_iter().collect(),
            rulesets: f.rulesets.into_iter().map(|r| (r.key.clone(), r)).collect(),
            presets: None,
            preset_docs: BTreeMap::new(),
            presets_sent: f.presets_sent.into_iter().collect(),
            feed: f.feed.into(),
            applied: Vec::new(),
            rolls: f.rolls.into(),
            roll_seq: f.roll_seq,
            next_roll: f.next_roll,
            roll_seen_set: f.roll_seen.iter().copied().collect(),
            roll_seen: f.roll_seen.into(),
            roll_cursor: f.roll_cursor.into_iter().collect(),
            roll_settings: f.roll_settings,
            rules: f.rules,
            rolled: Vec::new(),
            chat: f.chat.into(),
            chat_seq: f.chat_seq,
            chat_seen: f.chat_seen.into(),
            chat_cursor: f.chat_cursor.into_iter().collect(),
            gm_rev: 0,
            gm_sent: BTreeMap::new(),
            doc: f.campaign_doc.map(|d| (d.version, d.doc)),
            doc_sent: BTreeMap::new(),
        })
    }

    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        persist::write_atomic_private(path, &self.to_bytes())
    }

    pub fn load(path: &Path) -> Result<Authority, PersistError> {
        Authority::from_bytes(&std::fs::read(path)?)
    }
}

/// What a refused command tried to do, for the feed.
pub(crate) fn describe_intent(env: &Envelope) -> String {
    let dbg = format!("{:?}", env.cmd);
    let name = dbg.split([' ', '{', '(']).next().unwrap_or_default();
    feed::text(env, name)
}

const MAGIC: &[u8; 4] = b"CRSA";
/// 2: the log window's base state is stored (for reverts).
/// 3: per-player invites with member keys, retired nodes, the campaign
/// key generation. 4: the roll log. 5: settings presets (what each
/// member was sent, the members' built-ins; the membership in queued
/// mail carries presets). 6: authority servers (no mail, no campaign
/// keys; the chat; private rolls and roll requests). 7: MessagePack with
/// named fields (see `persist`; 6 still loads).
const FORMAT: u16 = 7;
/// The last postcard format.
const LEGACY: u16 = 6;
/// [`FORMAT`] as it starts a file (after the magic).
pub(crate) const FORMAT_BYTES: [u8; 2] = FORMAT.to_be_bytes();

/// The authority file: everything above, characters as snapshots.
#[derive(Serialize, Deserialize)]
struct AuthorityFile {
    campaign: CampaignId,
    name: String,
    me: EndpointId,
    origin: [u8; 16],
    next_seq: u64,
    members: Vec<(EndpointId, Member)>,
    invites: Vec<Invite>,
    retired: Vec<EndpointId>,
    owner_changes: Vec<CharacterId>,
    characters: Vec<StoredCharacter>,
    delivered: Vec<(EndpointId, CharacterId, u64)>,
    membership_rev: u64,
    membership_sent: Vec<(EndpointId, u64)>,
    presets_sent: Vec<(EndpointId, Vec<PresetHash>)>,
    feed: Vec<FeedEntry>,
    rolls: Vec<TableRoll>,
    roll_seq: u64,
    next_roll: u64,
    roll_seen: Vec<RollId>,
    roll_cursor: Vec<(EndpointId, u64)>,
    roll_settings: RollSettings,
    /// Since format 7 (older files have none).
    #[serde(default)]
    rules: Option<CampaignRules>,
    chat: Vec<ChatLine>,
    chat_seq: u64,
    chat_seen: Vec<RollId>,
    chat_cursor: Vec<(EndpointId, u64)>,
    /// The campaign's rulesets (older files have none: the server fills
    /// them from its settings folder, [`Authority::seed_rulesets`]).
    #[serde(default)]
    rulesets: Vec<Ruleset>,
    /// The GM's campaign document (older files have none).
    #[serde(default)]
    campaign_doc: Option<CampaignDocFile>,
    /// The GM's "Learning the rules" suggestions (older files have none).
    #[serde(default)]
    learning: Vec<(EndpointId, bool)>,
}

/// The GM's campaign document as the authority file keeps it.
#[derive(Serialize, Deserialize)]
struct CampaignDocFile {
    version: u64,
    doc: Vec<u8>,
}

/// One of the campaign's rulesets (a settings preset): what its
/// characters' `<settings>` names, and the preset's XML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ruleset {
    pub key: String,
    pub name: String,
    /// The preset's GUID (older characters name their preset by it).
    #[serde(default)]
    pub id: String,
    /// The `<settings>` element, as [`CharacterSettings::raw`] writes it.
    pub xml: String,
    /// [`CharacterSettings::content_hash`].
    pub hash: Hash,
}

impl Ruleset {
    /// Checks a ruleset someone sends: a settings file name for a key,
    /// and XML that reads as one preset.
    pub fn new(key: &str, xml: &str) -> Result<Ruleset, String> {
        let ok = !key.is_empty() && key.len() <= 200 && !key.starts_with('.') && !key.contains(['/', '\\']) && key.to_ascii_lowercase().ends_with(".xml");
        if !ok {
            return Err(format!("{key} is not a settings file name"));
        }
        let raw = chummer_core::settings::parse_settings_file(xml).map_err(|e| format!("{key}: {e}"))?;
        let p = CharacterSettings { raw, file: None, campaign: None };
        Ok(Ruleset { key: key.to_owned(), name: p.name(), id: p.id(), xml: p.raw.to_xml_string(), hash: p.content_hash() })
    }

    /// As members are sent it.
    pub fn shared(&self) -> SharedPreset {
        SharedPreset { key: self.key.clone(), name: self.name.clone(), hash: self.hash, xml: Some(self.xml.clone()) }
    }
}

#[derive(Serialize, Deserialize)]
struct StoredCharacter {
    id: CharacterId,
    name: String,
    owner: Option<EndpointId>,
    snapshot: Vec<u8>,
    version: u64,
    hash: Hash,
    base_hash: Hash,
    /// The state at the log window's base, as a snapshot.
    base: Vec<u8>,
    log: Vec<LogItem>,
    seen: Vec<(OpId, Outcome)>,
    /// What its player has of it (none until something is hidden on it,
    /// and in older files).
    #[serde(default)]
    side: Option<StoredSide>,
}
