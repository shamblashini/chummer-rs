//! Commlinks: in-world messages between the characters (and the NPCs the
//! GM plays), kept by the campaign's server (`commlink.json` in its
//! folder, so a campaign moved or backed up keeps them).
//!
//! - **Identities:** a player's character ([`Ident::Pc`]), or an NPC the GM
//!   made ([`Ident::Npc`]; a contact's name finds or makes one, shared
//!   by name across the players).
//! - **Threads:** one automatic Party thread (every player character),
//!   Direct threads between two identities, and named Groups (the GM's,
//!   with characters and NPCs; a player's, among the party's characters).
//! - **Who reads what:** the GM reads every thread (the players are told
//!   so); a player the threads one of their characters is in. Each device
//!   is sent its own view, as the notes vault does.
//! - **Signal:** a character's commlink (the active one, else the first)
//!   with its matrix condition track full, switched off here, or none,
//!   has no signal; the GM's network state per character (online, out of
//!   network, jammed) wins. A message sent without signal is held and
//!   goes once the signal is back ("queued"); one to a character without
//!   signal reaches them once theirs is back.
//! - **Wallet:** a transfer is a message: the server writes it in the
//!   characters' ledgers (an expense and a gain, through Commands) before
//!   it is sent, or refuses it (funds short, no signal).
//! - **Photos and files** are blobs in the campaign's media store; a
//!   member may fetch one only from a message they see.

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
const SEEN_OPS: usize = 4096;

pub type ThreadId = u64;

/// An NPC the GM plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NpcId(pub u64);

/// Who writes and receives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Ident {
    Pc(CharacterId),
    Npc(NpcId),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Npc {
    pub id: NpcId,
    pub name: String,
    #[serde(default)]
    pub portrait: Option<BlobId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThreadKind {
    /// Every player character.
    Party,
    /// Two identities.
    Direct,
    /// Named, chosen members.
    Group,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub kind: ThreadKind,
    pub title: String,
    /// The members (the Party's: every player character, as sent).
    pub members: Vec<Ident>,
}

/// What a message holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Body {
    Text(String),
    Photo { picture: BlobRef, caption: String },
    File { blob: BlobId, name: String, size: u64 },
    /// Nuyen sent: written in the ledgers before it goes.
    Transfer { amount: u64, to: Ident, note: String },
}

impl Body {
    fn blob(&self) -> Option<&BlobId> {
        match self {
            Body::Photo { picture, .. } => Some(&picture.id),
            Body::File { blob, .. } => Some(blob),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// Its own id (stays when a held message goes).
    pub id: u64,
    /// The campaign's order (a held message gets a new one when it goes).
    pub seq: u64,
    pub thread: ThreadId,
    pub from: Ident,
    /// The device that wrote it.
    pub author: EndpointId,
    /// Unix milliseconds (the server's clock).
    pub at: i64,
    /// The in-game date, when the sender keeps a calendar.
    #[serde(default)]
    pub game_date: Option<String>,
    pub body: Body,
    /// Sent without signal: held until the sender's signal is back.
    #[serde(default)]
    pub queued: bool,
}

/// The GM's network state for a character (none: as their commlink says).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Network {
    Online,
    OutOfNetwork,
    Jammed,
}

/// A character's device as the apps show it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Device {
    pub signal: bool,
    /// Why not, when not ("bricked", "switched off", "jammed"...).
    pub why: String,
    /// The commlink's name (its skin).
    pub name: String,
    pub rating: i32,
    /// Switched off on the device (its Wireless switch).
    pub off: bool,
    /// The GM's state, when set.
    pub network: Option<Network>,
}

/// A change a member sends; `op` is unique per device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommOp {
    pub op: u64,
    pub change: CommChange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommChange {
    /// A message from `from` in `thread`, or (none) to `to`: their Direct
    /// thread (made on first use).
    Send { thread: Option<ThreadId>, to: Option<Ident>, from: Ident, body: Body },
    /// A named group (the GM's: characters and NPCs; a player's: the
    /// party's characters, one of theirs among them).
    NewGroup { title: String, members: Vec<Ident> },
    /// Read up to `seq` in `thread` (this device).
    Read { thread: ThreadId, seq: u64 },
    /// The NPC named so (a contact): found, or made.
    Npc { name: String },
    /// The GM's network state for a character (`None`: as the device says).
    SetNetwork { character: CharacterId, state: Option<Network> },
    /// A character's device switched on or off (its owner, or the GM).
    SetSwitch { character: CharacterId, on: bool },
}

/// The server's answer, or a push: this device's view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommReply {
    pub threads: Vec<Thread>,
    pub messages: Vec<Message>,
    pub npcs: Vec<Npc>,
    /// Where this device has read to, per thread.
    pub read: Vec<(ThreadId, u64)>,
    pub devices: Vec<(CharacterId, Device)>,
    /// The player characters' names (when they changed).
    #[serde(default)]
    pub names: Vec<(CharacterId, String)>,
    pub acked: Vec<u64>,
    pub refused: Vec<(u64, String)>,
}

impl CommReply {
    pub fn is_empty(&self) -> bool {
        self.threads.is_empty() && self.messages.is_empty() && self.npcs.is_empty() && self.read.is_empty() && self.devices.is_empty() && self.names.is_empty() && self.acked.is_empty() && self.refused.is_empty()
    }
}

/// Who asks, as the server knows them.
#[derive(Debug, Clone, Default)]
pub struct Viewer {
    pub gm: bool,
    /// Their characters.
    pub mine: BTreeSet<CharacterId>,
}

/// What the store needs of the campaign: its player characters, their
/// devices, and the ledgers.
pub trait Campaign {
    /// The player characters (the Party).
    fn pcs(&self) -> Vec<CharacterId>;
    /// Whether the campaign has character `c` (a player's, or one the GM
    /// holds: a message may go to it; the GM's devices read it).
    fn has_character(&self, c: &CharacterId) -> bool;
    /// A character's device as its sheet says (signal from it alone).
    fn device(&self, c: &CharacterId) -> Device;
    /// A character's nuyen.
    fn nuyen(&self, c: &CharacterId) -> Option<f64>;
    /// A player character's name.
    fn name(&self, c: &CharacterId) -> String;
    /// Writes one side of a transfer in a character's ledger: `gain`
    /// (received, or an expense taken back) or an expense.
    fn ledger(&mut self, c: &CharacterId, gain: bool, amount: u64, reason: &str) -> Result<(), String>;
    /// Whether a character's ledger takes an entry now (its sheet is
    /// here, not refusing changes).
    fn can_book(&self, c: &CharacterId) -> bool;
    /// The in-game date a character's calendar is at, when it has one.
    fn game_date(&self, c: &CharacterId) -> Option<String>;
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    threads: Vec<Thread>,
    npcs: Vec<Npc>,
    messages: Vec<Message>,
    next_seq: u64,
    next_id: u64,
    network: Vec<(CharacterId, Network)>,
    off: Vec<CharacterId>,
    read: Vec<(EndpointId, ThreadId, u64)>,
}

/// A campaign's commlinks on the server.
#[derive(Debug)]
pub struct CommStore {
    path: PathBuf,
    threads: BTreeMap<ThreadId, Thread>,
    npcs: BTreeMap<NpcId, Npc>,
    messages: VecDeque<Message>,
    next_seq: u64,
    next_id: u64,
    network: BTreeMap<CharacterId, Network>,
    off: BTreeSet<CharacterId>,
    read: BTreeMap<(EndpointId, ThreadId), u64>,
    /// Per device: what it was sent (threads, NPCs, devices, read marks)
    /// and, per thread, the last message seq it was sent.
    sent_threads: BTreeMap<(EndpointId, ThreadId), Thread>,
    sent_npcs: BTreeMap<EndpointId, usize>,
    sent_names: BTreeMap<EndpointId, Vec<(CharacterId, String)>>,
    sent_devices: BTreeMap<(EndpointId, CharacterId), Device>,
    sent_read: BTreeMap<(EndpointId, ThreadId), u64>,
    cursor: BTreeMap<(EndpointId, ThreadId), u64>,
    /// Held messages their author's device was sent (once).
    sent_held: BTreeSet<(EndpointId, u64)>,
    seen: VecDeque<(EndpointId, u64)>,
    seen_set: HashSet<(EndpointId, u64)>,
}

/// The Party thread's id.
pub const PARTY: ThreadId = 1;

impl CommStore {
    /// The store saved at `path` (none, or unreadable and said: empty).
    pub fn open(path: &Path) -> CommStore {
        let saved: Saved = match std::fs::read(path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::warn!("{}: {e}", path.display());
                Saved::default()
            }),
            Err(_) => Saved::default(),
        };
        let mut threads: BTreeMap<ThreadId, Thread> = saved.threads.into_iter().map(|t| (t.id, t)).collect();
        threads.entry(PARTY).or_insert_with(|| Thread { id: PARTY, kind: ThreadKind::Party, title: "Party".into(), members: Vec::new() });
        CommStore {
            path: path.to_owned(),
            threads,
            npcs: saved.npcs.into_iter().map(|n| (n.id, n)).collect(),
            messages: saved.messages.into(),
            next_seq: saved.next_seq.max(1),
            next_id: saved.next_id.max(PARTY + 1),
            network: saved.network.into_iter().collect(),
            off: saved.off.into_iter().collect(),
            read: saved.read.into_iter().map(|(p, t, s)| ((p, t), s)).collect(),
            sent_threads: BTreeMap::new(),
            sent_npcs: BTreeMap::new(),
            sent_names: BTreeMap::new(),
            sent_devices: BTreeMap::new(),
            sent_read: BTreeMap::new(),
            cursor: BTreeMap::new(),
            sent_held: BTreeSet::new(),
            seen: VecDeque::new(),
            seen_set: HashSet::new(),
        }
    }

    fn save(&self) {
        let s = Saved {
            threads: self.threads.values().cloned().collect(),
            npcs: self.npcs.values().cloned().collect(),
            messages: self.messages.iter().cloned().collect(),
            next_seq: self.next_seq,
            next_id: self.next_id,
            network: self.network.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            off: self.off.iter().cloned().collect(),
            read: self.read.iter().map(|((p, t), s)| (*p, *t, *s)).collect(),
        };
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = crate::persist::write_atomic(&self.path, &serde_json::to_vec(&s).expect("commlinks serialise")) {
            tracing::warn!("could not save the commlinks: {e}");
        }
    }

    pub fn messages(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter()
    }

    pub fn threads(&self) -> impl Iterator<Item = &Thread> {
        self.threads.values()
    }

    /// A character's device: its sheet's, switched here, the GM's state.
    pub fn device(&self, c: &CharacterId, camp: &dyn Campaign) -> Device {
        let mut d = camp.device(c);
        d.off = self.off.contains(c);
        d.network = self.network.get(c).copied();
        match d.network {
            Some(Network::Online) => {
                d.signal = true;
                d.why.clear();
            }
            Some(Network::OutOfNetwork) => {
                d.signal = false;
                d.why = "out of network".into();
            }
            Some(Network::Jammed) => {
                d.signal = false;
                d.why = "jammed".into();
            }
            None if d.off => {
                d.signal = false;
                d.why = "switched off".into();
            }
            None => {}
        }
        d
    }

    fn signal(&self, i: &Ident, camp: &dyn Campaign) -> bool {
        match i {
            Ident::Pc(c) => self.device(c, camp).signal,
            // The GM's NPCs are always reachable.
            Ident::Npc(_) => true,
        }
    }

    /// A thread as `v` sees it (the Party's members filled in), if they do.
    fn view(&self, t: &Thread, v: &Viewer, camp: &dyn Campaign) -> Option<Thread> {
        let mut t = t.clone();
        if t.kind == ThreadKind::Party {
            t.members = camp.pcs().into_iter().map(Ident::Pc).collect();
        }
        (v.gm || t.members.iter().any(|m| matches!(m, Ident::Pc(c) if v.mine.contains(c)))).then_some(t)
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
            match self.apply_one(peer, v, op.change, camp, now) {
                Ok(c) => {
                    reply.acked.push(op.op);
                    changed |= c;
                }
                Err(e) => reply.refused.push((op.op, e)),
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

    fn ident_name(&self, i: &Ident, camp: &dyn Campaign) -> String {
        match i {
            Ident::Pc(c) => camp.name(c),
            Ident::Npc(n) => self.npcs.get(n).map_or_else(String::new, |n| n.name.clone()),
        }
    }

    fn may_speak_as(&self, v: &Viewer, from: &Ident) -> bool {
        match from {
            Ident::Pc(c) => !v.gm && v.mine.contains(c),
            Ident::Npc(n) => v.gm && self.npcs.contains_key(n),
        }
    }

    fn known(&self, i: &Ident, camp: &dyn Campaign) -> bool {
        match i {
            Ident::Pc(c) => camp.has_character(c),
            Ident::Npc(n) => self.npcs.contains_key(n),
        }
    }

    fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn apply_one(&mut self, peer: EndpointId, v: &Viewer, change: CommChange, camp: &mut dyn Campaign, now: i64) -> Result<bool, String> {
        match change {
            CommChange::Send { thread, to, from, body } => {
                if !self.may_speak_as(v, &from) {
                    return Err(if v.gm { "the GM writes as an NPC".into() } else { "not your character".into() });
                }
                if let Body::Text(t) = &body {
                    if t.trim().is_empty() || t.len() > MAX_TEXT {
                        return Err("the message is empty or too long".into());
                    }
                }
                let tid = match (thread, to) {
                    (Some(t), _) => {
                        let th = self.threads.get(&t).ok_or("no such thread")?;
                        let th = self.view(th, &Viewer { gm: true, mine: BTreeSet::new() }, camp).expect("the GM sees it");
                        if !th.members.contains(&from) {
                            return Err("not in this thread".into());
                        }
                        t
                    }
                    (None, Some(to)) => {
                        if to == from || !self.known(&to, camp) {
                            return Err("no one to send it to".into());
                        }
                        let pair = [from.clone(), to.clone()];
                        match self.threads.values().find(|t| t.kind == ThreadKind::Direct && t.members.len() == 2 && pair.iter().all(|p| t.members.contains(p))) {
                            Some(t) => t.id,
                            None => {
                                let id = self.new_id();
                                self.threads.insert(id, Thread { id, kind: ThreadKind::Direct, title: String::new(), members: pair.to_vec() });
                                id
                            }
                        }
                    }
                    (None, None) => return Err("no thread".into()),
                };
                let sender_signal = self.signal(&from, camp);
                // The in-game date: the sending character's calendar's (an
                // NPC's: none).
                let game_date = match &from {
                    Ident::Pc(c) => camp.game_date(c),
                    Ident::Npc(_) => None,
                };
                if let Body::Transfer { amount, to, note } = &body {
                    if !sender_signal {
                        return Err("no signal: nothing can be sent".into());
                    }
                    if !self.signal(to, camp) {
                        return Err(format!("{} has no signal now", self.ident_name(to, camp)));
                    }
                    if *amount == 0 || !self.known(to, camp) || *to == from {
                        return Err("no one to pay, or nothing".into());
                    }
                    let th = self.view(&self.threads[&tid], &Viewer { gm: true, mine: BTreeSet::new() }, camp).expect("the GM sees it");
                    if !th.members.contains(to) {
                        return Err("they are not in this thread".into());
                    }
                    if let Ident::Pc(c) = &from {
                        if camp.nuyen(c).unwrap_or(0.0) < *amount as f64 {
                            return Err("not enough nuyen".into());
                        }
                    }
                    let pc = |i: &Ident| match i {
                        Ident::Pc(c) => Some(c.clone()),
                        Ident::Npc(_) => None,
                    };
                let reason = if note.trim().is_empty() { "Commlink transfer".to_owned() } else { format!("Commlink transfer: {}", note.trim()) };
                    // All or nothing: both sides checked first; a second
                    // write that still fails takes the first back.
                    let (pf, pt) = (pc(&from), pc(to));
                    if pf.iter().chain(pt.iter()).any(|c| !camp.can_book(c)) {
                        return Err("a ledger cannot take it now".into());
                    }
                    if let Some(f) = &pf {
                        camp.ledger(f, false, *amount, &reason)?;
                    }
                    if let Some(t) = &pt {
                        if let Err(e) = camp.ledger(t, true, *amount, &reason) {
                            if let Some(f) = &pf {
                                if let Err(undo) = camp.ledger(f, true, *amount, &format!("{reason} (taken back)")) {
                                    tracing::error!("a transfer's expense could not be taken back: {undo}");
                                }
                            }
                            return Err(format!("the receiving side refused it: {e}"));
                        }
                    }
                }
                if let Some(b) = body.blob() {
                    if !b.is_valid() {
                        return Err("not a picture or file of the campaign".into());
                    }
                }
                let seq = self.next_seq;
                self.next_seq += 1;
                self.messages.push_back(Message { id: seq, seq, thread: tid, from, author: peer, at: now, game_date, body, queued: !sender_signal });
                while self.messages.len() > MAX_MESSAGES {
                    self.messages.pop_front();
                }
                Ok(true)
            }
            CommChange::NewGroup { title, members } => {
                let title = title.trim().to_owned();
                if title.is_empty() || members.len() < 2 || !members.iter().all(|m| self.known(m, camp)) {
                    return Err("a group needs a name and members".into());
                }
                if !v.gm && !(members.iter().all(|m| matches!(m, Ident::Pc(_))) && members.iter().any(|m| matches!(m, Ident::Pc(c) if v.mine.contains(c)))) {
                    return Err("a player's group is among the party's characters, one of theirs too".into());
                }
                let id = self.new_id();
                let mut m = members;
                m.sort();
                m.dedup();
                self.threads.insert(id, Thread { id, kind: ThreadKind::Group, title, members: m });
                Ok(true)
            }
            CommChange::Read { thread, seq } => {
                let r = self.read.entry((peer, thread)).or_insert(0);
                if seq > *r {
                    *r = seq;
                    return Ok(true);
                }
                Ok(false)
            }
            CommChange::Npc { name } => {
                let name = name.trim().to_owned();
                if name.is_empty() || name.len() > 200 {
                    return Err("an NPC needs a name".into());
                }
                if self.npcs.values().any(|n| n.name.eq_ignore_ascii_case(&name)) {
                    return Ok(false);
                }
                let id = NpcId(self.new_id());
                self.npcs.insert(id, Npc { id, name, portrait: None });
                Ok(true)
            }
            CommChange::SetNetwork { character, state } => {
                if !v.gm {
                    return Err("only the GM sets the network".into());
                }
                match state {
                    Some(s) => self.network.insert(character, s),
                    None => self.network.remove(&character),
                };
                self.release(camp, now);
                Ok(true)
            }
            CommChange::SetSwitch { character, on } => {
                if !v.gm && !v.mine.contains(&character) {
                    return Err("not your character".into());
                }
                if on {
                    self.off.remove(&character);
                } else {
                    self.off.insert(character);
                }
                self.release(camp, now);
                Ok(true)
            }
        }
    }

    /// Held messages whose sender has signal again go now (a new seq: they
    /// come after what the others were sent). Returns whether any went.
    pub fn release(&mut self, camp: &dyn Campaign, now: i64) -> bool {
        let ready: Vec<usize> = self.messages.iter().enumerate().filter(|(_, m)| m.queued && self.signal(&m.from, camp)).map(|(i, _)| i).collect();
        if ready.is_empty() {
            return false;
        }
        let mut gone = Vec::new();
        for i in ready.into_iter().rev() {
            if let Some(m) = self.messages.remove(i) {
                gone.push(m);
            }
        }
        for mut m in gone.into_iter().rev() {
            m.queued = false;
            m.seq = self.next_seq;
            m.at = now;
            self.next_seq += 1;
            self.messages.push_back(m);
        }
        self.save();
        true
    }

    /// Forget what `peer` was sent (it joined again: it gets it all).
    pub fn forget(&mut self, peer: &EndpointId) {
        self.sent_threads.retain(|(p, _), _| p != peer);
        self.sent_devices.retain(|(p, _), _| p != peer);
        self.sent_read.retain(|(p, _), _| p != peer);
        self.cursor.retain(|(p, _), _| p != peer);
        self.sent_held.retain(|(p, _)| p != peer);
        self.sent_npcs.remove(peer);
        self.sent_names.remove(peer);
    }

    /// What `peer` (seen as `v`) was not sent yet; marks it sent. A
    /// thread's new messages wait while their character in it has no
    /// signal (the GM's never do); their own held ones come at once.
    pub fn outgoing(&mut self, peer: EndpointId, v: &Viewer, camp: &dyn Campaign) -> CommReply {
        let mut out = CommReply::default();
        let mut visible: Vec<Thread> = Vec::new();
        for t in self.threads.values() {
            if let Some(view) = self.view(t, v, camp) {
                visible.push(view);
            }
        }
        for t in &visible {
            if self.sent_threads.get(&(peer, t.id)) != Some(t) {
                out.threads.push(t.clone());
                self.sent_threads.insert((peer, t.id), t.clone());
            }
            // Messages: not while their character here has no signal.
            let reachable = v.gm || t.members.iter().any(|m| matches!(m, Ident::Pc(c) if v.mine.contains(c) && self.device(c, camp).signal));
            let from = self.cursor.get(&(peer, t.id)).copied().unwrap_or(0);
            let mut last = from;
            for m in self.messages.iter().filter(|m| m.thread == t.id && m.seq > from) {
                let own = m.author == peer;
                if m.queued {
                    // Its author sees it, marked queued (once).
                    if own && self.sent_held.insert((peer, m.id)) {
                        out.messages.push(m.clone());
                    }
                    continue;
                }
                if !reachable && !own {
                    break;
                }
                out.messages.push(m.clone());
                last = last.max(m.seq);
            }
            self.cursor.insert((peer, t.id), last);
            let r = self.read.get(&(peer, t.id)).copied().unwrap_or(0);
            if r > 0 && self.sent_read.get(&(peer, t.id)) != Some(&r) {
                out.read.push((t.id, r));
                self.sent_read.insert((peer, t.id), r);
            }
        }
        let n = self.sent_npcs.get(&peer).copied().unwrap_or(0);
        if n != self.npcs.len() {
            out.npcs = self.npcs.values().cloned().collect();
            self.sent_npcs.insert(peer, self.npcs.len());
        }
        let names: Vec<(CharacterId, String)> = camp.pcs().into_iter().map(|c| {
            let n = camp.name(&c);
            (c, n)
        }).collect();
        if self.sent_names.get(&peer) != Some(&names) {
            out.names = names.clone();
            self.sent_names.insert(peer, names);
        }
        let who: Vec<CharacterId> = if v.gm { camp.pcs() } else { v.mine.iter().cloned().collect() };
        for c in who {
            let d = self.device(&c, camp);
            if self.sent_devices.get(&(peer, c.clone())) != Some(&d) {
                out.devices.push((c.clone(), d.clone()));
                self.sent_devices.insert((peer, c), d);
            }
        }
        out
    }

    /// Whether `v` may fetch `blob`: in a message of a thread they see.
    pub fn may_fetch(&self, v: &Viewer, blob: &BlobId, camp: &dyn Campaign) -> bool {
        self.messages.iter().filter(|m| m.body.blob() == Some(blob)).any(|m| self.threads.get(&m.thread).and_then(|t| self.view(t, v, camp)).is_some())
    }
}

/// A character's device from their sheet: the active commlink (else the
/// first), bricked when its matrix condition track is full; none: no
/// signal.
pub fn device_of(ch: &chummer_core::character::Character) -> Device {
    use chummer_core::play::matrix;
    match matrix::shown_device(ch) {
        None => Device { signal: false, why: "no commlink".into(), ..Default::default() },
        Some(e) => {
            let bricked = matrix::filled(e) >= matrix::condition_monitor(e);
            Device { signal: !bricked, why: if bricked { "bricked".into() } else { String::new() }, name: e.get("name"), rating: matrix::total(e, "Device Rating"), off: false, network: None }
        }
    }
}

/// An app's copy of its commlink view, with its own messages shown at
/// once (marked as sending) until the server answers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommCopies {
    pub threads: BTreeMap<ThreadId, Thread>,
    /// By message id.
    pub messages: BTreeMap<u64, Message>,
    pub npcs: BTreeMap<NpcId, Npc>,
    pub read: BTreeMap<ThreadId, u64>,
    pub devices: BTreeMap<CharacterId, Device>,
    /// The player characters' names.
    #[serde(default)]
    pub names: BTreeMap<CharacterId, String>,
    /// Ops not answered yet, oldest first.
    pending: Vec<CommOp>,
    next_op: u64,
    /// Counts changes to what is shown.
    rev: u64,
    /// New messages from others since the last look (for the ping).
    #[serde(skip)]
    pub arrived: u64,
}

impl CommCopies {
    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Ops to send (all not answered: a resent one is taken once).
    pub fn outbox(&self) -> &[CommOp] {
        &self.pending
    }

    /// Ops waiting (sending, shown).
    pub fn waiting(&self) -> impl Iterator<Item = &CommOp> {
        self.pending.iter()
    }

    /// Queue `change` for the server (shown at once where it can be).
    pub fn queue(&mut self, change: CommChange) -> u64 {
        // Read marks only move forward: one already there sends nothing
        // (a view drawn from an older copy asks again; it is not resent).
        if let CommChange::Read { thread, seq } = &change {
            if self.read.get(thread).is_some_and(|r| r >= seq) {
                return 0;
            }
        }
        if self.next_op == 0 {
            self.next_op = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(1) as u64) << 8;
        }
        self.next_op += 1;
        if let CommChange::Read { thread, seq } = &change {
            let r = self.read.entry(*thread).or_insert(0);
            *r = (*r).max(*seq);
        }
        self.pending.push(CommOp { op: self.next_op, change });
        self.rev += 1;
        self.next_op
    }

    /// The server's answer or push. Returns the refusals (to say).
    pub fn take(&mut self, r: &CommReply, me: Option<EndpointId>) -> Vec<String> {
        for t in &r.threads {
            self.threads.insert(t.id, t.clone());
        }
        for m in &r.messages {
            if Some(m.author) != me && !self.messages.contains_key(&m.id) {
                self.arrived += 1;
            }
            self.messages.insert(m.id, m.clone());
        }
        if !r.npcs.is_empty() {
            self.npcs = r.npcs.iter().map(|n| (n.id, n.clone())).collect();
        }
        for (t, s) in &r.read {
            let e = self.read.entry(*t).or_insert(0);
            *e = (*e).max(*s);
        }
        for (c, d) in &r.devices {
            self.devices.insert(c.clone(), d.clone());
        }
        if !r.names.is_empty() {
            self.names = r.names.iter().cloned().collect();
        }
        let answered: HashSet<u64> = r.acked.iter().copied().chain(r.refused.iter().map(|x| x.0)).collect();
        self.pending.retain(|p| !answered.contains(&p.op));
        self.rev += 1;
        r.refused.iter().map(|x| x.1.clone()).collect()
    }

    /// A thread's messages in order (the server's order; held ones at
    /// their place in time).
    pub fn thread_messages(&self, t: ThreadId) -> Vec<&Message> {
        let mut v: Vec<&Message> = self.messages.values().filter(|m| m.thread == t).collect();
        v.sort_by_key(|m| (m.at, m.seq));
        v
    }

    /// Unread messages of a thread (from others).
    pub fn unread(&self, t: ThreadId, me: Option<EndpointId>) -> usize {
        let r = self.read.get(&t).copied().unwrap_or(0);
        self.messages.values().filter(|m| m.thread == t && m.seq > r && !m.queued && Some(m.author) != me).count()
    }

    /// An identity's name.
    pub fn name(&self, i: &Ident, character: impl Fn(&CharacterId) -> Option<String>) -> String {
        match i {
            Ident::Pc(c) => character(c).or_else(|| self.names.get(c).cloned()).unwrap_or_else(|| c.to_string()),
            Ident::Npc(n) => self.npcs.get(n).map_or_else(|| "?".to_owned(), |n| n.name.clone()),
        }
    }
}
