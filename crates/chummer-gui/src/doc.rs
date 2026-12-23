//! An open character as the GUI holds it, and where its changes go.
//!
//! The character is only reachable read-only (`Deref<Target = Character>`).
//! Every change is a [`Command`] sent through [`Doc::apply`], so the GUI
//! cannot change a character any other way. Two backends:
//!
//! - **Local**: a command [`Session`] (a file, or a member of a campaign
//!   that is not online). Undo and redo restore exact earlier states.
//! - **Online**: a copy in a campaign replica ([`PlayerSession`]): a
//!   player's own character, or (the GM's session) any character of the
//!   campaign. Commands are applied to the copy at once and queued; the
//!   session sends them to the campaign's server, which saves every
//!   change for good (its history).
//!
//! Online characters keep a copy of the backend's state here (the
//! backends sit behind locks) and take the new state when it changes:
//! [`Doc::refresh`] runs every frame and is cheap when nothing changed.
//!
//! Online characters save themselves. Undo there takes back this app's
//! last change on the server (a revert, logged like any change), and the
//! History panel goes back to any earlier version (a restore).

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chummer_core::character::Character;
use chummer_core::chumrs::{Extras, GuideState, HistoryItem};
use chummer_core::command::{Command, Rejected, Report, Session};
use chummer_core::engine::Engine;
use chummer_sync::msg::Hash;
use chummer_sync::replica::Refused;
use chummer_net::invite::Role;
use chummer_sync::msg::AdminRequest;
use chummer_sync::{CharacterId, PlayerSession, SyncMode};

use crate::pdf_ui::Status;

/// What Undo does on online characters (a tooltip).
pub const ONLINE_UNDO: &str = "Online character: it saves itself on the campaign's server. Undo takes back your last change there; Versions goes back to any earlier version.";

/// Where an online character's changes go: a campaign session (a
/// player's, or the GM's) and the character's id in the campaign.
#[derive(Clone)]
pub enum Backend {
    Player { session: PlayerSession, id: CharacterId },
}

impl Backend {
    pub fn session(&self) -> &PlayerSession {
        let Backend::Player { session, .. } = self;
        session
    }

    pub fn id(&self) -> &CharacterId {
        let Backend::Player { id, .. } = self;
        id
    }

    /// The GM's copy (any character of the campaign).
    pub fn is_gm(&self) -> bool {
        self.session().role() == Some(Role::Gm)
    }
}

struct Online {
    backend: Backend,
    ch: Character,
    /// What the copy was taken at: version and hash (GM), or confirmed
    /// version, hash and outbox length (player).
    seen: (u64, Hash, usize),
    revision: u64,
    /// Versions this app's Undo took back already (Undo goes on to the
    /// change before).
    undone: std::cell::RefCell<Vec<u64>>,
    /// The last sync state read (shown while a network task holds the
    /// replica).
    last_sync: std::cell::RefCell<Option<SyncState>>,
}

#[allow(clippy::large_enum_variant)] // one per open character; boxing the session buys nothing
enum Kind {
    Local(Session),
    Online(Box<Online>),
}

pub struct Doc {
    kind: Kind,
    engine: Arc<Engine>,
    /// What the `.chumrs` it was opened from kept besides the character
    /// (the history of earlier sessions, the guide's place); saved again
    /// with it.
    extras: Extras,
    /// A local character as it was when it opened ("Restore to when it
    /// was opened").
    opened: Option<Vec<u8>>,
}

impl Deref for Doc {
    type Target = Character;
    fn deref(&self) -> &Character {
        self.ch()
    }
}

/// How an online character stands, for the History panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncState {
    pub mode: Option<SyncMode>,
    pub pending: usize,
    pub refused: usize,
}

/// One line of an online character's log.
pub struct LogLine {
    pub at: i64,
    pub text: String,
    /// Set when the GM may revert it: the version that made it.
    pub revert: Option<u64>,
    pub refused: bool,
    /// The version it made (applied changes).
    pub version: Option<u64>,
}

/// A place in a local character's log.
#[derive(Debug, Clone, Copy)]
pub struct LogMark {
    len: usize,
    last: Option<u64>,
}

impl Doc {
    fn of(kind: Kind, engine: Arc<Engine>) -> Doc {
        let opened = match &kind {
            Kind::Local(s) => Some(chummer_core::command::snapshot(s.ch())),
            Kind::Online(_) => None,
        };
        Doc { kind, engine, extras: Extras::default(), opened }
    }

    /// Put a local character back to `version` of this session (after
    /// its first `version` changes): one change, `what` saying which.
    /// False when that cannot be rebuilt or nothing would change.
    pub fn restore_version(&mut self, version: usize, what: &str) -> bool {
        let Kind::Local(s) = &self.kind else { return false };
        let Some(state) = s.state_at(version) else { return false };
        let snapshot = chummer_core::command::snapshot(&state);
        self.apply(Command::Revert { snapshot, what: what.to_owned(), from: 0, to: 0 }).is_ok_and(|r| r.changed)
    }

    /// Put a local character back as it was when it opened: one change
    /// (it can be undone). False when nothing changed since.
    pub fn restore_opened(&mut self) -> bool {
        let Some(snapshot) = self.opened.clone() else { return false };
        self.apply(Command::Revert { snapshot, what: "Restored to when it was opened".into(), from: 0, to: 0 }).is_ok_and(|r| r.changed)
    }

    /// Make a local character what `ch` (a kept copy of it) is: one change
    /// (it can be undone). False when nothing would change.
    pub fn restore_copy(&mut self, ch: &Character, what: &str) -> bool {
        let snapshot = chummer_core::command::snapshot(ch);
        matches!(self.kind, Kind::Local(_)) && self.apply(Command::Revert { snapshot, what: what.to_owned(), from: 0, to: 0 }).is_ok_and(|r| r.changed)
    }

    /// Take what a `.chumrs` kept besides the character (see
    /// [`chummer_core::chumrs::load_any`]).
    pub fn set_extras(&mut self, extras: Extras) {
        self.extras = extras;
    }

    /// The history saved in the file, from earlier sessions (oldest
    /// first).
    pub fn earlier_history(&self) -> &[HistoryItem] {
        &self.extras.history
    }

    pub fn guide_state(&self) -> Option<&GuideState> {
        self.extras.guide.as_ref()
    }

    /// Where guided creation is, saved with the character in a `.chumrs`.
    pub fn set_guide_state(&mut self, g: Option<GuideState>) {
        self.extras.guide = g;
    }

    /// What a save writes besides the character: the earlier history and
    /// this session's changes, the guide's place.
    pub fn extras_for_save(&self) -> Extras {
        let mut e = self.extras.clone();
        if let Kind::Local(s) = &self.kind {
            e.history.extend(s.log().iter().map(|l| HistoryItem { at: l.envelope.at, author: l.envelope.author.clone(), description: l.description.clone() }));
        }
        e
    }

    pub fn new(ch: Character, engine: Arc<Engine>) -> Doc {
        Doc::of(Kind::Local(Session::new(ch)), engine)
    }

    /// A character whose commands carry `author` (the campaign's GM).
    pub fn with_author(ch: Character, engine: Arc<Engine>, author: &str) -> Doc {
        Doc::of(Kind::Local(Session::new(ch).with_author(author)), engine)
    }

    /// A character of an online campaign; `None` when the backend does not
    /// have it.
    pub fn online(backend: Backend, engine: Arc<Engine>) -> Option<Doc> {
        let (ch, seen) = pull(&backend)?;
        Some(Doc::of(Kind::Online(Box::new(Online { backend, ch, seen, revision: 0, undone: Default::default(), last_sync: Default::default() })), engine))
    }

    /// The vehicle house rules (drone mods, drone armor) of the
    /// character's settings.
    pub fn vehicle_rules(&self) -> chummer_core::items::vehicle::VehicleRules {
        chummer_core::items::vehicle::VehicleRules { ignore_rules: self.ch().flag("ignorerules"), ..self.engine.rules_for(self.ch()).vehicle }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn ch(&self) -> &Character {
        match &self.kind {
            Kind::Local(s) => s.ch(),
            Kind::Online(o) => &o.ch,
        }
    }

    /// Where a local character's log is now, for [`Doc::commands_since`].
    pub fn log_mark(&self) -> LogMark {
        let log = self.session().map(Session::log).unwrap_or_default();
        LogMark { len: log.len(), last: log.last().map(|l| l.envelope.seed) }
    }

    /// The commands applied to a local character after `mark`. The entry
    /// before it counts when a newer value took its place since (typing in
    /// one field is one entry).
    pub fn commands_since(&self, mark: LogMark) -> Vec<Command> {
        let log = self.session().map(Session::log).unwrap_or_default();
        let from = match mark.len.checked_sub(1).and_then(|i| log.get(i)) {
            Some(l) if Some(l.envelope.seed) != mark.last => mark.len - 1,
            _ => mark.len,
        };
        log.get(from..).unwrap_or_default().iter().map(|l| l.envelope.cmd.clone()).collect()
    }

    /// The local session (local characters only).
    pub fn session(&self) -> Option<&Session> {
        match &self.kind {
            Kind::Local(s) => Some(s),
            Kind::Online(_) => None,
        }
    }

    pub fn backend(&self) -> Option<&Backend> {
        match &self.kind {
            Kind::Local(_) => None,
            Kind::Online(o) => Some(&o.backend),
        }
    }

    pub fn is_online(&self) -> bool {
        matches!(self.kind, Kind::Online(_))
    }

    /// An online character: (campaign id, character id).
    pub fn player_key(&self) -> Option<(String, CharacterId)> {
        let b = self.backend()?;
        Some((b.session().link().campaign.to_string(), b.id().clone()))
    }

    /// Counts every change, local or arriving from the campaign.
    pub fn revision(&self) -> u64 {
        match &self.kind {
            Kind::Local(s) => s.revision(),
            Kind::Online(o) => o.revision,
        }
    }

    /// Take the backend's newest state, if it changed. Returns whether it
    /// did.
    pub fn refresh(&mut self) -> bool {
        self.refresh_with(false)
    }

    /// [`Doc::refresh`]; `wait`: for the lock (after this app's own
    /// change, which must show at once), else a lock a network task holds
    /// means trying again on a later frame.
    fn refresh_with(&mut self, wait: bool) -> bool {
        let _s = crate::trace::span("online refresh");
        let Kind::Online(o) = &mut self.kind else { return false };
        let now = {
            let Backend::Player { session, id } = &o.backend;
            let r = if wait { Some(session.replica()) } else { session.try_replica() };
            let Some(r) = r else { return false };
            (r.version(id), r.confirmed_hash(id), r.outbox(id).len())
        };
        let (Some(v), Some(h), n) = now else { return false };
        if (v, h, n) == o.seen {
            return false;
        }
        let pulled = if wait { pull(&o.backend) } else { try_pull(&o.backend) };
        let Some((mut ch, seen)) = pulled else { return false };
        ch.file = o.ch.file.clone();
        // The server keeps it (for the GM too: no local copy to write).
        ch.dirty = false;
        o.ch = ch;
        o.seen = seen;
        o.revision += 1;
        true
    }

    /// Run a command; the only way the GUI changes a character.
    pub fn apply(&mut self, cmd: Command) -> Result<Report, Rejected> {
        let _s = crate::trace::span("command apply");
        let engine = self.engine.clone();
        let r = match &mut self.kind {
            Kind::Local(s) => return s.apply(&engine, cmd),
            Kind::Online(o) => {
                let Backend::Player { session, id } = &o.backend;
                session.edit_now(id, cmd)?
            }
        };
        self.refresh_with(true);
        Ok(r)
    }

    /// Run a command; a rejection goes to the status bar. Returns the
    /// report when it ran.
    pub fn run(&mut self, cmd: Command, status: &mut Status) -> Option<Report> {
        match self.apply(cmd) {
            Ok(r) => Some(r),
            Err(e) => {
                *status = Some((e.reason, true));
                None
            }
        }
    }

    /// Run a command whose rejection needs no message (the control was
    /// only enabled when it could run). Returns whether it changed
    /// anything.
    pub fn set(&mut self, cmd: Command) -> bool {
        self.apply(cmd).is_ok_and(|r| r.changed)
    }

    #[cfg(test)]
    pub fn can_undo(&self) -> bool {
        match &self.kind {
            Kind::Local(s) => s.can_undo(),
            Kind::Online(o) => o.backend.session().is_online() && self.last_mine().is_some(),
        }
    }

    /// The newest version this app made of an online character (what
    /// Undo takes back).
    fn last_mine(&self) -> Option<u64> {
        let Kind::Online(o) = &self.kind else { return None };
        let Backend::Player { session, id } = &o.backend;
        let r = session.try_replica()?;
        let me = r.me()?;
        let undone = o.undone.borrow();
        r.feed().iter().rev().filter(|f| f.character == *id && f.author == me && f.rejected.is_none() && !f.revert).filter_map(|f| f.version).find(|v| !undone.contains(v))
    }

    #[cfg(test)]
    pub fn can_redo(&self) -> bool {
        self.session().is_some_and(Session::can_redo)
    }

    pub fn undo_label(&self) -> Option<&str> {
        match &self.kind {
            Kind::Local(s) => s.undo_label(),
            Kind::Online(_) => self.last_mine().map(|_| "your last change"),
        }
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.session()?.redo_label()
    }

    pub fn undo(&mut self) -> Option<String> {
        let v = self.last_mine();
        match &mut self.kind {
            Kind::Local(s) => s.undo(),
            Kind::Online(o) => {
                let Backend::Player { session, id } = &o.backend;
                let v = v?;
                o.undone.borrow_mut().push(v);
                session.admin_now(AdminRequest::Revert { id: id.clone(), version: v });
                Some("Taking back your last change…".into())
            }
        }
    }

    pub fn redo(&mut self) -> Option<String> {
        match &mut self.kind {
            Kind::Local(s) => s.redo(),
            Kind::Online(_) => None,
        }
    }

    /// A save to `path` (an online character: a copy of it) as a job for
    /// another thread: a copy of the character is taken now and written
    /// by the returned closure.
    /// Then call [`Doc::saved`] with [`Doc::revision`] as it was here.
    pub fn save_job(&self, path: PathBuf) -> impl FnOnce() -> std::io::Result<()> + Send + 'static {
        let engine = self.engine.clone();
        let mut copy = self.ch().clone();
        let extras = self.extras_for_save();
        move || {
            let _s = crate::trace::span("save file");
            engine.save_with(&mut copy, &path, &extras)
        }
    }

    /// An export of a copy (to a Chummer5a `.chum5`/`.chum5lz` path given
    /// later, e.g. after a file dialog) as a job for another thread. The character keeps its own file and
    /// stays as modified as it was.
    pub fn export_job_lazy(&self) -> impl FnOnce(PathBuf) -> std::io::Result<()> + Send + 'static {
        let engine = self.engine.clone();
        let mut copy = self.ch().clone();
        move |path| engine.save(&mut copy, &path)
    }

    /// A [`Doc::save_job`] to `path` succeeded; `revision` is what
    /// [`Doc::revision`] was when it started (a later change keeps the
    /// character modified).
    pub fn saved(&mut self, path: &Path, revision: u64) {
        let unchanged = self.revision() == revision;
        match &mut self.kind {
            Kind::Local(s) => s.saved_as(path, unchanged),
            Kind::Online(o) => {
                if o.backend.is_gm() {
                    o.ch.file = Some(path.to_owned());
                    if unchanged {
                        o.ch.dirty = false;
                    }
                }
            }
        }
    }

    /// An online character's sync state.
    pub fn sync_state(&self) -> Option<SyncState> {
        let Kind::Online(o) = &self.kind else { return None };
        let Backend::Player { session, id } = &o.backend;
        // While a network task holds the replica: the last state.
        let Some(r) = session.try_replica() else { return o.last_sync.borrow().clone() };
        let s = SyncState { mode: session.last_mode(), pending: r.outbox(id).len(), refused: r.refused().iter().filter(|x| x.character == *id).count() };
        *o.last_sync.borrow_mut() = Some(s.clone());
        Some(s)
    }

    /// The player's refused commands for this character.
    pub fn refused(&self) -> Vec<Refused> {
        match self.backend() {
            Some(Backend::Player { session, id }) => session.replica().refused().iter().filter(|r| r.character == *id).cloned().collect(),
            _ => Vec::new(),
        }
    }

    pub fn dismiss_refused(&mut self) {
        if let Some(Backend::Player { session, .. }) = self.backend() {
            session.dismiss_refused();
        }
    }

    /// An online character's log, newest first: for a player, their
    /// character's feed as its owner reads it ("GM gave you 100 karma:
    /// note"); for the GM, the campaign's feed for it. Every applied change
    /// can be reverted (the server says when one is too old).
    pub fn log(&self) -> Vec<LogLine> {
        let Some(Backend::Player { session, id }) = self.backend() else { return Vec::new() };
        let gm = self.backend().is_some_and(Backend::is_gm);
        let r = session.replica();
        let oldest = r.gm_state().and_then(|g| g.revertible_from.iter().find(|(c, _)| c == id).map(|(_, v)| *v)).unwrap_or(0);
        r.feed()
            .iter()
            .rev()
            .filter(|f| f.character == *id)
            .map(|f| LogLine { at: f.at, text: if gm { f.to_string() } else { chummer_sync::feed::for_owner(f) }, revert: f.version.filter(|v| *v >= oldest), refused: f.rejected.is_some(), version: f.version })
            .collect()
    }

    /// The server's full history of an online character, as far as it
    /// was loaded ([`Doc::load_history`]), newest first.
    pub fn server_history(&self) -> Option<chummer_sync::msg::HistoryPage> {
        let Some(Backend::Player { session, id }) = self.backend() else { return None };
        session.try_replica().and_then(|r| r.history(id).cloned())
    }

    /// Asks the server for (more of) the character's history.
    pub fn load_history(&self, before: Option<u64>) {
        if let Some(Backend::Player { session, id }) = self.backend() {
            session.history_now(id.clone(), before, 100);
        }
    }

    /// Revert the change that made `version` (on the server; the result
    /// arrives like any change).
    pub fn revert(&mut self, version: u64) -> Result<String, String> {
        let Some(Backend::Player { session, id }) = self.backend() else { return Err("only online characters are reverted this way".into()) };
        session.admin_now(AdminRequest::Revert { id: id.clone(), version });
        Ok(format!("Reverting version {version}…"))
    }

    /// Set the character back to how it was at `version` (as a new
    /// version on the server; nothing is lost).
    pub fn restore(&mut self, version: u64) -> Result<String, String> {
        let Some(Backend::Player { session, id }) = self.backend() else { return Err("only online characters have a server history".into()) };
        session.admin_now(AdminRequest::Restore { id: id.clone(), version });
        Ok(format!("Going back to version {version}…"))
    }
}

/// [`pull`] when no other thread holds the lock.
fn try_pull(b: &Backend) -> Option<(Character, (u64, Hash, usize))> {
    let Backend::Player { session, id } = b;
    let r = session.try_replica()?;
    Some((r.character(id)?.clone(), (r.version(id)?, r.confirmed_hash(id)?, r.outbox(id).len())))
}

fn pull(b: &Backend) -> Option<(Character, (u64, Hash, usize))> {
    let Backend::Player { session, id } = b;
    let r = session.replica();
    Some((r.character(id)?.clone(), (r.version(id)?, r.confirmed_hash(id)?, r.outbox(id).len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_only_through_commands() {
        let Ok(engine) = Engine::load() else { return };
        let engine = Arc::new(engine);
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin.chum5");
        let mut doc = Doc::new(Character::load(&p).unwrap(), engine);
        let before = doc.session().unwrap().state_hash();
        assert!(doc.set(Command::SetField { key: "alias".into(), value: "Doc".into() }));
        assert_eq!(doc.field("alias"), "Doc");
        assert_eq!(doc.session().unwrap().version(), 1);
        assert!(doc.undo().is_some());
        assert_eq!(doc.session().unwrap().state_hash(), before);
    }
}
