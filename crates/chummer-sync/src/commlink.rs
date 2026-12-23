//! Commlinks: in-world messages between the characters and everyone else
//! in the campaign, kept by the campaign's server (`commlink.json` in its
//! folder, so a campaign moved or backed up keeps them).
//!
//! - **People:** a character of the campaign ([`Ident::Pc`]), or anyone
//!   else ([`Ident::Npc`]): a name written to for the first time is a new
//!   person ([`Who::Named`]), shared by name across the players.
//! - **Threads:** one automatic Party thread (every player character),
//!   Direct threads between two people, and Groups.
//! - **Who sees what:** the GM every thread; a player the shared threads
//!   one of their characters is in, and of the people only those they
//!   meet there. Each device is sent its own view, as the notes vault
//!   does.
//! - **The GM's hand:** the GM writes as anyone, at any place
//!   (`before`), with any in-game date; edits, moves and removes any
//!   message; prepares a thread unseen until it is shared. Players are
//!   sent such a message like any other: [`Message::author`] and
//!   [`Message::written_by_gm`] go to GMs only.
//! - **Order:** `pos` is a message's place in its thread, `seq` the order
//!   changes go out in (an edit gets a new one).
//! - **Unread:** counted here, per device. What is written into the past,
//!   pasted, or written before the thread was shared does not count.
//! - **Payments:** a player's is written in the characters' ledgers (an
//!   expense and a gain, through Commands) before it is sent, or refused
//!   (funds short). The GM's is a record; it moves money when asked to.
//! - **Photos and files** are blobs in the campaign's media store; a
//!   member may fetch one only from a message or a person they see.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use chummer_core::blob::{BlobId, BlobRef};
use chummer_net::EndpointId;
use serde::{Deserialize, Serialize};

use crate::CharacterId;

/// The most messages a campaign keeps (the oldest go first).
pub const MAX_MESSAGES: usize = 50_000;
/// The longest text of a message.
pub const MAX_TEXT: usize = 8 << 10;
/// The most messages pasted at once.
pub const MAX_PASTED: usize = 2_000;
/// The longest name, title or in-game date.
const MAX_NAME: usize = 200;
/// The most members of a thread.
const MAX_MEMBERS: usize = 200;
const SEEN_OPS: usize = 4096;
/// Between two messages' places, when there is a choice.
const GAP: u64 = 1 << 20;
/// The first message's place (room before it).
const FIRST: u64 = 1 << 40;

pub type ThreadId = u64;

/// Someone who is no character of the campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NpcId(pub u64);

/// Who writes and receives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Ident {
    Pc(CharacterId),
    Npc(NpcId),
}

/// Someone named in a change: known, or by name (found, or new).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Who {
    Is(Ident),
    Named(String),
}

impl From<Ident> for Who {
    fn from(i: Ident) -> Who {
        Who::Is(i)
    }
}

/// Someone as the apps show them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: Ident,
    pub name: String,
    pub portrait: Option<BlobRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Npc {
    id: NpcId,
    name: String,
    #[serde(default)]
    portrait: Option<BlobRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadKind {
    /// Every player character (and whom the GM added).
    Party,
    /// Two people.
    Direct,
    /// Chosen members, with or without a name.
    Group,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub kind: ThreadKind,
    /// Its name; empty: its members'.
    pub title: String,
    /// The members (the Party's as sent: every player character too).
    pub members: Vec<Ident>,
    /// Whether its members see it (else only the GM).
    #[serde(default = "yes")]
    pub shared: bool,
}

/// What a message holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Body {
    Text(String),
    Photo { picture: BlobRef, caption: String },
    File { blob: BlobId, name: String, size: u64 },
    /// Nuyen sent.
    Transfer { amount: u64, to: Ident, note: String },
    /// The message was removed (its place in the order stays).
    Removed,
}

impl Body {
    pub fn blob(&self) -> Option<&BlobId> {
        match self {
            Body::Photo { picture, .. } => Some(&picture.id),
            Body::File { blob, .. } => Some(blob),
            _ => None,
        }
    }

    fn check(&self) -> Result<(), String> {
        match self {
            Body::Text(t) if t.trim().is_empty() || t.len() > MAX_TEXT => Err("the message is empty or too long".into()),
            Body::Photo { caption: t, .. } | Body::File { name: t, .. } | Body::Transfer { note: t, .. } if t.len() > MAX_TEXT => Err("the message is too long".into()),
            Body::Transfer { amount: 0, .. } => Err("no amount to pay".into()),
            Body::Removed => Err("the message is empty".into()),
            b if b.blob().is_some_and(|b| !b.is_valid()) => Err("not a picture or file of the campaign".into()),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: u64,
    /// The campaign's order of changes (an edit gets a new one).
    pub seq: u64,
    /// Its place in the thread.
    #[serde(default)]
    pub pos: u64,
    pub thread: ThreadId,
    pub from: Ident,
    /// The device that wrote it (sent to GMs only).
    pub author: Option<EndpointId>,
    /// A GM wrote or changed it (sent to GMs only).
    #[serde(default)]
    pub written_by_gm: bool,
    /// Unix milliseconds (the server's clock; one written into the past
    /// has its neighbour's).
    pub at: i64,
    /// The in-game date ("Week 12, 2072 (Mar 21)"), with or without a time
    /// at its end ("…, 22:10"; see [`split_date`]).
    #[serde(default)]
    pub game_date: Option<String>,
    pub body: Body,
}

/// An in-game date's day, and the time it ends in, if it does.
pub fn split_date(d: &str) -> (&str, Option<&str>) {
    let d = d.trim();
    let start = d.rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let last = d.get(start..).unwrap_or_default();
    let time = last.split_once(':').is_some_and(|(h, m)| (1..=2).contains(&h.len()) && m.len() == 2 && h.parse::<u8>().is_ok_and(|h| h < 24) && m.parse::<u8>().is_ok_and(|m| m < 60));
    if time {
        (d[..start].trim_end().trim_end_matches(',').trim_end(), Some(last))
    } else {
        (d, None)
    }
}

/// A change a member sends; `op` is unique per device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommOp {
    pub op: u64,
    pub change: CommChange,
}

/// One message of a pasted conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pasted {
    pub from: Who,
    pub game_date: Option<String>,
    pub body: Body,
}

/// A change to one message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MessageChange {
    Body(Body),
    From(Who),
    Date(Option<String>),
    /// To the place before that message (`None`: the end).
    Before(Option<u64>),
}

/// Where a message goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// It stays where it is.
    Same,
    Before(u64),
    End,
}

/// One message of several that move together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub id: u64,
    pub place: Place,
    /// Its in-game date from now on.
    pub game_date: Option<String>,
    /// Its real time (none: as it is).
    pub at: Option<i64>,
}

/// A change to a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadChange {
    Title(String),
    Members(Vec<Who>),
    /// Seen by its members, or by the GM only. `notify`: its newest
    /// message counts as unread for them.
    Shared { on: bool, notify: bool },
}

/// A change to a person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersonChange {
    /// (Not a character's: that is the sheet's, as is the portrait.)
    Name(String),
    Portrait(Option<BlobRef>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommChange {
    /// A message from `from` in `thread`, or (none) to `to`: their Direct
    /// thread (made on first use). The rest is the GM's: its place
    /// (`None`: the end), its in-game date, whether a payment moves the
    /// money.
    Send { thread: Option<ThreadId>, to: Option<Who>, from: Who, body: Body, before: Option<u64>, game_date: Option<String>, move_money: bool },
    /// Read up to `seq` in `thread` (this device).
    Read { thread: ThreadId, seq: u64 },
    /// A thread of these members: two and no title a Direct one (the one
    /// there is, if there is one). A player's has a character of theirs.
    NewThread { title: String, members: Vec<Who>, shared: bool },
    /// The GM's from here on. A conversation at one place, all or nothing.
    SendMany { thread: ThreadId, before: Option<u64>, lines: Vec<Pasted> },
    EditMessage { id: u64, change: MessageChange },
    RemoveMessage { id: u64 },
    EditThread { id: ThreadId, change: ThreadChange },
    RemoveThread { id: ThreadId },
    EditPerson { id: Ident, change: PersonChange },
    /// Messages of one thread to other places and dates, in this order,
    /// all or nothing.
    MoveMessages { moves: Vec<Moved> },
    /// The campaign's clock.
    Clock(ClockChange),
}

/// What the GM does to the campaign's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockChange {
    /// It is this now: seconds since 1970 on the in-game calendar.
    Set(i64),
    /// So many seconds go by.
    Pass(i64),
    /// Whether it runs while a GM is connected.
    Run(bool),
    /// The campaign has none.
    Off,
}

/// The in-game now, as an app is told it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// Seconds since 1970 on the in-game calendar, when this was sent.
    pub at: i64,
    /// It runs while a GM is connected.
    pub running: bool,
    /// It is running at the moment.
    pub flows: bool,
}

/// The campaign's clock as kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Kept {
    at: i64,
    running: bool,
    /// Running since (real ms): `at` was then.
    since: Option<i64>,
}

impl Kept {
    fn at(&self, now: i64) -> i64 {
        self.at + self.since.map_or(0, |s| (now - s).max(0) / 1000)
    }

    fn stop(&mut self, now: i64) {
        self.at = self.at(now);
        self.since = None;
    }
}

/// The years a clock may be in (1900 to 9999), in seconds since 1970.
const CLOCK_RANGE: std::ops::RangeInclusive<i64> = -2_208_988_800..=253_402_300_799;

impl CommChange {
    /// A message at the end of `thread`.
    pub fn say(thread: ThreadId, from: Ident, body: Body) -> CommChange {
        CommChange::Send { thread: Some(thread), to: None, from: from.into(), body, before: None, game_date: None, move_money: false }
    }

    /// A message to `to`, in their Direct thread.
    pub fn say_to(to: impl Into<Who>, from: Ident, body: Body) -> CommChange {
        CommChange::Send { thread: None, to: Some(to.into()), from: from.into(), body, before: None, game_date: None, move_money: false }
    }
}

/// The server's answer, or a push: this device's view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommReply {
    /// All there is (the app forgets what it had).
    pub whole: bool,
    /// The order of changes this was taken at.
    pub at_seq: u64,
    pub threads: Vec<Thread>,
    /// Threads no longer seen.
    pub gone: Vec<ThreadId>,
    pub messages: Vec<Message>,
    /// Everyone this member knows (when they changed).
    pub people: Vec<Person>,
    /// Unread messages for this device, per thread (when they changed).
    pub unread: Vec<(ThreadId, u32)>,
    pub acked: Vec<u64>,
    pub refused: Vec<(u64, String)>,
    /// The campaign's clock, when it changed (`Some(None)`: it has none).
    pub clock: Option<Option<Clock>>,
}

impl CommReply {
    pub fn is_empty(&self) -> bool {
        !self.whole && self.threads.is_empty() && self.gone.is_empty() && self.messages.is_empty() && self.people.is_empty() && self.unread.is_empty() && self.acked.is_empty() && self.refused.is_empty() && self.clock.is_none()
    }
}

/// Who asks, as the server knows them.
#[derive(Debug, Clone, Default)]
pub struct Viewer {
    pub gm: bool,
    /// Their characters.
    pub mine: BTreeSet<CharacterId>,
}

/// What the store needs of the campaign: its characters and the ledgers.
pub trait Campaign {
    /// The players' characters (the Party).
    fn pcs(&self) -> Vec<CharacterId>;
    /// Every character, the GM's too.
    fn characters(&self) -> Vec<CharacterId>;
    /// A character's nuyen.
    fn nuyen(&self, c: &CharacterId) -> Option<f64>;
    /// A character's name.
    fn name(&self, c: &CharacterId) -> String;
    /// The Matrix icon on a character's sheet (none: the sheet says
    /// nothing of one; `Some(None)`: it has none).
    fn icon(&self, _c: &CharacterId) -> Option<Option<BlobRef>> {
        None
    }
    /// Writes one side of a transfer in a character's ledger: `gain`
    /// (received, or an expense taken back) or an expense.
    fn ledger(&mut self, c: &CharacterId, gain: bool, amount: u64, reason: &str) -> Result<(), String>;
    /// Whether a character's ledger takes an entry now (its sheet is
    /// here, not refusing changes).
    fn can_book(&self, c: &CharacterId) -> bool;
    /// The in-game date a character's calendar is at, when it has one.
    fn game_date(&self, c: &CharacterId) -> Option<String>;
}

/// A message as kept.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Stored {
    #[serde(flatten)]
    m: Message,
    /// The order it was new at, for unread counts (0: it never counts).
    /// None: a file of delta.11.
    #[serde(default)]
    fresh: Option<u64>,
    /// delta.11: held for want of a signal.
    #[serde(default, skip_serializing)]
    queued: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    threads: Vec<Thread>,
    npcs: Vec<Npc>,
    messages: Vec<Stored>,
    next_seq: u64,
    next_id: u64,
    read: Vec<(EndpointId, ThreadId, u64)>,
    #[serde(default)]
    portraits: Vec<(CharacterId, BlobRef)>,
    #[serde(default)]
    clock: Option<Kept>,
}

/// What a device was sent.
#[derive(Debug, Default)]
struct Sent {
    threads: BTreeMap<ThreadId, Thread>,
    /// The last message seq, per thread.
    cursor: BTreeMap<ThreadId, u64>,
    people: Vec<Person>,
    unread: BTreeMap<ThreadId, u32>,
    clock: Option<Kept>,
}

/// A campaign's commlinks on the server.
#[derive(Debug)]
pub struct CommStore {
    path: PathBuf,
    threads: BTreeMap<ThreadId, Thread>,
    npcs: BTreeMap<NpcId, Npc>,
    /// The characters' portraits the GM set in delta.11 (since then a
    /// character's picture is the Matrix icon on the sheet).
    portraits: BTreeMap<CharacterId, BlobRef>,
    /// By id.
    messages: BTreeMap<u64, Stored>,
    next_seq: u64,
    next_id: u64,
    read: BTreeMap<(EndpointId, ThreadId), u64>,
    sent: BTreeMap<EndpointId, Sent>,
    seen: VecDeque<(EndpointId, u64)>,
    seen_set: HashSet<(EndpointId, u64)>,
    clock: Option<Kept>,
    /// A GM is connected.
    gm_here: bool,
}

/// Who writes, and when.
struct Writer {
    peer: EndpointId,
    gm: bool,
    now: i64,
}

/// The Party thread's id.
pub const PARTY: ThreadId = 1;

impl CommStore {
    /// The store saved at `path` (none: empty). One that cannot be read is
    /// put aside, not written over.
    pub fn open(path: &Path) -> CommStore {
        let saved: Saved = match std::fs::read(path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                let aside = path.with_extension("json.unreadable");
                tracing::error!("{}: {e}; kept as {}", path.display(), aside.display());
                let _ = std::fs::rename(path, aside);
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        let mut threads: BTreeMap<ThreadId, Thread> = saved.threads.into_iter().map(|t| (t.id, t)).collect();
        threads.entry(PARTY).or_insert_with(|| Thread { id: PARTY, kind: ThreadKind::Party, title: String::new(), members: Vec::new(), shared: true });
        if let Some(p) = threads.get_mut(&PARTY).filter(|p| p.title == "Party") {
            p.title.clear();
        }
        let mut st = CommStore {
            path: path.to_owned(),
            threads,
            npcs: saved.npcs.into_iter().map(|n| (n.id, n)).collect(),
            portraits: saved.portraits.into_iter().collect(),
            messages: BTreeMap::new(),
            next_seq: saved.next_seq.max(1),
            next_id: saved.next_id.max(PARTY + 1),
            read: saved.read.into_iter().map(|(p, t, s)| ((p, t), s)).collect(),
            sent: BTreeMap::new(),
            seen: VecDeque::new(),
            seen_set: HashSet::new(),
            clock: saved.clock,
            gm_here: false,
        };
        // delta.11 had no places: the order it showed was by time. What it
        // held for want of a signal is delivered (new for its readers).
        let mut messages = saved.messages;
        if messages.iter().any(|m| m.fresh.is_none()) {
            messages.sort_by_key(|s| (s.m.at, s.m.seq));
            let mut last: BTreeMap<ThreadId, u64> = BTreeMap::new();
            for s in &mut messages {
                if std::mem::take(&mut s.queued) {
                    s.m.seq = st.seq();
                }
                s.fresh = Some(s.m.seq);
                let pos = last.entry(s.m.thread).and_modify(|p| *p += GAP).or_insert(FIRST);
                s.m.pos = *pos;
            }
        }
        // (Every app gets a fresh view after a restart: no removed ones.)
        // (A server that broke off: the clock ran until the last it knows of.)
        if let Some(c) = &mut st.clock {
            c.stop(messages.iter().map(|s| s.m.at).max().unwrap_or(0));
        }
        st.messages = messages.into_iter().filter(|s| s.m.body != Body::Removed).map(|s| (s.m.id, s)).collect();
        st
    }

    fn save(&self) {
        let s = Saved {
            threads: self.threads.values().cloned().collect(),
            npcs: self.npcs.values().cloned().collect(),
            messages: self.messages.values().cloned().collect(),
            next_seq: self.next_seq,
            next_id: self.next_id,
            read: self.read.iter().map(|((p, t), s)| (*p, *t, *s)).collect(),
            portraits: self.portraits.iter().map(|(c, p)| (c.clone(), p.clone())).collect(),
            clock: self.clock,
        };
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = crate::persist::write_atomic(&self.path, &serde_json::to_vec(&s).expect("commlinks serialise")) {
            tracing::warn!("could not save the commlinks: {e}");
        }
    }

    /// Whether a GM is connected (at `now`): the clock runs only then.
    /// Returns whether that changed it.
    pub fn gm_here(&mut self, here: bool, now: i64) -> bool {
        self.gm_here = here;
        let Some(c) = &mut self.clock else { return false };
        let run = here && c.running;
        if run == c.since.is_some() {
            return false;
        }
        c.stop(now);
        c.since = run.then_some(now);
        self.save();
        true
    }

    /// The in-game now (seconds since 1970), when the campaign has a clock.
    pub fn game_now(&self, now: i64) -> Option<i64> {
        self.clock.map(|c| c.at(now))
    }

    fn change_clock(&mut self, c: ClockChange, now: i64) -> Result<bool, String> {
        let old = self.clock;
        // (A new one runs: it stops when the GM goes.)
        let mut k = old.unwrap_or(Kept { at: 0, running: true, since: None });
        k.stop(now);
        match c {
            ClockChange::Off => {
                self.clock = None;
                return Ok(old.is_some());
            }
            ClockChange::Set(at) => k.at = at,
            _ if old.is_none() => return Err("the campaign has no in-game time yet".into()),
            ClockChange::Pass(by) => k.at = k.at.saturating_add(by),
            ClockChange::Run(on) => k.running = on,
        }
        if !CLOCK_RANGE.contains(&k.at) {
            return Err("no such date".into());
        }
        k.since = (k.running && self.gm_here).then_some(now);
        self.clock = Some(k);
        Ok(true)
    }

    pub fn messages(&self) -> impl Iterator<Item = &Message> {
        self.messages.values().map(|s| &s.m)
    }

    pub fn threads(&self) -> impl Iterator<Item = &Thread> {
        self.threads.values()
    }

    /// A thread with all its members (the Party's filled in).
    fn full(&self, t: &Thread, camp: &dyn Campaign) -> Thread {
        let mut t = t.clone();
        if t.kind == ThreadKind::Party {
            let extra = std::mem::take(&mut t.members);
            t.members = camp.pcs().into_iter().map(Ident::Pc).collect();
            for m in extra {
                if !t.members.contains(&m) {
                    t.members.push(m);
                }
            }
        }
        t
    }

    /// A thread as `v` sees it, if they do.
    fn view(&self, t: &Thread, v: &Viewer, camp: &dyn Campaign) -> Option<Thread> {
        let t = self.full(t, camp);
        (v.gm || t.shared && t.members.iter().any(|m| matches!(m, Ident::Pc(c) if v.mine.contains(c)))).then_some(t)
    }

    /// Apply a member's ops in order. Returns the answer (acked and
    /// refused: the rest comes from [`CommStore::outgoing`]) and whether
    /// anything changed.
    pub fn apply(&mut self, peer: EndpointId, v: &Viewer, ops: Vec<CommOp>, camp: &mut dyn Campaign, now: i64) -> (CommReply, bool) {
        let mut reply = CommReply::default();
        let mut changed = false;
        for op in ops {
            if self.seen_set.contains(&(peer, op.op)) {
                reply.acked.push(op.op);
                continue;
            }
            // A refused change leaves no new person or thread behind (the
            // messages are touched last, when nothing can fail any more).
            let before = (self.threads.clone(), self.npcs.clone(), self.next_id);
            match self.apply_one(peer, v, op.change, camp, now) {
                Ok(c) => {
                    reply.acked.push(op.op);
                    changed |= c;
                }
                Err(e) => {
                    (self.threads, self.npcs, self.next_id) = before;
                    reply.refused.push((op.op, e));
                }
            }
            self.seen.push_back((peer, op.op));
            self.seen_set.insert((peer, op.op));
            while self.seen.len() > SEEN_OPS {
                if let Some(old) = self.seen.pop_front() {
                    self.seen_set.remove(&old);
                }
            }
        }
        if changed {
            self.save();
        }
        (reply, changed)
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn seq(&mut self) -> u64 {
        let s = self.next_seq;
        self.next_seq += 1;
        s
    }

    /// Whom `w` means: someone known, or (by name) found or new.
    fn resolve(&mut self, w: &Who, v: &Viewer, camp: &dyn Campaign) -> Result<Ident, String> {
        match w {
            Who::Is(i) => {
                // (A player's own app knows only those they have met: any
                // other id is not theirs to use, or to learn a name by.)
                let known = match i {
                    Ident::Pc(c) if v.gm => camp.characters().contains(c),
                    Ident::Npc(n) if v.gm => self.npcs.contains_key(n),
                    Ident::Pc(c) if camp.pcs().contains(c) => true,
                    _ => self.people(v, camp).iter().any(|p| p.id == *i),
                };
                known.then(|| i.clone()).ok_or_else(|| "nobody of that name".into())
            }
            Who::Named(name) => {
                let name = name.trim();
                if name.is_empty() || name.len() > MAX_NAME {
                    return Err("a person needs a name".into());
                }
                let same = |n: &str| n.trim().to_lowercase() == name.to_lowercase();
                let mut chars = camp.pcs();
                if v.gm {
                    chars.extend(camp.characters());
                }
                if let Some(c) = chars.into_iter().find(|c| same(&camp.name(c))) {
                    return Ok(Ident::Pc(c));
                }
                if let Some(n) = self.npcs.values().find(|n| same(&n.name)) {
                    return Ok(Ident::Npc(n.id));
                }
                let id = NpcId(self.new_id());
                self.npcs.insert(id, Npc { id, name: name.to_owned(), portrait: None });
                Ok(Ident::Npc(id))
            }
        }
    }

    fn members(&mut self, list: &[Who], v: &Viewer, camp: &dyn Campaign) -> Result<Vec<Ident>, String> {
        if list.len() > MAX_MEMBERS {
            return Err("too many members".into());
        }
        let mut out: Vec<Ident> = Vec::new();
        for w in list {
            let i = self.resolve(w, v, camp)?;
            if !out.contains(&i) {
                out.push(i);
            }
        }
        Ok(out)
    }

    /// The Direct thread of two people that `v` sees.
    fn direct(&self, pair: &[Ident; 2], v: &Viewer, camp: &dyn Campaign) -> Option<ThreadId> {
        self.threads.values().find(|t| t.kind == ThreadKind::Direct && t.members.len() == 2 && pair.iter().all(|p| t.members.contains(p)) && self.view(t, v, camp).is_some()).map(|t| t.id)
    }

    /// Puts `i` in thread `t` (a third one makes a Direct one a Group).
    fn join(&mut self, t: ThreadId, i: &Ident, camp: &dyn Campaign) {
        let Some(th) = self.threads.get(&t) else { return };
        if self.full(th, camp).members.contains(i) {
            return;
        }
        let th = self.threads.get_mut(&t).expect("there");
        th.members.push(i.clone());
        if th.kind == ThreadKind::Direct && th.members.len() > 2 {
            th.kind = ThreadKind::Group;
        }
    }

    /// A thread's messages by place (removed ones too).
    fn in_order(&self, t: ThreadId) -> Vec<(u64, u64)> {
        let mut v: Vec<(u64, u64)> = self.messages.values().filter(|s| s.m.thread == t).map(|s| (s.m.pos, s.m.id)).collect();
        v.sort_unstable();
        v
    }

    /// Whether `before` is a place in thread `t`.
    fn check_place(&self, t: ThreadId, before: Option<u64>) -> Result<(), String> {
        match before {
            Some(id) if self.messages.get(&id).is_none_or(|s| s.m.thread != t) => Err("the message it goes before is not there".into()),
            _ => Ok(()),
        }
    }

    /// `n` places in thread `t` before message `before` (checked), and the
    /// message in front of them.
    fn places(&mut self, t: ThreadId, before: Option<u64>, n: u64) -> (Vec<u64>, Option<u64>) {
        let list = self.in_order(t);
        let Some(i) = before.and_then(|b| list.iter().position(|x| x.1 == b)) else {
            let last = list.last();
            let from = last.map_or(FIRST - GAP, |x| x.0);
            return ((1..=n).map(|k| from + k * GAP).collect(), last.map(|x| x.1));
        };
        let front = i.checked_sub(1).map(|i| list[i]);
        let next = list[i].0;
        let low = front.map_or(next.saturating_sub((n + 1) * GAP), |x| x.0);
        let step = (next - low) / (n + 1);
        if step > 0 {
            return ((1..=n).map(|k| low + k * step).collect(), front.map(|x| x.1));
        }
        // No room: the thread's places are dealt anew.
        for (k, (_, id)) in list.iter().enumerate() {
            let k = k as u64 + if k >= i { n } else { 0 };
            let seq = self.seq();
            let m = &mut self.messages.get_mut(id).expect("listed").m;
            (m.pos, m.seq) = (FIRST + k * GAP, seq);
        }
        ((0..n).map(|k| FIRST + (i as u64 + k) * GAP).collect(), front.map(|x| x.1))
    }

    /// The day a message without a date of its own is at: the sender's
    /// calendar's, else the first member's that keeps one.
    fn today(&self, t: ThreadId, from: &Ident, camp: &dyn Campaign) -> Option<String> {
        let th = self.threads.get(&t).map(|t| self.full(t, camp));
        std::iter::once(from).chain(th.iter().flat_map(|t| &t.members)).find_map(|i| match i {
            Ident::Pc(c) => camp.game_date(c),
            Ident::Npc(_) => None,
        })
    }

    /// Adds messages at one place of a thread (everything checked).
    fn add(&mut self, by: &Writer, t: ThreadId, before: Option<u64>, quiet: bool, lines: Vec<(Ident, Option<String>, Body)>, camp: &dyn Campaign) {
        let past = before.is_some();
        let quiet = quiet || past || !self.threads.get(&t).is_some_and(|t| t.shared);
        let (places, front) = self.places(t, before, lines.len() as u64);
        // In the past: as old as its neighbour, on the same day.
        let near = if past { front.or(before).and_then(|i| self.messages.get(&i)).map(|s| (s.m.at, s.m.game_date.as_deref().map(|d| split_date(d).0.to_owned()).filter(|d| !d.is_empty()))) } else { None };
        let clock = self.game_now(by.now).map(chummer_core::calendar::stamp);
        for ((from, date, body), pos) in lines.into_iter().zip(places) {
            let seq = self.seq();
            let game_date = date.or_else(|| match &near {
                Some((_, d)) => d.clone(),
                None => clock.clone().or_else(|| self.today(t, &from, camp)),
            });
            let m = Message { id: seq, seq, pos, thread: t, from, author: Some(by.peer), written_by_gm: by.gm, at: near.as_ref().map_or(by.now, |n| n.0), game_date, body };
            self.messages.insert(seq, Stored { m, fresh: Some(if quiet { 0 } else { seq }), queued: false });
        }
        while self.messages.len() > MAX_MESSAGES {
            self.messages.pop_first();
        }
    }

    /// Writes a payment in both ledgers, or in none.
    fn pay(&self, from: &Ident, to: &Ident, amount: u64, note: &str, camp: &mut dyn Campaign) -> Result<(), String> {
        let pc = |i: &Ident| match i {
            Ident::Pc(c) => Some(c.clone()),
            Ident::Npc(_) => None,
        };
        let (pf, pt) = (pc(from), pc(to));
        if let Some(c) = &pf {
            if camp.nuyen(c).unwrap_or(0.0) < amount as f64 {
                return Err("not enough nuyen".into());
            }
        }
        let reason = if note.trim().is_empty() { "Commlink transfer".to_owned() } else { format!("Commlink transfer: {}", note.trim()) };
        // All or nothing: both sides checked first; a second write that
        // still fails takes the first back.
        if pf.iter().chain(pt.iter()).any(|c| !camp.can_book(c)) {
            return Err("a ledger cannot take it now".into());
        }
        if let Some(f) = &pf {
            camp.ledger(f, false, amount, &reason)?;
        }
        if let Some(t) = &pt {
            if let Err(e) = camp.ledger(t, true, amount, &reason) {
                if let Some(f) = &pf {
                    if let Err(undo) = camp.ledger(f, true, amount, &format!("{reason} (taken back)")) {
                        tracing::error!("a transfer's expense could not be taken back: {undo}");
                    }
                }
                return Err(format!("the receiving side refused it: {e}"));
            }
        }
        Ok(())
    }

    fn apply_one(&mut self, peer: EndpointId, v: &Viewer, change: CommChange, camp: &mut dyn Campaign, now: i64) -> Result<bool, String> {
        match change {
            CommChange::Send { thread, to, from, body, before, game_date, move_money } => {
                if !v.gm && (before.is_some() || game_date.is_some()) {
                    return Err("only the GM writes into the past".into());
                }
                let from = match &from {
                    Who::Is(Ident::Pc(c)) if v.mine.contains(c) => Ident::Pc(c.clone()),
                    w if v.gm => self.resolve(w, v, camp)?,
                    _ => return Err("not your character".into()),
                };
                body.check()?;
                let date = check_date(game_date)?;
                let tid = match (thread, to) {
                    (Some(t), _) => {
                        let th = self.threads.get(&t).and_then(|t| self.view(t, v, camp)).ok_or("no such thread")?;
                        if !th.members.contains(&from) {
                            if !v.gm {
                                return Err("not in this thread".into());
                            }
                            self.join(t, &from, camp);
                        }
                        t
                    }
                    (None, Some(to)) => {
                        let to = self.resolve(&to, v, camp)?;
                        if to == from {
                            return Err("no one to send it to".into());
                        }
                        self.find_or_make(String::new(), vec![from.clone(), to], true, v, camp)
                    }
                    (None, None) => return Err("no thread".into()),
                };
                self.check_place(tid, before)?;
                if let Body::Transfer { amount, to, note } = &body {
                    let there = self.full(&self.threads[&tid], camp).members.contains(to);
                    if *to == from || !there {
                        return Err("they are not in this thread".into());
                    }
                    if !v.gm || move_money {
                        self.pay(&from, to, *amount, note, camp)?;
                    }
                }
                self.add(&Writer { peer, gm: v.gm, now }, tid, before, false, vec![(from, date, body)], camp);
                Ok(true)
            }
            CommChange::Read { thread, seq } => {
                if self.threads.get(&thread).and_then(|t| self.view(t, v, camp)).is_none() {
                    return Ok(false);
                }
                let r = self.read.entry((peer, thread)).or_insert(0);
                if seq > *r {
                    *r = seq;
                    return Ok(true);
                }
                Ok(false)
            }
            CommChange::NewThread { title, members, shared } => {
                let title = check_title(&title)?;
                let members = self.members(&members, v, camp)?;
                if members.len() < 2 {
                    return Err("a conversation needs two people".into());
                }
                if !v.gm && (!shared || !members.iter().any(|m| matches!(m, Ident::Pc(c) if v.mine.contains(c)))) {
                    return Err("your character is not in it".into());
                }
                self.find_or_make(title, members, shared, v, camp);
                Ok(true)
            }
            _ if !v.gm => Err("only the GM changes that".into()),
            CommChange::SendMany { thread, before, lines } => {
                if !self.threads.contains_key(&thread) {
                    return Err("no such thread".into());
                }
                if lines.is_empty() || lines.len() > MAX_PASTED {
                    return Err("nothing to put in, or too much at once".into());
                }
                self.check_place(thread, before)?;
                let mut out = Vec::with_capacity(lines.len());
                for l in lines {
                    l.body.check()?;
                    let from = self.resolve(&l.from, v, camp)?;
                    self.join(thread, &from, camp);
                    out.push((from, check_date(l.game_date)?, l.body));
                }
                self.add(&Writer { peer, gm: true, now }, thread, before, true, out, camp);
                Ok(true)
            }
            CommChange::EditMessage { id, change } => {
                let old = self.messages.get(&id).filter(|s| s.m.body != Body::Removed).ok_or("the message is gone")?.m.clone();
                let mut m = old.clone();
                match change {
                    MessageChange::Body(b) => {
                        b.check()?;
                        m.body = b;
                    }
                    MessageChange::From(w) => {
                        m.from = self.resolve(&w, v, camp)?;
                        self.join(m.thread, &m.from, camp);
                    }
                    MessageChange::Date(d) => m.game_date = check_date(d)?,
                    MessageChange::Before(b) => {
                        if b == Some(id) {
                            return Ok(false);
                        }
                        self.check_place(m.thread, b)?;
                        m.pos = self.places(m.thread, b, 1).0[0];
                    }
                }
                if m == old {
                    return Ok(false);
                }
                m.written_by_gm = true;
                m.seq = self.seq();
                self.messages.get_mut(&id).expect("there").m = m;
                Ok(true)
            }
            CommChange::MoveMessages { moves } => {
                if moves.is_empty() || moves.len() > MAX_PASTED {
                    return Err("nothing to move, or too much at once".into());
                }
                let there = |id: &u64| self.messages.get(id).filter(|s| s.m.body != Body::Removed).map(|s| s.m.thread);
                let t = there(&moves[0].id).ok_or("a message is gone")?;
                let mut dates = Vec::with_capacity(moves.len());
                for x in &moves {
                    if there(&x.id) != Some(t) {
                        return Err("a message is gone, or of another conversation".into());
                    }
                    if let Place::Before(b) = x.place {
                        self.check_place(t, Some(b))?;
                    }
                    dates.push(check_date(x.game_date.clone())?);
                }
                let mut any = false;
                for (x, date) in moves.into_iter().zip(dates) {
                    let pos = match x.place {
                        Place::Same => None,
                        Place::Before(b) if b == x.id => None,
                        Place::Before(b) => Some(self.places(t, Some(b), 1).0[0]),
                        Place::End => Some(self.places(t, None, 1).0[0]),
                    };
                    let old = &self.messages[&x.id].m;
                    let (pos, at) = (pos.unwrap_or(old.pos), x.at.map_or(old.at, |a| a.clamp(0, now)));
                    if (pos, at, &date) == (old.pos, old.at, &old.game_date) {
                        continue;
                    }
                    let seq = self.seq();
                    let m = &mut self.messages.get_mut(&x.id).expect("there").m;
                    (m.pos, m.at, m.game_date, m.written_by_gm, m.seq) = (pos, at, date, true, seq);
                    any = true;
                }
                Ok(any)
            }
            CommChange::Clock(c) => self.change_clock(c, now),
            CommChange::RemoveMessage { id } => {
                if self.messages.get(&id).is_none_or(|s| s.m.body == Body::Removed) {
                    return Ok(false);
                }
                let seq = self.seq();
                let s = self.messages.get_mut(&id).expect("there");
                (s.m.body, s.m.seq, s.m.game_date, s.fresh) = (Body::Removed, seq, None, Some(0));
                Ok(true)
            }
            CommChange::EditThread { id, change } => {
                let kind = self.threads.get(&id).ok_or("no such thread")?.kind;
                match change {
                    ThreadChange::Title(t) => {
                        let t = check_title(&t)?;
                        self.threads.get_mut(&id).expect("there").title = t;
                    }
                    ThreadChange::Members(list) => {
                        let mut list = self.members(&list, v, camp)?;
                        if kind == ThreadKind::Party {
                            let pcs = camp.pcs();
                            list.retain(|i| !matches!(i, Ident::Pc(c) if pcs.contains(c)));
                        } else if list.len() < 2 {
                            return Err("a conversation needs two people".into());
                        }
                        let th = self.threads.get_mut(&id).expect("there");
                        if kind == ThreadKind::Direct && (list.len() != 2 || !th.members.iter().all(|m| list.contains(m))) {
                            th.kind = ThreadKind::Group;
                        }
                        th.members = list;
                    }
                    ThreadChange::Shared { on, notify } => {
                        self.threads.get_mut(&id).expect("there").shared = on;
                        if on {
                            let id = self.merge_into_shared(id);
                            if notify {
                                self.renew_last(id, camp);
                            }
                        }
                    }
                }
                Ok(true)
            }
            CommChange::RemoveThread { id } => {
                if id == PARTY {
                    return Err("the party's conversation stays".into());
                }
                if self.threads.remove(&id).is_none() {
                    return Ok(false);
                }
                self.messages.retain(|_, s| s.m.thread != id);
                self.read.retain(|(_, t), _| *t != id);
                Ok(true)
            }
            CommChange::EditPerson { id, change } => {
                match (id, change) {
                    (Ident::Npc(n), PersonChange::Name(name)) => {
                        let name = name.trim().to_owned();
                        if name.is_empty() || name.len() > MAX_NAME {
                            return Err("a person needs a name".into());
                        }
                        if self.npcs.values().any(|x| x.id != n && x.name.to_lowercase() == name.to_lowercase()) {
                            return Err(format!("there is a {name} already"));
                        }
                        self.npcs.get_mut(&n).ok_or("nobody of that name")?.name = name;
                    }
                    (Ident::Pc(_), PersonChange::Name(_)) => return Err("a character's name is on their sheet".into()),
                    (_, PersonChange::Portrait(Some(p))) if !p.id.is_valid() => return Err("not a picture of the campaign".into()),
                    (Ident::Npc(n), PersonChange::Portrait(p)) => self.npcs.get_mut(&n).ok_or("nobody of that name")?.portrait = p,
                    (Ident::Pc(_), PersonChange::Portrait(_)) => return Err("a character's picture is the Matrix icon on their sheet".into()),
                }
                Ok(true)
            }
        }
    }

    /// The thread of `members`: the Direct one there is, or a new one.
    fn find_or_make(&mut self, title: String, members: Vec<Ident>, shared: bool, v: &Viewer, camp: &dyn Campaign) -> ThreadId {
        let pair: Option<[Ident; 2]> = if title.is_empty() { members.clone().try_into().ok() } else { None };
        if let Some(t) = pair.as_ref().and_then(|p| self.direct(p, v, camp)) {
            return t;
        }
        let id = self.new_id();
        let kind = if pair.is_some() { ThreadKind::Direct } else { ThreadKind::Group };
        self.threads.insert(id, Thread { id, kind, title, members, shared });
        id
    }

    /// A Direct thread just shared whose two people talk already (a player
    /// began while it was prepared): one thread, the prepared part first.
    /// Returns where its messages are.
    fn merge_into_shared(&mut self, id: ThreadId) -> ThreadId {
        let Some(t) = self.threads.get(&id).filter(|t| t.kind == ThreadKind::Direct).cloned() else { return id };
        let Some(other) = self.threads.values().find(|o| o.id != id && o.shared && o.kind == ThreadKind::Direct && t.members.iter().all(|m| o.members.contains(m))).map(|o| o.id) else { return id };
        let order: Vec<u64> = self.in_order(id).into_iter().chain(self.in_order(other)).map(|x| x.1).collect();
        for (k, mid) in order.into_iter().enumerate() {
            let seq = self.seq();
            let m = &mut self.messages.get_mut(&mid).expect("listed").m;
            (m.thread, m.pos, m.seq) = (other, FIRST + k as u64 * GAP, seq);
        }
        self.threads.remove(&id);
        self.read.retain(|(_, t), _| *t != id);
        other
    }

    /// The newest message of a thread counts as new again (not one of the
    /// players', when there is another).
    fn renew_last(&mut self, t: ThreadId, camp: &dyn Campaign) {
        let pcs = camp.pcs();
        let list: Vec<u64> = self.in_order(t).into_iter().rev().map(|x| x.1).filter(|i| self.messages[i].m.body != Body::Removed).collect();
        let others = list.iter().find(|i| !matches!(&self.messages[i].m.from, Ident::Pc(c) if pcs.contains(c)));
        if let Some(id) = others.or(list.first()).copied() {
            let seq = self.seq();
            let s = self.messages.get_mut(&id).expect("listed");
            (s.m.seq, s.fresh) = (seq, Some(seq));
        }
    }

    /// Forget what `peer` was sent (it joined again: it gets it all).
    pub fn forget(&mut self, peer: &EndpointId) {
        self.sent.remove(peer);
    }

    /// Everyone `v` knows: the party, and whoever is in a thread they see
    /// (the GM: everyone).
    fn people(&self, v: &Viewer, camp: &dyn Campaign) -> Vec<Person> {
        let mut ids: BTreeSet<Ident> = camp.pcs().into_iter().map(Ident::Pc).collect();
        if v.gm {
            ids.extend(camp.characters().into_iter().map(Ident::Pc));
            ids.extend(self.npcs.keys().map(|n| Ident::Npc(*n)));
        } else {
            let mut seen: BTreeSet<ThreadId> = BTreeSet::new();
            for t in self.threads.values().filter_map(|t| self.view(t, v, camp)) {
                seen.insert(t.id);
                ids.extend(t.members);
            }
            // (Those who left are still named on what they wrote.)
            for m in self.messages().filter(|m| seen.contains(&m.thread) && m.body != Body::Removed) {
                ids.insert(m.from.clone());
                if let Body::Transfer { to, .. } = &m.body {
                    ids.insert(to.clone());
                }
            }
        }
        ids.into_iter()
            .filter_map(|id| {
                let (name, portrait) = match &id {
                    Ident::Pc(c) => (camp.name(c), camp.icon(c).unwrap_or_else(|| self.portraits.get(c).cloned())),
                    Ident::Npc(n) => self.npcs.get(n).map(|n| (n.name.clone(), n.portrait.clone()))?,
                };
                Some(Person { id, name, portrait })
            })
            .collect()
    }

    /// What `peer` (seen as `v`) was not sent yet; marks it sent.
    pub fn outgoing(&mut self, peer: EndpointId, v: &Viewer, camp: &dyn Campaign) -> CommReply {
        let whole = !self.sent.contains_key(&peer);
        let mut sent = self.sent.remove(&peer).unwrap_or_default();
        let mut out = CommReply { whole, at_seq: self.next_seq, ..Default::default() };
        let visible: BTreeMap<ThreadId, Thread> = self.threads.values().filter_map(|t| self.view(t, v, camp)).map(|t| (t.id, t)).collect();
        out.gone = sent.threads.keys().filter(|t| !visible.contains_key(t)).copied().collect();
        for t in &out.gone {
            sent.threads.remove(t);
            sent.cursor.remove(t);
            sent.unread.remove(t);
        }
        for (id, t) in &visible {
            if sent.threads.get(id) != Some(t) {
                out.threads.push(t.clone());
                sent.threads.insert(*id, t.clone());
            }
        }
        let mut unread: BTreeMap<ThreadId, u32> = visible.keys().map(|t| (*t, 0)).collect();
        let cursor = sent.cursor.clone();
        for s in self.messages.values().filter(|s| visible.contains_key(&s.m.thread)) {
            let m = &s.m;
            let from = cursor.get(&m.thread).copied();
            if m.seq > from.unwrap_or(0) && (from.is_some() || m.body != Body::Removed) {
                let mut m = m.clone();
                if !v.gm {
                    (m.author, m.written_by_gm) = (None, false);
                }
                out.messages.push(m);
            }
            let c = sent.cursor.entry(m.thread).or_insert(0);
            *c = (*c).max(m.seq);
            // Theirs is not news to them; nor is a GM's to the GM.
            let own = m.author == Some(peer) || if v.gm { m.written_by_gm } else { matches!(&m.from, Ident::Pc(c) if v.mine.contains(c)) };
            if !own && s.fresh.unwrap_or(0) > self.read.get(&(peer, m.thread)).copied().unwrap_or(0) {
                *unread.entry(m.thread).or_insert(0) += 1;
            }
        }
        for (t, n) in unread {
            if sent.unread.get(&t).copied().unwrap_or(0) != n {
                out.unread.push((t, n));
                sent.unread.insert(t, n);
            }
        }
        let people = self.people(v, camp);
        if sent.people != people {
            out.people = people.clone();
            sent.people = people;
        }
        if whole || sent.clock != self.clock {
            let now = chummer_core::campaign::now_ms();
            out.clock = Some(self.clock.map(|c| Clock { at: c.at(now), running: c.running, flows: c.since.is_some() }));
            sent.clock = self.clock;
        }
        self.sent.insert(peer, sent);
        out
    }

    /// Whether `v` may fetch `blob`: in a message of a thread they see, or
    /// the portrait of someone they know.
    pub fn may_fetch(&self, v: &Viewer, blob: &BlobId, camp: &dyn Campaign) -> bool {
        self.messages().filter(|m| m.body.blob() == Some(blob)).any(|m| self.threads.get(&m.thread).and_then(|t| self.view(t, v, camp)).is_some()) || self.people(v, camp).iter().any(|p| p.portrait.as_ref().is_some_and(|p| p.id == *blob))
    }
}

fn check_title(t: &str) -> Result<String, String> {
    let t = t.trim();
    if t.len() > MAX_NAME {
        return Err("the name is too long".into());
    }
    Ok(t.to_owned())
}

fn check_date(d: Option<String>) -> Result<Option<String>, String> {
    let d = d.map(|d| d.trim().to_owned()).filter(|d| !d.is_empty());
    if d.as_ref().is_some_and(|d| d.len() > MAX_NAME) {
        return Err("the date is too long".into());
    }
    Ok(d)
}

/// An app's copy of its commlink view, with its own messages shown at
/// once (marked as sending) until the server answers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommCopies {
    pub threads: BTreeMap<ThreadId, Thread>,
    /// By message id.
    pub messages: BTreeMap<u64, Message>,
    #[serde(default)]
    pub people: BTreeMap<Ident, Person>,
    /// As the server counts them ([`CommCopies::unread`]).
    #[serde(default)]
    unread: BTreeMap<ThreadId, u32>,
    /// Ops not answered yet, oldest first. (Under this name since protocol
    /// 18; those of delta.11 are in `older`.)
    #[serde(default)]
    outbox: Vec<CommOp>,
    #[serde(default, rename = "pending", skip_serializing)]
    older: Vec<OldOp>,
    next_op: u64,
    #[serde(default)]
    clock: Option<Clock>,
    /// When the clock came (real ms; it stands still in a kept copy).
    #[serde(skip)]
    clock_got: Option<i64>,
    /// Counts changes to what is shown.
    rev: u64,
}

/// An op delta.11's app had not sent when it was updated.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct OldOp {
    op: u64,
    change: OldChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[allow(dead_code)] // read, and dropped but for the messages
enum OldChange {
    Send { thread: Option<ThreadId>, to: Option<Ident>, from: Ident, body: Body },
    NewGroup { title: String, members: Vec<Ident> },
    Read { thread: ThreadId, seq: u64 },
    Npc { name: String },
    SetNetwork { character: CharacterId, state: Option<OldNetwork> },
    SetSwitch { character: CharacterId, on: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
enum OldNetwork {
    Online,
    OutOfNetwork,
    Jammed,
}

impl CommCopies {
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// After loading: what delta.11's app had not sent goes as it would now.
    pub fn upgrade(&mut self) {
        for o in std::mem::take(&mut self.older) {
            let change = match o.change {
                OldChange::Send { thread, to, from, body } => CommChange::Send { thread, to: to.map(Who::Is), from: Who::Is(from), body, before: None, game_date: None, move_money: false },
                OldChange::NewGroup { title, members } => CommChange::NewThread { title, members: members.into_iter().map(Who::Is).collect(), shared: true },
                _ => continue,
            };
            self.outbox.push(CommOp { op: o.op, change });
        }
    }

    /// Ops to send (all not answered: a resent one is taken once).
    pub fn outbox(&self) -> &[CommOp] {
        &self.outbox
    }

    /// Queue `change` for the server.
    pub fn queue(&mut self, change: CommChange) -> u64 {
        if self.next_op == 0 {
            self.next_op = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(1) as u64) << 8;
        }
        self.next_op += 1;
        self.outbox.push(CommOp { op: self.next_op, change });
        self.rev += 1;
        self.next_op
    }

    /// The server's answer or push. Returns the refusals (to say).
    pub fn take(&mut self, r: &CommReply) -> Vec<String> {
        if r.whole {
            // (A push made after this one may have come before it.)
            self.messages.retain(|_, m| m.seq >= r.at_seq);
            let kept: BTreeSet<ThreadId> = self.messages.values().map(|m| m.thread).collect();
            self.threads.retain(|t, _| kept.contains(t));
            self.unread.retain(|t, _| kept.contains(t));
            self.people.clear();
        }
        for t in &r.gone {
            self.threads.remove(t);
            self.unread.remove(t);
            self.messages.retain(|_, m| m.thread != *t);
        }
        for t in &r.threads {
            self.threads.insert(t.id, t.clone());
        }
        for m in &r.messages {
            if self.messages.get(&m.id).is_none_or(|old| old.seq <= m.seq) {
                if m.body == Body::Removed {
                    self.messages.remove(&m.id);
                } else {
                    self.messages.insert(m.id, m.clone());
                }
            }
        }
        if !r.people.is_empty() {
            self.people = r.people.iter().map(|p| (p.id.clone(), p.clone())).collect();
        }
        if let Some(c) = r.clock {
            self.clock = c;
            self.clock_got = Some(chummer_core::campaign::now_ms());
        }
        self.unread.extend(r.unread.iter().copied());
        let answered: HashSet<u64> = r.acked.iter().copied().chain(r.refused.iter().map(|x| x.0)).collect();
        self.outbox.retain(|p| !answered.contains(&p.op));
        self.rev += 1;
        r.refused.iter().map(|x| x.1.clone()).collect()
    }

    /// A thread's messages in their places.
    pub fn thread_messages(&self, t: ThreadId) -> Vec<&Message> {
        let mut v: Vec<&Message> = self.messages.values().filter(|m| m.thread == t).collect();
        v.sort_by_key(|m| (m.pos, m.id));
        v
    }

    pub fn clock(&self) -> Option<Clock> {
        self.clock
    }

    /// The in-game now (seconds since 1970 on its calendar), when the
    /// campaign has a clock.
    pub fn game_now(&self) -> Option<i64> {
        let ran = |got: i64| (chummer_core::campaign::now_ms() - got).max(0) / 1000;
        self.clock.map(|c| c.at + self.clock_got.filter(|_| c.flows).map_or(0, ran))
    }

    /// Unread messages of a thread (none while a read mark is on its way).
    pub fn unread(&self, t: ThreadId) -> u32 {
        if self.outbox.iter().any(|o| matches!(o.change, CommChange::Read { thread, .. } if thread == t)) {
            return 0;
        }
        self.unread.get(&t).copied().unwrap_or(0)
    }

    /// Marks thread `t` read, if there is anything unread in it.
    pub fn read(&mut self, t: ThreadId) {
        if self.unread(t) > 0 {
            let seq = self.messages.values().filter(|m| m.thread == t).map(|m| m.seq).max().unwrap_or(0);
            self.queue(CommChange::Read { thread: t, seq });
        }
    }

    /// Someone's name.
    pub fn name(&self, i: &Ident) -> String {
        self.people.get(i).map_or_else(|| "?".to_owned(), |p| p.name.clone())
    }
}
