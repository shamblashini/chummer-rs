//! One campaign on an authority server: [`CampaignHub`] holds the
//! [`Authority`], answers its members' requests, pushes what changed to
//! the connected ones, and keeps everything on disk (the authority file,
//! its journal and the characters' full [`History`]).
//!
//! A campaign's folder (`<server>/campaigns/<id>/`):
//! - `campaign.authority`: the authority, saved every couple of seconds
//!   when it changed;
//! - `campaign.authority.journal`: what changed since that save, synced
//!   before any answer goes out (so a crash loses nothing acknowledged);
//! - `history/`: every change to every character, for good.
//!
//! The server's admins are the GMs of every campaign: they join without an
//! invite, as GM members.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chummer_core::character::Character;
use chummer_core::command;
use chummer_core::engine::Engine;
use chummer_net::invite::{CampaignId, Role};
use chummer_net::wire::{self, CampaignSummary, DenyReason, Frame};
use chummer_net::EndpointId;
use tokio::sync::mpsc;

use crate::authority::{Authority, SnapshotJob, FORMAT_BYTES};
use crate::history::{History, SNAPSHOT_EVERY};
use crate::journal::Journal;
use crate::lockwatch::{self, Guard};
use crate::knowledge::KnowledgeStore;
use crate::scenes::{SceneStore, ScenesReply};
use crate::msg::{self, AdminReply, AdminRequest, CharacterId, ClientMessage, DecodeError, HistoryEntry, HistoryPage, ServerMessage, TableRoll, VersionNotice};

/// The start of the refusal of a character that is in the campaign
/// already (an upload resumed after a break skips those).
pub const ALREADY: &str = "the character is in the campaign already";

/// The name of the server's own entry in a campaign's membership (a GM,
/// as it makes changes for them): nobody to write to.
pub const SERVER_NAME: &str = "Server";

/// How long a picture-route token is good for.
pub const BLOB_TOKEN_SECS: u64 = 3600;
/// The most picture bytes one campaign keeps.
pub const BLOB_QUOTA: u64 = 4 << 30;

/// Why a picture route says no.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobRefusal {
    Unauthorized,
    NotFound,
    TooLarge,
    Failed,
}

/// Where a connection's pushes go.
pub type Outbox = mpsc::UnboundedSender<Frame>;

/// The file name of a campaign's authority in its folder.
pub const AUTHORITY_FILE: &str = "campaign.authority";

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub(crate) fn now_ms() -> i64 {
    chummer_core::campaign::now_ms()
}

/// Who sends a request: the device, whether it is a server admin, and
/// its connection (for pushes).
#[derive(Debug, Clone)]
pub struct Caller {
    pub device: EndpointId,
    pub admin: bool,
    /// The admin's name on the server (for the GM member it becomes).
    pub admin_name: String,
    pub conn: u64,
    pub outbox: Outbox,
}

/// One campaign on the server. See the module documentation.
pub struct CampaignHub {
    id: CampaignId,
    authority: Mutex<Authority>,
    engine: Arc<Engine>,
    path: PathBuf,
    history: History,
    journal: Mutex<Journal>,
    saving: Mutex<()>,
    /// Held from applying a change until it is in the journal and the
    /// history (requests and saves take it in that order before the
    /// authority's lock): changes reach the disk in version order, and
    /// none is answered before it is there.
    commit: Mutex<()>,
    dirty: AtomicBool,
    /// A change that must be on disk before it is answered (the
    /// campaign's rulesets): saved once the request is done.
    save_soon: AtomicBool,
    /// Connected devices that joined: their connections' outboxes.
    sessions: Mutex<BTreeMap<EndpointId, Vec<(u64, Outbox)>>>,
    /// The engine's settings revision the authority's presets are from.
    presets_rev: AtomicU64,
    last_change: AtomicI64,
    /// Per character, the version of its newest history snapshot.
    snapshotted: Mutex<HashMap<CharacterId, u64>>,
    /// Boards and battle scenes (`scenes/`).
    scenes: Mutex<SceneStore>,
    /// Pictures and files (blobs), by hash: where the server keeps them,
    /// and what the campaign has (hash, size), read once at open.
    media: Arc<dyn crate::media::MediaStore>,
    blob_index: Mutex<BTreeMap<chummer_core::blob::BlobId, u64>>,
    /// Tokens for the picture routes: device and expiry (Unix seconds).
    blob_tokens: Mutex<HashMap<String, (EndpointId, u64)>>,
    /// The GM's knowledge base for the members (`knowledge.json`; the
    /// pack is a blob).
    knowledge: Mutex<KnowledgeStore>,
    /// The notes vault (`notes/`).
    notes: Mutex<crate::notes::NoteStore>,
    /// The commlinks (`commlink.json`).
    commlink: Mutex<crate::commlink::CommStore>,
    /// The server's AI keys, when it serves AI assistants (an authority
    /// server; not the app's own).
    ai: std::sync::OnceLock<Arc<crate::mcp::AiKeys>>,
}

impl std::fmt::Debug for CampaignHub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CampaignHub").field("id", &self.id).field("path", &self.path).finish_non_exhaustive()
    }
}

impl CampaignHub {
    /// A new, empty campaign in `dir`, hosted by the server `server`; its
    /// blobs in `media`.
    pub fn create_in(dir: &Path, engine: Arc<Engine>, id: CampaignId, server: EndpointId, name: &str, media: Arc<dyn crate::media::MediaStore>) -> std::io::Result<CampaignHub> {
        std::fs::create_dir_all(dir)?;
        let mut a = Authority::new(id, server, SERVER_NAME);
        a.set_name(name);
        let hub = CampaignHub::with(dir, engine, a, false, media);
        hub.save_now()?;
        Ok(hub)
    }

    /// The campaign saved in `dir`, its blobs in its folder.
    pub fn open(dir: &Path, engine: Arc<Engine>) -> Result<CampaignHub, String> {
        let media = Arc::new(crate::media::DiskMedia::new(dir.parent().unwrap_or(dir)));
        Self::open_in(dir, engine, media)
    }

    /// The campaign saved in `dir` (with the changes its journal kept),
    /// its blobs in `media`.
    pub fn open_in(dir: &Path, engine: Arc<Engine>, media: Arc<dyn crate::media::MediaStore>) -> Result<CampaignHub, String> {
        let path = dir.join(AUTHORITY_FILE);
        let mut a = Authority::load(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        // The rulesets in place before the journal's changes run again.
        let seeded = Self::prepare(&mut a, &engine);
        let (entries, rolls) = Journal::read(&path);
        let mut replayed = 0;
        for (id, entry) in entries {
            match a.replay(&engine, &id, &entry) {
                Ok(true) => replayed += 1,
                Ok(false) => {}
                Err(e) => tracing::warn!("campaign journal: {e}"),
            }
        }
        replayed += rolls.iter().filter(|r| a.replay_roll(r)).count();
        if replayed > 0 {
            tracing::info!("{}: took back {replayed} change(s) made after the last save from the journal", a.campaign());
        }
        let _ = (a.take_applied(), a.take_rolled());
        Ok(CampaignHub::with(dir, engine, a, replayed > 0 || seeded, media))
    }

    /// The built-ins and the campaign's rulesets in place (in the engine,
    /// under the campaign's scope). A campaign saved before it kept its
    /// rulesets takes them from the server's settings folder; returns
    /// whether it did.
    fn prepare(a: &mut Authority, engine: &Engine) -> bool {
        let lib = engine.settings();
        a.set_presets(lib.clone());
        let (seeded, missing) = a.seed_rulesets(&lib);
        if seeded {
            tracing::info!("{}: keeps its rulesets now ({})", a.campaign(), a.rulesets().map(|r| r.key.as_str()).collect::<Vec<_>>().join(", "));
        }
        if !missing.is_empty() {
            tracing::warn!("{}: settings presets its characters name that the server does not have (they use Standard until the GM sends them): {}", a.campaign(), missing.join(", "));
        }
        engine.set_campaign_presets(&a.presets_scope(), a.ruleset_presets());
        seeded
    }

    /// The campaign's rulesets changed: the engine resolves its
    /// characters' presets with the new ones.
    fn install_rulesets(&self) {
        let (scope, presets) = {
            let a = self.authority();
            (a.presets_scope(), a.ruleset_presets())
        };
        self.engine.set_campaign_presets(&scope, presets);
    }

    fn with(dir: &Path, engine: Arc<Engine>, mut a: Authority, dirty: bool, media: Arc<dyn crate::media::MediaStore>) -> CampaignHub {
        let blob_index = match media.list(&a.campaign()) {
            Ok(l) => l.into_iter().collect(),
            Err(e) => {
                tracing::warn!("{}: the pictures could not be listed: {e}", a.campaign());
                BTreeMap::new()
            }
        };
        let dirty = Self::prepare(&mut a, &engine) || dirty;
        let path = dir.join(AUTHORITY_FILE);
        // Older logs are rewritten in the current form, and the campaign
        // is saved once (in the current form too).
        let history = History::new(dir.join("history"));
        match history.upgrade() {
            Ok(0) => {}
            Ok(n) => tracing::info!("{}: upgraded the history of {n} character(s)", a.campaign()),
            Err(e) => tracing::warn!("{}: could not upgrade the history: {e}", a.campaign()),
        }
        let dirty = dirty || std::fs::read(&path).ok().is_some_and(|b| b.get(4..6) != Some(&FORMAT_BYTES));
        CampaignHub {
            id: a.campaign(),
            authority: Mutex::new(a),
            presets_rev: AtomicU64::new(engine.settings_rev()),
            engine,
            journal: Mutex::new(Journal::new(&path)),
            history,
            path,
            saving: Mutex::new(()),
            commit: Mutex::new(()),
            dirty: AtomicBool::new(dirty),
            save_soon: AtomicBool::new(false),
            sessions: Mutex::default(),
            last_change: AtomicI64::new(0),
            snapshotted: Mutex::default(),
            scenes: Mutex::new(SceneStore::open(&dir.join("scenes"))),
            media,
            blob_index: Mutex::new(blob_index),
            blob_tokens: Mutex::default(),
            knowledge: Mutex::new(KnowledgeStore::open(&dir.join("knowledge.json"))),
            notes: Mutex::new(crate::notes::NoteStore::open(&dir.join("notes"))),
            commlink: Mutex::new(crate::commlink::CommStore::open(&dir.join("commlink.json"))),
            ai: std::sync::OnceLock::new(),
        }
    }

    pub fn id(&self) -> CampaignId {
        self.id
    }

    pub fn authority(&self) -> Guard<'_, Authority> {
        lockwatch::lock(&self.authority, "authority")
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// The campaign as the server's list shows it.
    pub fn summary(&self) -> CampaignSummary {
        let a = self.authority();
        let players = a.members().values().filter(|m| m.role == Role::Player).count() as u32;
        CampaignSummary { id: self.id, name: a.name().to_owned(), characters: a.characters().count() as u32, players, last_change: self.last_change.load(Ordering::Relaxed).max(a.feed().back().map_or(0, |f| f.at)) }
    }

    /// The devices connected to this campaign now.
    pub fn online(&self) -> Vec<EndpointId> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect()
    }

    fn touch(&self) {
        self.dirty.store(true, Ordering::Release);
        self.last_change.store(now_ms(), Ordering::Relaxed);
    }

    /// Writes changes to the journal and the history, before anyone is
    /// told about them.
    fn record(&self, applied: Vec<(CharacterId, msg::Entry)>, rolled: Vec<TableRoll>) {
        if applied.is_empty() && rolled.is_empty() {
            return;
        }
        if let Err(e) = self.journal.lock().unwrap_or_else(|e| e.into_inner()).append(&applied, &rolled) {
            tracing::warn!("{}: could not write the journal (a crash now would lose the last changes): {e}", self.id);
        }
        if let Err(e) = self.history.append(&applied) {
            tracing::warn!("{}: could not write the history: {e}", self.id);
        }
    }

    /// Makes snapshots without holding the lock.
    fn warm(&self, jobs: Vec<SnapshotJob>) {
        if jobs.is_empty() {
            return;
        }
        let made: Vec<_> = jobs.into_iter().map(SnapshotJob::make).collect();
        self.authority().put_snapshots(made);
    }

    /// Hands the authority the engine's presets again when they changed.
    pub fn refresh_presets(&self) {
        let rev = self.engine.settings_rev();
        if self.presets_rev.swap(rev, Ordering::AcqRel) != rev {
            self.authority().set_presets(self.engine.settings());
            let all = self.online();
            self.sweep(&all);
        }
    }

    pub fn save_if_dirty(&self) -> std::io::Result<()> {
        if self.dirty.swap(false, Ordering::AcqRel) {
            if let Err(e) = self.save_now() {
                self.dirty.store(true, Ordering::Release);
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn save_now(&self) -> std::io::Result<()> {
        let _one = self.saving.lock().unwrap_or_else(|e| e.into_inner());
        let jobs = self.authority().save_snapshot_work();
        self.warm(jobs);
        let (bytes, due) = {
            let _commit = self.commit.lock().unwrap_or_else(|e| e.into_inner());
            let mut a = self.authority();
            let (applied, rolled) = (a.take_applied(), a.take_rolled());
            self.record(applied, rolled);
            let bytes = a.to_bytes();
            self.journal.lock().unwrap_or_else(|e| e.into_inner()).rotate()?;
            // History snapshots that are due.
            let mut snap = self.snapshotted.lock().unwrap_or_else(|e| e.into_inner());
            let ids: Vec<CharacterId> = a.characters().cloned().collect();
            let mut due = Vec::new();
            for id in ids {
                let last = *snap.entry(id.clone()).or_insert_with(|| self.history.last_snapshot(&id).unwrap_or(u64::MAX));
                let v = a.version(&id).unwrap_or(0);
                if last == u64::MAX || v >= last + SNAPSHOT_EVERY {
                    if let Some((v, b)) = a.current_snapshot(&id) {
                        snap.insert(id.clone(), v);
                        due.push((id, v, b));
                    }
                }
            }
            (bytes, due)
        };
        crate::persist::write_atomic_private(&self.path, &bytes)?;
        self.journal.lock().unwrap_or_else(|e| e.into_inner()).saved()?;
        for (id, v, b) in due {
            if let Err(e) = self.history.snapshot(&id, v, &b) {
                tracing::warn!("{}: could not keep a history snapshot of {id}: {e}", self.id);
            }
        }
        Ok(())
    }

    /// A connection went away.
    pub fn disconnect(&self, device: &EndpointId, conn: u64) {
        let mut s = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(list) = s.get_mut(device) {
            list.retain(|(c, _)| *c != conn);
            if list.is_empty() {
                s.remove(device);
            }
        }
        drop(s);
        self.authority().gm_changed();
        // (The in-game time stops when the last GM goes.)
        let gms = self.gm_devices();
        let stopped = gms.is_empty() && self.stop_clock();
        self.sweep(&if stopped { self.online() } else { gms });
    }

    /// The campaign's clock stands still: no GM is here, or the server
    /// stops.
    pub fn stop_clock(&self) -> bool {
        self.commlink().gm_here(false, now_ms())
    }

    /// Hangs up on `device` (its invite was revoked, replaced or removed),
    /// telling it why.
    fn hang_up(&self, device: &EndpointId, why: DenyReason) {
        let gone = self.sessions.lock().unwrap_or_else(|e| e.into_inner()).remove(device);
        for (_, out) in gone.into_iter().flatten() {
            let _ = out.send(Frame::Push { campaign: self.id, payload: msg::encode(&ServerMessage::Denied(why.clone())) });
        }
    }

    fn gm_devices(&self) -> Vec<EndpointId> {
        let a = self.authority();
        self.online().into_iter().filter(|p| a.role(p) == Some(Role::Gm)).collect()
    }

    /// Sends the connected `peers` what they were not sent yet: pushes,
    /// memberships, rolls, chat lines, and to GM devices the GM's view.
    pub fn sweep(&self, peers: &[EndpointId]) {
        let sessions: Vec<(EndpointId, Vec<Outbox>)> = {
            let s = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            peers.iter().filter_map(|p| s.get(p).map(|l| (*p, l.iter().map(|(_, o)| o.clone()).collect()))).collect()
        };
        if sessions.is_empty() {
            return;
        }
        let online = self.online();
        for (peer, outs) in sessions {
            let jobs = self.authority().push_snapshot_work(&peer, None, None, false);
            self.warm(jobs);
            let mut a = self.authority();
            let mut msgs = a.outgoing_for(&peer);
            if a.gm_state_stale(&peer) {
                let mut st = a.gm_state(&online);
                st.ai_keys = self.ai.get().map(|k| k.list(self.id)).unwrap_or_default();
                msgs.push(ServerMessage::GmState(st));
            }
            msgs.extend(a.campaign_doc_for(&peer));
            for m in &msgs {
                a.mark_sent(peer, m);
                if matches!(m, ServerMessage::GmState(_)) {
                    a.mark_gm_state_sent(peer);
                }
            }
            let role = a.role(&peer);
            let secrets = a.hidden_from(&peer);
            drop(a);
            if let Some(role) = role {
                let updates = self.scenes().outgoing_but(peer, role, &secrets);
                if !updates.is_empty() {
                    msgs.push(ServerMessage::Scenes(ScenesReply { updates, ..Default::default() }));
                }
                // Members only: no role, no knowledge base.
                if let Some(k) = self.knowledge().outgoing(peer, role == Role::Gm) {
                    msgs.push(ServerMessage::Knowledge(k));
                }
                let n = self.notes().outgoing(peer, role);
                if !n.is_empty() {
                    msgs.push(ServerMessage::Notes(n));
                }
                let c = self.comm_outgoing(peer);
                if !c.is_empty() {
                    msgs.push(ServerMessage::Commlink(c));
                }
            }
            for m in msgs {
                let payload = msg::encode(&m);
                for o in &outs {
                    let _ = o.send(Frame::Push { campaign: self.id, payload: payload.clone() });
                }
            }
        }
    }

    /// One request (encoded `ClientMessage`); returns the encoded answer.
    /// Blocking (it may compress snapshots): call it off the async
    /// workers.
    pub fn request(&self, caller: &Caller, payload: &[u8]) -> Vec<u8> {
        let msg: ClientMessage = match msg::decode(payload) {
            Ok(m) => m,
            Err(DecodeError::Version(_)) => return VersionNotice::mine().encode(),
            Err(e) => return msg::encode(&ServerMessage::Error(e.to_string())),
        };
        self.refresh_presets();
        let commit = self.commit.lock().unwrap_or_else(|e| e.into_inner());
        let (reply, notify) = self.handle(caller, msg);
        let mut a = self.authority();
        let (applied, rolled) = (a.take_applied(), a.take_rolled());
        drop(a);
        self.record(applied, rolled);
        drop(commit);
        // The campaign's rules on disk before anyone hears of them (a
        // crash must not take players back to the old ones).
        if self.save_soon.swap(false, Ordering::AcqRel) {
            if let Err(e) = self.save_now() {
                tracing::warn!("{}: could not save the campaign's rules: {e}", self.id);
                return msg::encode(&ServerMessage::Error(format!("the server could not save the change: {e}")));
            }
        }
        // The caller is up to date with what its answer carries.
        if let Some(r) = &reply {
            self.authority().mark_sent(caller.device, r);
        }
        let mut notify = notify;
        notify.extend(self.gm_devices());
        notify.sort();
        notify.dedup();
        self.sweep(&notify);
        msg::encode(&reply.unwrap_or(ServerMessage::Admin(AdminReply::Done)))
    }

    fn register(&self, caller: &Caller) {
        let mut s = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let list = s.entry(caller.device).or_default();
        if !list.iter().any(|(c, _)| *c == caller.conn) {
            list.push((caller.conn, caller.outbox.clone()));
        }
    }

    fn handle(&self, caller: &Caller, msg: ClientMessage) -> (Option<ServerMessage>, Vec<EndpointId>) {
        let peer = caller.device;
        if !matches!(msg, ClientMessage::Join { .. }) && self.authority().role(&peer).is_none() {
            return (Some(ServerMessage::Denied(DenyReason::NotInvited)), Vec::new());
        }
        match msg {
            ClientMessage::Join { name, have, invite, builtins } => {
                let jobs = self.authority().push_snapshot_work(&peer, None, Some(&have), false);
                self.warm(jobs);
                let mut a = self.authority();
                if caller.admin && a.role(&peer).is_none() {
                    let n = if caller.admin_name.trim().is_empty() { name.clone() } else { caller.admin_name.clone() };
                    a.add_member(peer, Role::Gm, n);
                }
                let admitted = match a.admit(peer, self.id, invite.as_ref().map(|m| m.public()), now_secs()) {
                    Ok(x) => x,
                    Err(d) => {
                        tracing::info!("{}: refused {}: {d}", self.id, peer.fmt_short());
                        return (Some(ServerMessage::Denied(d)), Vec::new());
                    }
                };
                a.note_builtins(&peer, builtins);
                let mut notify = Vec::new();
                if admitted.claimed {
                    tracing::info!("{}: {} claimed the invite \"{}\"", self.id, peer.fmt_short(), admitted.label);
                    notify = a.system_chat(&format!("{} joined the campaign", admitted.label), now_ms());
                }
                a.gm_changed();
                let reply = match a.join(peer, &name, &have) {
                    Ok((membership, pushes)) => ServerMessage::Joined { membership, pushes },
                    Err(e) => ServerMessage::Error(e),
                };
                drop(a);
                self.touch();
                self.register(caller);
                // Its boards come whole (it may have missed changes).
                self.scenes().forget(&peer);
                self.knowledge().forget(&peer);
                self.notes().forget(&peer);
                self.commlink().forget(&peer);
                if self.authority().role(&peer) == Some(Role::Gm) && self.commlink().gm_here(true, now_ms()) {
                    notify.extend(self.online());
                }
                // What else it was not sent (rolls, chat, the GM's view)
                // follows as pushes.
                notify.push(peer);
                (Some(reply), notify)
            }
            ClientMessage::Submit(batch) => {
                // (Names and Matrix icons show on everyone's commlinks.)
                let known = batch.ops.iter().any(|o| matches!(&o.env.cmd, chummer_core::command::Command::SetMatrixIcon { .. }) || matches!(&o.env.cmd, chummer_core::command::Command::SetField { key, .. } if key == "alias" || key == "name"));
                let r = self.authority().submit(&self.engine, peer, batch);
                self.touch();
                match r {
                    Ok(s) => (Some(ServerMessage::Ack(s.ack)), if known { self.online() } else { s.notify }),
                    Err(e) => (Some(ServerMessage::Error(e)), Vec::new()),
                }
            }
            ClientMessage::Commlink(ops) => {
                let mut a = self.authority();
                if a.role(&peer).is_none() {
                    return (Some(ServerMessage::Denied(DenyReason::NotInvited)), Vec::new());
                }
                let v = comm_viewer(&a, &peer);
                let mut camp = HubCamp { a: &mut a, engine: &self.engine, by: peer, notify: Vec::new() };
                let mut st = self.commlink();
                let (answer, changed) = st.apply(peer, &v, ops, &mut camp, now_ms());
                let reply = crate::commlink::CommReply { acked: answer.acked, refused: answer.refused, ..st.outgoing(peer, &v, &camp) };
                drop(st);
                let mut notify = std::mem::take(&mut camp.notify);
                drop(a);
                if changed {
                    self.touch();
                    notify.extend(self.online());
                }
                (Some(ServerMessage::Commlink(reply)), notify)
            }
            ClientMessage::Resync(req) => {
                let jobs = self.authority().push_snapshot_work(&peer, Some(&req.character), None, true);
                self.warm(jobs);
                match self.authority().resync(peer, &req) {
                    Ok(p) => (Some(ServerMessage::Push(p)), Vec::new()),
                    Err(e) => (Some(ServerMessage::Error(e)), Vec::new()),
                }
            }
            ClientMessage::Rolls(reports) => {
                let r = self.authority().submit_rolls(peer, reports);
                self.touch();
                match r {
                    Ok((taken, notify)) => (Some(ServerMessage::RollsTaken(taken)), notify),
                    Err(e) => (Some(ServerMessage::Error(e)), Vec::new()),
                }
            }
            ClientMessage::Chat(post) => {
                let mut a = self.authority();
                match a.post_chat(peer, post, now_ms()) {
                    Ok((_, notify)) => {
                        let lines = a.chat_for(&peer);
                        drop(a);
                        self.touch();
                        (Some(ServerMessage::Chat(lines)), notify)
                    }
                    Err(e) => (Some(ServerMessage::Error(e)), Vec::new()),
                }
            }
            ClientMessage::History { character, before, limit } => (Some(self.history_page(&peer, &character, before, limit)), Vec::new()),
            ClientMessage::Admin(req) => self.admin(caller, req),
            ClientMessage::Scenes(ops) => {
                let (role, secrets, attacks) = {
                    let a = self.authority();
                    let Some(role) = a.role(&peer) else { return (Some(ServerMessage::Denied(DenyReason::NotInvited)), Vec::new()) };
                    // Attacks that name something hidden.
                    let attacks: Vec<_> = ops.iter().filter_map(|op| op.attack().map(|(s, x)| (op.op, s, x.id, a.named_in(x)))).filter(|x| !x.3.is_empty()).collect();
                    (role, a.hidden_from(&peer), attacks)
                };
                let mut st = self.scenes();
                let new: Vec<_> = attacks.into_iter().filter(|(_, s, x, _)| !st.has_attack(s, *x)).collect();
                let (acked, refused, changed) = st.apply(peer, role, ops);
                let blank: Vec<CharacterId> = new.into_iter().filter(|(op, ..)| acked.contains(op)).flat_map(|(_, s, _, of)| of.into_iter().filter(|(_, p)| st.sees(p, Role::Player, &s)).map(|(c, _)| c).collect::<Vec<_>>()).collect();
                let updates = st.outgoing_but(peer, role, &secrets);
                drop(st);
                if !blank.is_empty() {
                    self.authority().tell_withheld(&blank, true, now_ms());
                }
                let notify = if changed { self.online() } else { Vec::new() };
                (Some(ServerMessage::Scenes(ScenesReply { updates, acked, refused })), notify)
            }
            ClientMessage::Notes(ops) => {
                let a = self.authority();
                let Some(role) = a.role(&peer) else { return (Some(ServerMessage::Denied(DenyReason::NotInvited)), Vec::new()) };
                let name = crate::feed::member_label(&a.member_infos(), &peer).0;
                drop(a);
                let mut st = self.notes();
                let (mut reply, changed) = st.apply(peer, role, &name, ops);
                let views = st.outgoing(peer, role);
                drop(st);
                reply.pages = views.pages;
                reply.gone = views.gone;
                reply.ai = views.ai;
                reply.ai_gone = views.ai_gone;
                reply.full = views.full;
                reply.folders = views.folders;
                let notify = if changed { self.online() } else { Vec::new() };
                (Some(ServerMessage::Notes(reply)), notify)
            }
            ClientMessage::Ping(mut p) => {
                let a = self.authority();
                let Some(role) = a.role(&peer) else { return (Some(ServerMessage::Denied(DenyReason::NotInvited)), Vec::new()) };
                let roles: BTreeMap<EndpointId, Role> = a.members().iter().map(|(id, m)| (*id, m.role)).collect();
                p.who = crate::feed::member_label(&a.member_infos(), &peer).0;
                drop(a);
                if !self.scenes().may_ping(&peer, role, &p) {
                    return (Some(ServerMessage::Error("you cannot ping that".into())), Vec::new());
                }
                // Straight to the others who see the scene: not kept.
                let payload = msg::encode(&ServerMessage::Ping(p.clone()));
                let sessions: Vec<(EndpointId, Vec<Outbox>)> = self.sessions.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(d, _)| **d != peer).map(|(d, l)| (*d, l.iter().map(|(_, o)| o.clone()).collect())).collect();
                let st = self.scenes();
                for (d, outs) in sessions {
                    if roles.get(&d).is_some_and(|r| st.sees(&d, *r, &p.scene)) {
                        for o in outs {
                            let _ = o.send(Frame::Push { campaign: self.id, payload: payload.clone() });
                        }
                    }
                }
                (Some(ServerMessage::Admin(AdminReply::Done)), Vec::new())
            }
            ClientMessage::Knowledge { id, req } => {
                if self.authority().role(&peer) != Some(Role::Gm) {
                    return (Some(ServerMessage::Error("only the GM shares a knowledge base".into())), Vec::new());
                }
                let mut k = self.knowledge();
                match k.apply(id, req, |b| self.has_blob(b)) {
                    Ok(changed) => {
                        let state = k.state().clone();
                        drop(k);
                        let notify = if changed { self.online() } else { Vec::new() };
                        (Some(ServerMessage::Knowledge(state)), notify)
                    }
                    Err(e) => (Some(ServerMessage::Error(e)), Vec::new()),
                }
            }
            ClientMessage::BlobToken => {
                let token: String = chummer_net::keys::random32().iter().map(|b| format!("{b:02x}")).collect();
                let expires = now_secs() + BLOB_TOKEN_SECS;
                let mut t = self.blob_tokens.lock().unwrap_or_else(|e| e.into_inner());
                let now = now_secs();
                t.retain(|_, (_, exp)| *exp > now);
                t.insert(token.clone(), (peer, expires));
                (Some(ServerMessage::BlobToken { token, expires }), Vec::new())
            }
        }
    }

    pub fn knowledge(&self) -> Guard<'_, KnowledgeStore> {
        lockwatch::lock(&self.knowledge, "knowledge")
    }

    pub fn commlink(&self) -> Guard<'_, crate::commlink::CommStore> {
        lockwatch::lock(&self.commlink, "commlink")
    }

    /// What `peer` was not sent of the commlinks.
    fn comm_outgoing(&self, peer: EndpointId) -> crate::commlink::CommReply {
        let mut a = self.authority();
        if a.role(&peer).is_none() {
            return Default::default();
        }
        let v = comm_viewer(&a, &peer);
        let camp = HubCamp { a: &mut a, engine: &self.engine, by: peer, notify: Vec::new() };
        self.commlink().outgoing(peer, &v, &camp)
    }

    pub fn notes(&self) -> Guard<'_, crate::notes::NoteStore> {
        lockwatch::lock(&self.notes, "notes")
    }

    /// Lets the GM make AI keys (the server serves AI assistants).
    pub fn allow_ai(&self, keys: Arc<crate::mcp::AiKeys>) {
        let _ = self.ai.set(keys);
    }

    /// A change to the notes vault by the AI assistant (key `key`,
    /// labelled `label`), as the GM's: the members connected are sent
    /// their views. See [`crate::notes::NoteStore::apply_ai`].
    pub fn ai_change(&self, key: &str, label: &str, change: crate::notes::NoteChange) -> Result<(Option<chummer_core::campaign::PageId>, bool), String> {
        let r = self.notes().apply_ai(key, label, change)?;
        self.touch();
        let all = self.online();
        self.sweep(&all);
        Ok(r)
    }

    /// An AI key's "last used" changed: the GM's devices are told.
    pub fn ai_keys_changed(&self) {
        self.authority().gm_changed();
        let gms = self.gm_devices();
        self.sweep(&gms);
    }

    pub fn scenes(&self) -> Guard<'_, SceneStore> {
        lockwatch::lock(&self.scenes, "scenes")
    }

    /// The member a picture-route token belongs to, and their role.
    fn token_member(&self, token: &str) -> Option<(EndpointId, Role)> {
        let (peer, exp) = *self.blob_tokens.lock().unwrap_or_else(|e| e.into_inner()).get(token)?;
        if exp <= now_secs() {
            return None;
        }
        let role = self.authority().role(&peer)?;
        Some((peer, role))
    }

    /// A picture, for the holder of `token`: the GM any, a player those
    /// shown in the boards, notes, commlinks and sheets they see.
    pub fn blob_get(&self, token: &str, id: &chummer_core::blob::BlobId) -> Result<Vec<u8>, BlobRefusal> {
        let (peer, role) = self.token_member(token).ok_or(BlobRefusal::Unauthorized)?;
        if role != Role::Gm && !self.scenes().may_fetch(&peer, role, id) && !self.knowledge().may_fetch(&peer, id) && !self.notes().may_fetch(&peer, role, id) && !self.comm_may_fetch(&peer, id) && !self.sheet_may_fetch(&peer, id) {
            return Err(BlobRefusal::NotFound);
        }
        self.media.get(&self.id, id).ok().flatten().ok_or(BlobRefusal::NotFound)
    }

    fn comm_may_fetch(&self, peer: &EndpointId, id: &chummer_core::blob::BlobId) -> bool {
        let mut a = self.authority();
        let v = comm_viewer(&a, peer);
        let camp = HubCamp { a: &mut a, engine: &self.engine, by: *peer, notify: Vec::new() };
        self.commlink().may_fetch(&v, id, &camp)
    }

    /// A picture on a character `peer` sees.
    fn sheet_may_fetch(&self, peer: &EndpointId, id: &chummer_core::blob::BlobId) -> bool {
        let a = self.authority();
        let found = a.characters().filter(|c| a.can_see(peer, c)).filter_map(|c| a.character(c)).any(|ch| chummer_core::pictures::refs(&ch.doc).iter().any(|p| p.id == *id));
        found
    }

    /// Whether the campaign has blob `id`.
    pub fn has_blob(&self, id: &chummer_core::blob::BlobId) -> bool {
        self.blob_index.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id)
    }

    /// The campaign's blobs and their sizes.
    pub fn blob_list(&self) -> Vec<(chummer_core::blob::BlobId, u64)> {
        self.blob_index.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, v)| (k.clone(), *v)).collect()
    }

    /// A blob's bytes (an export).
    pub fn blob_bytes(&self, id: &chummer_core::blob::BlobId) -> std::io::Result<Option<Vec<u8>>> {
        self.media.get(&self.id, id)
    }

    /// Store a picture a member uploads.
    pub fn blob_put(&self, token: &str, bytes: &[u8]) -> Result<chummer_core::blob::BlobId, BlobRefusal> {
        self.token_member(token).ok_or(BlobRefusal::Unauthorized)?;
        if bytes.len() > chummer_core::blob::MAX_BLOB {
            return Err(BlobRefusal::TooLarge);
        }
        let id = chummer_core::blob::BlobId::of(bytes);
        if self.has_blob(&id) {
            return Ok(id);
        }
        let used: u64 = self.blob_index.lock().unwrap_or_else(|e| e.into_inner()).values().sum();
        if used + bytes.len() as u64 > BLOB_QUOTA {
            return Err(BlobRefusal::TooLarge);
        }
        if let Err(e) = self.media.put(&self.id, &id, bytes) {
            tracing::warn!("{}: a picture could not be kept: {e}", self.id);
            return Err(BlobRefusal::Failed);
        }
        self.blob_index.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), bytes.len() as u64);
        Ok(id)
    }

    fn history_page(&self, peer: &EndpointId, id: &CharacterId, before: Option<u64>, limit: u32) -> ServerMessage {
        let members = {
            let a = self.authority();
            if !a.can_see(peer, id) {
                return ServerMessage::Error(format!("character {id} is not yours"));
            }
            a.members().iter().map(|(p, m)| (*p, m.name.clone())).collect::<BTreeMap<_, _>>()
        };
        let all = self.history.entries(id);
        // (A player hears nothing of what is hidden from them.)
        let a = self.authority();
        let tell = |version: u64, text: &str| a.may_tell(peer, id, version, text);
        let limit = limit.clamp(1, 500) as usize;
        let mut entries: Vec<HistoryEntry> = all
            .iter()
            .rev()
            .filter(|e| before.is_none_or(|b| e.version < b))
            .filter(|e| tell(e.version, &crate::feed::text(&e.env, &e.description)))
            .take(limit + 1)
            .map(|e| HistoryEntry { version: e.version, at: e.env.at, author: e.author, author_name: members.get(&e.author).cloned().filter(|n| !n.is_empty()).unwrap_or_else(|| crate::feed::short_name(&e.author)), text: crate::feed::text(&e.env, &e.description) })
            .collect();
        let more = entries.len() > limit;
        entries.truncate(limit);
        ServerMessage::History(HistoryPage { character: id.clone(), entries, more })
    }

    /// How `id` was at `version`: from the log window, else the history.
    fn state_at(&self, id: &CharacterId, version: u64) -> Result<Character, String> {
        if let Some(ch) = self.authority().state_at(&self.engine, id, version) {
            return Ok(ch);
        }
        let scope = self.authority().presets_scope();
        self.history.state_at(&self.engine, id, version, Some(&scope))
    }

    /// The changes the history has that say where items went, for going
    /// back: of `id` after `since` (`None`: the log window has them all),
    /// and, when something of `id`'s was taken, of the others.
    fn transfers(&self, id: &CharacterId, since: Option<u64>) -> Vec<(CharacterId, msg::Entry)> {
        let (others, base, mut taken) = {
            let a = self.authority();
            let others: Vec<CharacterId> = a.characters().filter(|i| *i != id).cloned().collect();
            (others, a.window_base(id).unwrap_or(0), a.log(id).iter().any(|e| matches!(e.env.cmd, command::Command::TakeItem { .. })))
        };
        let mut out = Vec::new();
        if let Some(v) = since.filter(|v| *v < base) {
            out.extend(self.history.entries(id).into_iter().filter(|e| e.version > v && matches!(e.env.cmd, command::Command::ReceiveItem { .. } | command::Command::TakeItem { .. } | command::Command::SetHidden { .. })).map(|e| (id.clone(), e)));
            taken |= out.iter().any(|(_, e)| matches!(e.env.cmd, command::Command::TakeItem { .. }));
        }
        if taken {
            for i in others {
                out.extend(self.history.entries(&i).into_iter().filter(|e| matches!(e.env.cmd, command::Command::ReceiveItem { .. })).map(|e| (i.clone(), e)));
            }
        }
        out
    }

    fn admin(&self, caller: &Caller, req: AdminRequest) -> (Option<ServerMessage>, Vec<EndpointId>) {
        let peer = caller.device;
        let role = self.authority().role(&peer);
        let owner_of = |id: &CharacterId| self.authority().owner(id) == Some(peer);
        // Players may undo their own characters' changes, bring a
        // character of their own into the campaign, and take theirs out.
        let own_new = (matches!(&req, AdminRequest::AddCharacter { owner: Some(o), .. } if *o == peer) || matches!(req, AdminRequest::SetPresets(_))) && role.is_some();
        let gm = role == Some(Role::Gm);
        let gm_only = !matches!(&req, AdminRequest::Restore { id, .. } | AdminRequest::Revert { id, .. } | AdminRequest::RemoveCharacter(id) if owner_of(id)) && !matches!(req, AdminRequest::State) && !own_new;
        if gm_only && role != Some(Role::Gm) {
            return (Some(ServerMessage::Error("only the GM may do that".into())), Vec::new());
        }
        let everyone = || self.online();
        let r: Result<(AdminReply, Vec<EndpointId>), String> = (|| {
            let mut a = self.authority();
            Ok(match req {
                AdminRequest::CreateInvite { label, assign, expires } => {
                    let i = a.create_invite(Role::Player, &label, assign, expires, now_secs()).clone();
                    (AdminReply::Invite { id: i.id, member: i.secret }, Vec::new())
                }
                AdminRequest::RevokeInvite(id) => {
                    let node = a.revoke_invite(&id, now_secs())?;
                    drop(a);
                    if let Some(n) = node {
                        self.hang_up(&n, DenyReason::Revoked);
                    }
                    (AdminReply::Done, Vec::new())
                }
                AdminRequest::ReissueInvite { id, expires } => {
                    let node = a.reissue_invite(&id, expires, now_secs())?;
                    let member = a.invite(&id).map(|i| i.secret.clone()).ok_or("no such invite")?;
                    drop(a);
                    if let Some(n) = node {
                        self.hang_up(&n, DenyReason::Superseded);
                    }
                    (AdminReply::Invite { id, member }, Vec::new())
                }
                AdminRequest::RemoveInvite(id) => {
                    let node = a.remove_invite(&id);
                    drop(a);
                    if let Some(n) = node {
                        self.hang_up(&n, DenyReason::Revoked);
                    }
                    (AdminReply::Done, everyone())
                }
                AdminRequest::RemoveMember(device) => {
                    if device == peer {
                        return Err("you cannot remove yourself".into());
                    }
                    if !a.remove_member(&device) {
                        return Err("no such member".into());
                    }
                    drop(a);
                    self.hang_up(&device, DenyReason::Revoked);
                    (AdminReply::Done, everyone())
                }
                AdminRequest::AddCharacter { id, owner, snapshot } => {
                    if owner.is_some_and(|o| a.role(&o).is_none()) {
                        return Err("the owner is not a member of the campaign".into());
                    }
                    if a.version(&id).is_some() {
                        return Err(format!("{ALREADY} ({id})"));
                    }
                    let ch = command::restore(&snapshot).map_err(|e| format!("the character could not be read: {e}"))?;
                    let mut notify = a.add_character(&self.engine, id.clone(), owner, ch).map_err(|e| e.to_string())?;
                    // Required campaign rules apply to every character
                    // brought in (a logged switch, as the GM's would be).
                    if let Some(r) = a.rules().filter(|r| r.required).cloned() {
                        if a.character(&id).is_some_and(|c| c.field("settings") != r.preset) {
                            match self.switch_settings(&mut a, &id, &r.preset, peer) {
                                Ok(n) => notify.extend(n),
                                Err(e) => {
                                    a.remove_character(&id);
                                    return Err(format!("this campaign's characters use the GM's settings, and this one cannot switch to them: {e}"));
                                }
                            }
                        }
                    }
                    if let Some((v, b)) = a.current_snapshot(&id) {
                        drop(a);
                        if let Err(e) = self.history.snapshot(&id, v, &b) {
                            tracing::warn!("{}: could not keep {id}'s first snapshot: {e}", self.id);
                        }
                        self.snapshotted.lock().unwrap_or_else(|e| e.into_inner()).insert(id, v);
                    }
                    (AdminReply::Done, notify)
                }
                AdminRequest::RemoveCharacter(id) => {
                    let before = a.interested(&id);
                    a.remove_character(&id).ok_or("no such character")?;
                    drop(a);
                    self.history.retire(&id);
                    (AdminReply::Done, before)
                }
                AdminRequest::SetOwner { id, owner } => {
                    if owner.is_some_and(|o| a.role(&o).is_none()) {
                        return Err("the owner is not a member of the campaign".into());
                    }
                    let before = a.interested(&id);
                    if !a.set_owner(&id, owner) {
                        return Err("no such character".into());
                    }
                    let mut n = a.interested(&id);
                    n.extend(before);
                    (AdminReply::Done, n)
                }
                AdminRequest::Revert { id, version } => {
                    drop(a);
                    let past = self.transfers(&id, None);
                    let r = self.authority().revert_by(&self.engine, &id, version, peer, &past)?;
                    (AdminReply::Reverted { version: r.applied.accepted.version, dropped: r.dropped, stayed: r.stayed }, r.applied.notify)
                }
                AdminRequest::Restore { id, version } => {
                    drop(a);
                    let state = self.state_at(&id, version).map_err(|e| if gm { e } else { "the character can't go back to that version".into() })?;
                    let past = self.transfers(&id, Some(version));
                    let r = self.authority().restore_to(&self.engine, &id, version, &state, peer, &past)?;
                    (AdminReply::Reverted { version: r.applied.accepted.version, dropped: r.dropped, stayed: r.stayed }, r.applied.notify)
                }
                AdminRequest::SetRollSettings(s) => {
                    a.set_roll_settings(s);
                    (AdminReply::Done, Vec::new())
                }
                AdminRequest::SetName(n) => {
                    a.set_name(n.trim());
                    (AdminReply::Done, everyone())
                }
                AdminRequest::SetPresets(presets) => {
                    // A player's (with the character they bring) only adds.
                    let added = a.add_rulesets(&presets, !gm)?;
                    drop(a);
                    if added {
                        self.install_rulesets();
                        self.save_soon.store(true, Ordering::Release);
                    }
                    (AdminReply::Done, everyone())
                }
                AdminRequest::PutRuleset { key, xml, base } => {
                    let changed = a.put_ruleset(&key, &xml, base)?;
                    drop(a);
                    if changed {
                        self.install_rulesets();
                        self.save_soon.store(true, Ordering::Release);
                    }
                    (AdminReply::Done, everyone())
                }
                AdminRequest::State => (AdminReply::Done, Vec::new()),
                AdminRequest::SetLearning { member, on } => {
                    if !a.set_learning(&member, on) {
                        return Err("no such member".into());
                    }
                    drop(a);
                    self.save_soon.store(true, Ordering::Release);
                    (AdminReply::Done, everyone())
                }
                AdminRequest::CampaignDoc => {
                    let (version, doc) = a.campaign_doc();
                    (AdminReply::CampaignDoc { version, doc: Some(doc.to_vec()) }, Vec::new())
                }
                AdminRequest::PutCampaignDoc { base, doc } => {
                    if doc.len() > msg::CAMPAIGN_DOC_MAX {
                        return Err(format!("the campaign is too large to keep ({} MB)", doc.len() >> 20));
                    }
                    match a.put_campaign_doc(base, doc) {
                        Ok(version) => {
                            // (Not sent back to the device that wrote it.)
                            a.mark_campaign_doc_sent(peer, version);
                            drop(a);
                            self.save_soon.store(true, Ordering::Release);
                            // The GM's other devices are sent it.
                            (AdminReply::CampaignDoc { version, doc: None }, self.gm_devices())
                        }
                        Err(_) => {
                            let (version, doc) = a.campaign_doc();
                            (AdminReply::CampaignDocStale { version, doc: doc.to_vec() }, Vec::new())
                        }
                    }
                }
                AdminRequest::CreateAiKey { label } => {
                    drop(a);
                    let keys = self.ai.get().ok_or(NO_AI)?;
                    let (id, secret) = keys.create(self.id, &label)?;
                    tracing::info!("{}: AI key {id} made by {}", self.id, peer.fmt_short());
                    (AdminReply::AiKey { id, secret: msg::AiSecret(secret) }, Vec::new())
                }
                AdminRequest::RevokeAiKey(id) => {
                    drop(a);
                    self.ai.get().ok_or(NO_AI)?.revoke(self.id, &id)?;
                    tracing::info!("{}: AI key {id} revoked by {}", self.id, peer.fmt_short());
                    (AdminReply::Done, Vec::new())
                }
                AdminRequest::MoveItem { from, to, guid, hidden } => {
                    let notify = a.move_item(&self.engine, &from, &to, &guid, hidden, peer)?;
                    drop(a);
                    self.save_soon.store(true, Ordering::Release);
                    (AdminReply::Done, notify)
                }
                AdminRequest::SetRules(rules) => {
                    if let Some(r) = rules.as_ref().filter(|r| !r.preset.trim().is_empty() && !a.knows_preset(&r.preset)) {
                        return Err(format!("the campaign has no settings {}: send them first", r.preset));
                    }
                    let key = rules.as_ref().map(|r| r.preset.clone()).unwrap_or_default();
                    let mut notify = everyone();
                    let mut unswitched = Vec::new();
                    for id in a.set_rules(rules) {
                        match self.switch_settings(&mut a, &id, &key, peer) {
                            Ok(n) => notify.extend(n),
                            Err(e) => unswitched.push(format!("{}: {e}", a.character_name(&id).unwrap_or(id.0.as_str()))),
                        }
                    }
                    self.save_soon.store(true, Ordering::Release);
                    (AdminReply::Rules { unswitched }, notify)
                }
            })
        })();
        self.authority().gm_changed();
        self.touch();
        match r {
            Ok((reply, notify)) => (Some(ServerMessage::Admin(reply)), notify),
            Err(e) => (Some(ServerMessage::Error(e)), Vec::new()),
        }
    }

    /// Switches character `id` to preset `key` (a logged change by `by`).
    fn switch_settings(&self, a: &mut Authority, id: &CharacterId, key: &str, by: EndpointId) -> Result<Vec<EndpointId>, String> {
        let env = chummer_core::command::Envelope::new(chummer_core::command::Command::SwitchSettings { key: key.to_owned() }, now_secs(), now_secs() as i64 * 1000, "");
        a.apply_envelope_by(&self.engine, id, env, by).map(|l| l.notify).map_err(|r| r.reason)
    }
}

/// The refusal of AI keys by a server that does not serve AI assistants.
pub const NO_AI: &str = "AI access needs the campaign on an authority server: put it online first";

/// Checks a campaign folder's name.
pub fn campaign_dir(root: &Path, id: &CampaignId) -> PathBuf {
    root.join(id.to_string())
}

/// What [`wire::Frame::Reply`] carries for a campaign request.
pub fn reply_body(bytes: Vec<u8>) -> wire::ReplyBody {
    wire::ReplyBody::Campaign(bytes)
}

/// Who `peer` is to the commlinks: the GM, or a player and their
/// characters.
fn comm_viewer(a: &Authority, peer: &EndpointId) -> crate::commlink::Viewer {
    crate::commlink::Viewer { gm: a.role(peer) == Some(Role::Gm), mine: a.characters().filter(|c| a.owner(c) == Some(*peer)).cloned().collect() }
}

/// The campaign as the commlinks need it: its characters, the ledgers.
struct HubCamp<'a> {
    a: &'a mut Authority,
    engine: &'a Engine,
    /// Who does what is done (a transfer's author).
    by: EndpointId,
    /// Members to tell (characters changed).
    notify: Vec<EndpointId>,
}

impl HubCamp<'_> {
    /// A fresh seed for a command's envelope.
    fn seq(&self) -> u64 {
        static N: AtomicU64 = AtomicU64::new(0);
        (now_ms() as u64) << 8 | (N.fetch_add(1, Ordering::Relaxed) & 0xff)
    }
}

impl crate::commlink::Campaign for HubCamp<'_> {
    fn pcs(&self) -> Vec<CharacterId> {
        self.a.characters().filter(|c| self.a.owner(c).is_some()).cloned().collect()
    }

    fn characters(&self) -> Vec<CharacterId> {
        self.a.characters().filter(|c| c.0 != crate::msg::STASH).cloned().collect()
    }

    fn nuyen(&self, c: &CharacterId) -> Option<f64> {
        self.a.character(c).map(|ch| ch.nuyen)
    }

    fn name(&self, c: &CharacterId) -> String {
        self.a.character(c).map(|ch| ch.display_name()).unwrap_or_else(|| c.to_string())
    }

    fn icon(&self, c: &CharacterId) -> Option<Option<chummer_core::blob::BlobRef>> {
        let doc = &self.a.character(c)?.doc;
        chummer_core::pictures::has_matrix_icon_entry(doc).then(|| chummer_core::pictures::matrix_icon(doc))
    }

    fn ledger(&mut self, c: &CharacterId, gain: bool, amount: u64, reason: &str) -> Result<(), String> {
        use chummer_core::command::{Command, Envelope};
        let cmd = Command::ManualExpense { karma: false, gain, expense: chummer_core::career::ManualExpense { amount: amount as f64, reason: reason.to_owned(), ..Default::default() } };
        let now = now_ms();
        let l = self.a.apply_envelope_by(self.engine, c, Envelope::new(cmd, self.seq(), now, ""), self.by).map_err(|r| r.reason)?;
        self.notify.extend(l.notify);
        Ok(())
    }

    fn can_book(&self, c: &CharacterId) -> bool {
        self.a.character(c).is_some()
    }

    fn game_date(&self, c: &CharacterId) -> Option<String> {
        self.a.character(c).and_then(|ch| chummer_core::calendar::weeks(ch).last().map(|w| w.label()))
    }
}
