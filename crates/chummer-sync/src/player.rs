//! A member's connection to a campaign on an authority server:
//! [`PlayerSession`] keeps a [`Replica`] and talks to the server over one
//! WebSocket ([`chummer_net::client::Connection`]). GMs use it too: their
//! replica holds every character of the campaign.
//!
//! Usage: [`PlayerSession::new`], then [`PlayerSession::keep_synced`] (it
//! connects, sends the outbox, and connects again when the connection
//! drops). Edits go through [`PlayerSession::edit_now`]; they apply at
//! once to the local copy, are journaled, and are sent by a background
//! task. [`PlayerSession::events`] says what changed.
//!
//! Dice rolls and chat posts travel the way edits do, on paths of their
//! own: kept in the replica's outboxes (rolls journaled until a save has
//! them), sent when connected, and dropped only once the server named
//! them in its answer. The server logs each once by its id.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chummer_core::command::{Command, Rejected, Report};
use chummer_core::dice::RollRecord;
use chummer_core::engine::Engine;
use chummer_net::client::Connection;
use chummer_net::invite::{InviteLink, Role};
use chummer_net::wire::DenyReason;
use chummer_net::{NetError, SecretKey};
use tokio::sync::mpsc;

use crate::lockwatch::{self, Guard};
use crate::msg::{self, AdminReply, AdminRequest, CharacterId, ChatBody, ChatPost, ClientMessage, DecodeError, RollReport, ServerMessage, VersionNotice};
use crate::replica::{Event, Replica};

/// How a member reaches their campaign.
#[derive(Debug, Clone)]
pub struct PlayerConfig {
    /// Shown to the GM.
    pub name: String,
    /// The server, the campaign and the invite's member key.
    pub link: InviteLink,
    /// Where the replica is saved.
    pub path: Option<PathBuf>,
    /// TLS for `https://` servers.
    pub tls: Arc<rustls::ClientConfig>,
}

impl PlayerConfig {
    pub fn new(name: impl Into<String>, link: InviteLink) -> PlayerConfig {
        PlayerConfig { name: name.into(), link, path: None, tls: chummer_net::config::tls_config(&[]).expect("the web roots load") }
    }
}

/// What [`PlayerSession::sync`] managed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Connected to the server; the outboxes were sent.
    Online,
    /// The server could not be reached; edits stay queued.
    Offline,
}

struct Inner {
    secret: SecretKey,
    engine: Arc<Engine>,
    cfg: PlayerConfig,
    replica: Mutex<Replica>,
    conn: Mutex<Option<Arc<Connection>>>,
    role: Mutex<Option<Role>>,
    events: mpsc::UnboundedSender<Event>,
    /// Woken when there is something to send.
    flush: tokio::sync::Notify,
    /// Woken to sync now ([`PlayerSession::sync_soon`]).
    wake: tokio::sync::Notify,
    last_mode: Mutex<Option<SyncMode>>,
    last_error: Mutex<Option<String>>,
    closed: std::sync::atomic::AtomicBool,
    rt: Option<tokio::runtime::Handle>,
    save_queued: std::sync::atomic::AtomicBool,
    saving: Mutex<()>,
    outbox_log: Mutex<OutboxLog>,
    roll_log: Mutex<OutboxLog>,
    /// One sync at a time.
    syncing: tokio::sync::Mutex<()>,
    /// [`PlayerSession::sync_soon`] was asked: try even after a refusal.
    forced: std::sync::atomic::AtomicBool,
}

/// `<replica>.outbox`: every command made, appended as it is made, until
/// a save has it (and `<replica>.rolls` the same for rolls). Saves run in
/// the background, so without it an app that crashed right after an edit
/// lost the edit. Each record is a 4-byte big-endian length and postcard;
/// a torn last record is ignored.
#[derive(Debug, Default)]
struct OutboxLog {
    file: Option<std::fs::File>,
    max_seq: u64,
}

fn outbox_log_path(replica: &std::path::Path) -> PathBuf {
    let mut p = replica.as_os_str().to_owned();
    p.push(".outbox");
    PathBuf::from(p)
}

fn roll_log_path(replica: &std::path::Path) -> PathBuf {
    let mut p = replica.as_os_str().to_owned();
    p.push(".rolls");
    PathBuf::from(p)
}

fn read_outbox_log<T: for<'de> serde::Deserialize<'de>>(path: &std::path::Path) -> Vec<T> {
    let Ok(bytes) = std::fs::read(path) else { return Vec::new() };
    let mut out = Vec::new();
    let mut rest = &bytes[..];
    while rest.len() >= 4 {
        let (len, named) = crate::persist::split_len(u32::from_be_bytes([rest[0], rest[1], rest[2], rest[3]]));
        if rest.len() < 4 + len {
            break;
        }
        match crate::persist::decode_record(named, &rest[4..4 + len]) {
            Some(r) => out.push(r),
            None => break,
        }
        rest = &rest[4 + len..];
    }
    out
}

/// A member's session. Cheap to clone.
#[derive(Clone)]
pub struct PlayerSession {
    inner: Arc<Inner>,
    events: Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<Event>>>,
}

impl std::fmt::Debug for PlayerSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlayerSession").field("server", &self.inner.cfg.link.server).field("online", &self.is_online()).finish()
    }
}

impl PlayerSession {
    /// A session for the device `secret`. The replica is loaded from
    /// `cfg.path` when that file exists (with the edits and rolls its
    /// journals kept), else a new one is made. Make it inside a tokio
    /// runtime: it starts its send task there.
    pub fn new(secret: SecretKey, engine: Arc<Engine>, cfg: PlayerConfig) -> Result<PlayerSession, crate::persist::PersistError> {
        // A local copy this program cannot read (one saved before its
        // types changed) is set aside, not fatal: the server has the
        // campaign, and a fresh copy fetches it again. Changes not sent
        // yet in that copy are lost (the file stays, renamed).
        let loaded = match &cfg.path {
            Some(p) if p.exists() => match Replica::load(&engine, p) {
                Ok(r) => Some(r),
                Err(e @ (crate::persist::PersistError::Decode(_) | crate::persist::PersistError::Named(_) | crate::persist::PersistError::Version { .. } | crate::persist::PersistError::Magic(_) | crate::persist::PersistError::Character(_))) => {
                    let aside = p.with_extension("replica.unreadable");
                    tracing::warn!("{}: {e}; set aside as {} and fetched again from the server", p.display(), aside.display());
                    std::fs::rename(p, &aside)?;
                    None
                }
                Err(e) => return Err(e),
            },
            _ => None,
        };
        let replica = match (&cfg.path, loaded) {
            (Some(p), Some(mut r)) => {
                let log = outbox_log_path(p);
                let made = read_outbox_log(&log);
                if !made.is_empty() {
                    let n = r.recover_outbox(&engine, made);
                    if n > 0 {
                        tracing::info!("took back {n} change(s) made after the last save");
                    }
                    r.save(p)?;
                }
                let _ = std::fs::remove_file(&log);
                let log = roll_log_path(p);
                let rolled = read_outbox_log(&log);
                if !rolled.is_empty() {
                    let n = r.recover_rolls(rolled);
                    if n > 0 {
                        tracing::info!("took back {n} roll(s) made after the last save");
                    }
                    r.save(p)?;
                }
                let _ = std::fs::remove_file(&log);
                r
            }
            _ => Replica::new(),
        };
        Ok(PlayerSession::with_replica(secret, engine, cfg, replica))
    }

    pub fn with_replica(secret: SecretKey, engine: Arc<Engine>, cfg: PlayerConfig, replica: Replica) -> PlayerSession {
        let (tx, rx) = mpsc::unbounded_channel();
        let s = PlayerSession {
            inner: Arc::new(Inner {
                secret,
                engine,
                cfg,
                replica: Mutex::new(replica),
                conn: Mutex::new(None),
                role: Mutex::new(None),
                events: tx,
                flush: tokio::sync::Notify::new(),
                wake: tokio::sync::Notify::new(),
                last_mode: Mutex::new(None),
                last_error: Mutex::new(None),
                closed: std::sync::atomic::AtomicBool::new(false),
                rt: tokio::runtime::Handle::try_current().ok(),
                save_queued: std::sync::atomic::AtomicBool::new(false),
                saving: Mutex::new(()),
                outbox_log: Mutex::default(),
                roll_log: Mutex::default(),
                syncing: tokio::sync::Mutex::new(()),
                forced: std::sync::atomic::AtomicBool::new(false),
            }),
            events: Arc::new(tokio::sync::Mutex::new(rx)),
        };
        s.start_sender();
        s
    }

    fn from_weak(inner: &std::sync::Weak<Inner>, events: &std::sync::Weak<tokio::sync::Mutex<mpsc::UnboundedReceiver<Event>>>) -> Option<PlayerSession> {
        let s = PlayerSession { inner: inner.upgrade()?, events: events.upgrade()? };
        (!s.is_closed()).then_some(s)
    }

    /// The link this session joins with.
    pub fn link(&self) -> &InviteLink {
        &self.inner.cfg.link
    }

    pub fn name(&self) -> &str {
        &self.inner.cfg.name
    }

    /// How the last [`PlayerSession::sync`] went (`None` before the first).
    pub fn last_mode(&self) -> Option<SyncMode> {
        if self.is_online() {
            return Some(SyncMode::Online);
        }
        *self.inner.last_mode.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Why the last connection attempt failed (not a refusal: those are
    /// [`PlayerSession::denied`]).
    pub fn last_error(&self) -> Option<String> {
        self.inner.last_error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Ends [`PlayerSession::keep_synced`] and the send task, and hangs up.
    pub fn close(&self) {
        self.inner.closed.store(true, std::sync::atomic::Ordering::Release);
        self.inner.wake.notify_waiters();
        self.inner.flush.notify_waiters();
        self.disconnect();
    }

    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Asks [`PlayerSession::keep_synced`] to sync now.
    pub fn sync_soon(&self) {
        self.inner.forced.store(true, std::sync::atomic::Ordering::Release);
        self.inner.wake.notify_one();
    }

    /// Refused for a reason only the GM can change (revoked, claimed on
    /// another device...): [`PlayerSession::keep_synced`] stops dialing
    /// until [`PlayerSession::sync_soon`]. (Another app version is tried
    /// again: the server may have been updated.)
    fn refused_for_good(&self) -> bool {
        self.try_replica().is_some_and(|r| r.denied().is_some_and(|d| d.is_final() && !d.is_version()))
    }

    /// Syncs on start, then again whenever the connection is gone: after
    /// `every`, sooner after [`PlayerSession::sync_soon`]. Holds the
    /// session weakly, so dropping every other handle ends it too.
    pub async fn keep_synced(self, every: Duration) {
        let (inner, events) = (Arc::downgrade(&self.inner), Arc::downgrade(&self.events));
        drop(self);
        loop {
            let Some(s) = PlayerSession::from_weak(&inner, &events) else { return };
            let forced = s.inner.forced.swap(false, std::sync::atomic::Ordering::AcqRel);
            let mode = if s.refused_for_good() && !forced { SyncMode::Offline } else { s.sync().await };
            let conn = s.conn();
            let wake = s.inner.clone();
            drop(s);
            let wait = async {
                match (mode, conn) {
                    (SyncMode::Online, Some(c)) => c.closed().await,
                    _ => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                _ = wait => {
                    // Back soon, but not in a tight loop.
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                _ = tokio::time::sleep(every) => {}
                _ = wake.wake.notified() => {}
            }
        }
    }

    // ----- editing -----

    /// Applies `cmd` to the local copy at once and queues it; it is saved
    /// right after on a background thread, and sent by a background task
    /// when connected (else with the next sync).
    pub fn edit_now(&self, id: &CharacterId, cmd: Command) -> Result<Report, Rejected> {
        let report = self.edit_logged(id, cmd)?;
        self.save_soon();
        if report.changed {
            self.inner.flush.notify_one();
        }
        Ok(report)
    }

    /// As [`PlayerSession::edit_now`], waiting until it was sent (when
    /// connected).
    pub async fn edit(&self, id: &CharacterId, cmd: Command) -> Result<Report, Rejected> {
        let report = self.edit_logged(id, cmd)?;
        self.save_logged();
        if let Some(c) = self.conn() {
            if let Err(e) = self.flush_live(&c).await {
                tracing::info!("could not send the change, kept for later: {e}");
                self.drop_conn(&c);
            }
        }
        Ok(report)
    }

    fn edit_logged(&self, id: &CharacterId, cmd: Command) -> Result<Report, Rejected> {
        let (report, made) = {
            let mut r = self.replica();
            let report = r.edit(&self.inner.engine, id, cmd)?;
            let made = if report.changed { r.outbox(id).last().cloned() } else { None };
            (report, made)
        };
        if let (Some(p), Some(path)) = (made, &self.inner.cfg.path) {
            if let Err(e) = append_log(&self.inner.outbox_log, &outbox_log_path(path), &(id, &p), p.op.id.seq) {
                tracing::warn!("could not write the outbox journal (a crash before the next save would lose this change): {e}");
            }
        }
        Ok(report)
    }

    /// A roll for `id` (our character), sent as an edit would be.
    pub fn roll_now(&self, id: &CharacterId, roll: RollRecord) -> Result<RollReport, String> {
        let report = self.replica().roll(id, roll)?;
        self.after_roll(&report);
        Ok(report)
    }

    /// A roll for `character`, or (the GM) for someone named `who`;
    /// `private` shows it to the GM only; `request` is the GM's roll
    /// request it answers.
    pub fn roll_as(&self, character: Option<CharacterId>, who: Option<String>, roll: RollRecord, private: bool, request: Option<u64>) -> RollReport {
        self.roll_to(character, who, roll, private, Vec::new(), request)
    }

    /// [`Self::roll_as`], shown to members `to` only (and the GM).
    pub fn roll_to(&self, character: Option<CharacterId>, who: Option<String>, roll: RollRecord, private: bool, to: Vec<chummer_net::EndpointId>, request: Option<u64>) -> RollReport {
        let report = self.replica().roll_to(character, who, roll, private, to, request);
        self.after_roll(&report);
        report
    }

    fn after_roll(&self, report: &RollReport) {
        if let Some(path) = &self.inner.cfg.path {
            if let Err(e) = append_log(&self.inner.roll_log, &roll_log_path(path), report, report.id.seq) {
                tracing::warn!("could not write the roll journal (a crash before the next save would lose this roll): {e}");
            }
        }
        self.save_soon();
        self.inner.flush.notify_one();
    }

    /// Posts to the campaign chat (sent like an edit).
    pub fn post(&self, character: Option<CharacterId>, private: bool, body: ChatBody) -> ChatPost {
        self.post_to(character, private, Vec::new(), body)
    }

    /// Posts to members `to` only (and the GM); empty: as [`Self::post`].
    pub fn post_to(&self, character: Option<CharacterId>, private: bool, to: Vec<chummer_net::EndpointId>, body: ChatBody) -> ChatPost {
        let p = self.replica().post_to(character, private, to, body);
        self.save_soon();
        self.inner.flush.notify_one();
        p
    }

    /// Send the GM's knowledge base (or changes to it) to the server.
    pub fn share_knowledge(&self, req: crate::knowledge::KnowledgeRequest) {
        self.replica().queue_knowledge(req);
        self.inner.flush.notify_one();
    }

    /// Use the commlink (queued for the server, shown at once).
    pub fn edit_commlink<R>(&self, f: impl FnOnce(&mut crate::commlink::CommCopies) -> R) -> R {
        let r = f(self.replica().commlink_mut());
        self.save_soon();
        self.inner.flush.notify_one();
        r
    }

    /// Change the notes vault (queued for the server, shown at once).
    pub fn edit_notes<R>(&self, f: impl FnOnce(&mut crate::notes::NoteCopies) -> R) -> R {
        let r = f(self.replica().notes_mut());
        self.save_soon();
        self.inner.flush.notify_one();
        r
    }

    /// Change the boards (queued for the server, shown at once).
    pub fn edit_scenes<R>(&self, f: impl FnOnce(&mut crate::scenes::SceneCopies) -> R) -> R {
        let r = f(self.replica().scenes_mut());
        self.save_soon();
        self.inner.flush.notify_one();
        r
    }

    /// Ping a scene (or, the GM, pull the players' views): sent at once,
    /// never kept.
    pub fn ping(&self, p: crate::scenes::Ping) {
        let me = self.clone();
        self.spawn(async move {
            if let Some(c) = me.conn() {
                let _ = me.request(&c, &ClientMessage::Ping(p)).await;
            }
        });
    }

    /// The campaign's server.
    pub fn server(&self) -> &chummer_net::invite::ServerUrl {
        &self.inner.cfg.link.server
    }

    pub fn campaign_id(&self) -> chummer_net::invite::CampaignId {
        self.inner.cfg.link.campaign
    }

    /// TLS for the server (its own certificates included).
    pub fn tls(&self) -> Arc<rustls::ClientConfig> {
        self.inner.cfg.tls.clone()
    }

    /// A token for the server's picture routes, and when it expires.
    pub async fn blob_token(&self) -> Result<(String, u64), String> {
        let c = match self.conn() {
            Some(c) => c,
            None => {
                self.sync().await;
                self.conn().ok_or("could not reach the campaign's server")?
            }
        };
        match self.request(&c, &ClientMessage::BlobToken).await.map_err(|e| e.to_string())? {
            ServerMessage::BlobToken { token, expires } => Ok((token, expires)),
            ServerMessage::Error(e) => Err(e),
            other => {
                let _ = self.handle(other);
                Err("unexpected answer".into())
            }
        }
    }

    /// Runs `f` on the session's runtime.
    pub fn run<F: std::future::Future<Output = ()> + Send + 'static>(&self, f: F) {
        self.spawn(f);
    }

    /// Sends an admin request (or a player's restore of their own
    /// character); the answer comes as an [`Event::Admin`] or an
    /// [`Event::Error`].
    pub fn admin_now(&self, req: AdminRequest) {
        let me = self.clone();
        self.spawn(async move {
            let ev = match me.admin(req).await {
                Ok(r) => Event::Admin(r),
                Err(e) => Event::Error(e),
            };
            me.emit(vec![ev]);
        });
    }

    /// Sends admin requests one after the other in the background (each
    /// once the one before was answered), stopping at the first refused;
    /// the answers arrive as events, as [`PlayerSession::admin_now`]'s.
    pub fn admin_in_order(&self, reqs: Vec<AdminRequest>) {
        let me = self.clone();
        self.spawn(async move {
            for req in reqs {
                let ev = match me.admin(req).await {
                    Ok(r) => Event::Admin(r),
                    Err(e) => {
                        me.emit(vec![Event::Error(e)]);
                        return;
                    }
                };
                me.emit(vec![ev]);
            }
        });
    }

    /// Sends an admin request and waits for its answer.
    pub async fn admin(&self, req: AdminRequest) -> Result<AdminReply, String> {
        // Not connected right now (sessions connect when they sync):
        // connect first, rather than refuse.
        let c = match self.conn() {
            Some(c) => c,
            None => {
                self.sync().await;
                self.conn().ok_or("could not reach the campaign's server")?
            }
        };
        match self.request(&c, &ClientMessage::Admin(req)).await.map_err(|e| e.to_string())? {
            ServerMessage::Admin(r) => {
                // What it changed follows as pushes.
                Ok(r)
            }
            ServerMessage::Error(e) => Err(e),
            other => {
                let _ = self.handle(other);
                Err("unexpected answer".into())
            }
        }
    }

    /// Asks for a page of a character's history; it comes as an
    /// [`Event::History`].
    pub fn history_now(&self, character: CharacterId, before: Option<u64>, limit: u32) {
        let me = self.clone();
        self.spawn(async move {
            let Some(c) = me.conn() else {
                me.emit(vec![Event::Error("not connected to the campaign's server".into())]);
                return;
            };
            match me.request(&c, &ClientMessage::History { character, before, limit }).await {
                Ok(m) => {
                    let _ = me.handle(m);
                }
                Err(e) => me.emit(vec![Event::Error(e.to_string())]),
            }
        });
    }

    fn spawn<F: std::future::Future<Output = ()> + Send + 'static>(&self, f: F) {
        match &self.inner.rt {
            Some(rt) => {
                rt.spawn(f);
            }
            None => {
                tokio::spawn(f);
            }
        }
    }

    /// Takes the campaign's shared settings presets out of the engine and
    /// the local copy (the member leaves the campaign).
    pub fn forget_presets(&self) -> bool {
        let gone = self.replica().forget_presets(&self.inner.engine);
        self.save_soon();
        gone
    }

    /// Takes the refused commands out of the list (the member saw them).
    pub fn dismiss_refused(&self) -> Vec<crate::replica::Refused> {
        let r = self.replica().dismiss_refused();
        self.save_soon();
        r
    }

    fn start_sender(&self) {
        let Some(rt) = self.inner.rt.clone() else { return };
        let (inner, events) = (Arc::downgrade(&self.inner), Arc::downgrade(&self.events));
        rt.spawn(async move {
            loop {
                let Some(i) = inner.upgrade() else { return };
                let notified = async move { i.flush.notified().await };
                notified.await;
                let Some(s) = PlayerSession::from_weak(&inner, &events) else { return };
                if let Some(c) = s.conn() {
                    if let Err(e) = s.flush_live(&c).await {
                        tracing::info!("could not send, kept for later: {e}");
                        s.drop_conn(&c);
                    }
                }
            }
        });
    }

    /// The local copies, locked. Do not hold across an `.await`.
    pub fn replica(&self) -> Guard<'_, Replica> {
        lockwatch::lock(&self.inner.replica, "replica")
    }

    /// The local copies, when no other thread holds them (a UI thread
    /// polls with this so it never waits for a network task).
    pub fn try_replica(&self) -> Option<Guard<'_, Replica>> {
        lockwatch::try_lock(&self.inner.replica, "replica")
    }

    pub fn engine(&self) -> &Arc<Engine> {
        &self.inner.engine
    }

    pub fn is_online(&self) -> bool {
        self.conn().is_some_and(|c| !c.is_closed())
    }

    /// Our role in the campaign (known after the first join).
    pub fn role(&self) -> Option<Role> {
        let known = *self.inner.role.lock().unwrap_or_else(|e| e.into_inner());
        known.or_else(|| self.try_replica().and_then(|r| r.membership().map(|m| m.role)))
    }

    /// The name the GM gave our invite ("Anna"), once known.
    pub fn label(&self) -> Option<String> {
        self.try_replica().and_then(|r| r.membership().map(|m| m.label.clone())).filter(|l| !l.is_empty())
    }

    /// Why the server refused us, if it did (until a join works).
    pub fn denied(&self) -> Option<DenyReason> {
        self.try_replica().and_then(|r| r.denied().cloned())
    }

    /// What happened since the last call.
    pub fn events(&self) -> Vec<Event> {
        let mut out = Vec::new();
        if let Ok(mut rx) = self.events.try_lock() {
            while let Ok(e) = rx.try_recv() {
                out.push(e);
            }
        }
        out
    }

    /// Waits for the next event.
    pub async fn next_event(&self) -> Option<Event> {
        self.events.lock().await.recv().await
    }

    /// Saves the replica (when the session has a path). The snapshots
    /// (slow) are made without holding the replica's lock.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = &self.inner.cfg.path else { return Ok(()) };
        let _one = self.inner.saving.lock().unwrap_or_else(|e| e.into_inner());
        let work = self.replica().snapshot_work();
        if !work.is_empty() {
            let made = work.into_iter().map(|(id, at, ch)| (id, at, chummer_core::command::snapshot(&ch))).collect();
            self.replica().put_snapshots(made);
        }
        // Taken under the lock (quick), encoded and written outside it.
        let (copy, seq, roll_seq) = {
            let r = self.replica();
            (r.save_copy(), r.last_seq(), r.last_roll_seq())
        };
        let bytes = copy.encode();
        crate::persist::write_atomic(p, &bytes)?;
        trim_log(&self.inner.outbox_log, &outbox_log_path(p), seq);
        trim_log(&self.inner.roll_log, &roll_log_path(p), roll_seq);
        Ok(())
    }

    /// [`PlayerSession::save`] on a blocking thread (a UI thread must not
    /// wait for the disk); saves asked for while one waits are one save.
    fn save_soon(&self) {
        let Some(rt) = self.inner.rt.clone() else { return self.save_logged() };
        if self.inner.save_queued.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        let me = self.clone();
        rt.spawn_blocking(move || {
            me.inner.save_queued.store(false, std::sync::atomic::Ordering::Release);
            me.save_logged();
        });
    }

    fn save_logged(&self) {
        if let Err(e) = self.save() {
            tracing::warn!("could not save the campaign copy: {e}");
        }
    }

    fn emit(&self, events: Vec<Event>) {
        for e in events {
            let _ = self.inner.events.send(e);
        }
    }

    /// Keeps a refusal and tells the UI once (again only when it changes).
    fn note_denied(&self, reason: DenyReason) {
        let changed = self.replica().denied() != Some(&reason);
        if changed {
            tracing::info!("{reason}");
            self.replica().set_denied(Some(reason.clone()));
            self.save_logged();
            self.emit(vec![Event::Denied(reason)]);
        }
    }

    /// Sends `msg` and reads the answer. An answer in another sync format
    /// (the server's [`VersionNotice`]) is kept as a version refusal.
    async fn request(&self, conn: &Connection, msg: &ClientMessage) -> Result<ServerMessage, NetError> {
        let bytes = conn.campaign(self.inner.cfg.link.campaign, msg::encode(msg)).await?;
        match msg::decode(&bytes) {
            Ok(ServerMessage::Denied(d)) => {
                self.note_denied(d.clone());
                Err(NetError::Denied(d))
            }
            Ok(m) => Ok(m),
            Err(DecodeError::Version(v)) => {
                let reason = VersionNotice::decode(&bytes).map(|n| n.refusal()).unwrap_or_else(|| msg::version_gap(v as u32, ""));
                self.note_denied(reason.clone());
                Err(NetError::Denied(reason))
            }
            Err(e) => Err(NetError::Protocol(e.to_string())),
        }
    }

    /// Handles a message, saves, then tells the UI (so an event means the
    /// change is on disk). Returns the resyncs it asks for.
    fn handle(&self, msg: ServerMessage) -> Vec<crate::msg::ResyncRequest> {
        let events = self.replica().handle(&self.inner.engine, msg);
        let resync = events.iter().filter_map(|e| if let Event::NeedResync(r) = e { Some(r.clone()) } else { None }).collect();
        self.save_soon();
        self.emit(events);
        resync
    }

    fn conn(&self) -> Option<Arc<Connection>> {
        self.inner.conn.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|c| !c.is_closed())
    }

    fn drop_conn(&self, c: &Arc<Connection>) {
        let mut cur = self.inner.conn.lock().unwrap_or_else(|e| e.into_inner());
        if cur.as_ref().is_some_and(|x| Arc::ptr_eq(x, c)) {
            *cur = None;
        }
        drop(cur);
        c.close();
        self.emit(vec![Event::Membership]);
    }

    /// Hangs up (the session keeps working offline).
    pub fn disconnect(&self) {
        if let Some(c) = self.inner.conn.lock().unwrap_or_else(|e| e.into_inner()).take() {
            c.close();
        }
    }

    // ----- the connection -----

    /// Connects to the server and joins. On success the outboxes are
    /// sent. A refusal is kept ([`PlayerSession::denied`]) and reported as
    /// an [`Event::Denied`].
    pub async fn connect(&self) -> Result<Role, NetError> {
        let link = &self.inner.cfg.link;
        let (conn, mut pushes) = match Connection::connect(&link.server, &self.inner.secret, self.inner.cfg.tls.clone()).await {
            Ok(x) => x,
            Err(NetError::Denied(d)) => {
                self.note_denied(d.clone());
                return Err(NetError::Denied(d));
            }
            Err(e) => return Err(e),
        };
        let conn = Arc::new(conn);
        let join = self.replica().join_message(&self.inner.engine, &self.inner.cfg.name, link.member.clone());
        let reply = match self.request(&conn, &join).await {
            Ok(r) => r,
            Err(e) => {
                conn.close();
                return Err(e);
            }
        };
        let role = match &reply {
            ServerMessage::Joined { membership, .. } => membership.role,
            ServerMessage::Error(e) => {
                conn.close();
                return Err(NetError::Remote(e.clone()));
            }
            _ => {
                conn.close();
                return Err(NetError::Protocol("unexpected answer to the join".into()));
            }
        };
        // A join that worked lifts an old refusal.
        if self.replica().denied().is_some() {
            self.replica().set_denied(None);
        }
        *self.inner.role.lock().unwrap_or_else(|e| e.into_inner()) = Some(role);
        *self.inner.conn.lock().unwrap_or_else(|e| e.into_inner()) = Some(conn.clone());
        *self.inner.last_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let resync = self.handle(reply);

        // Pushes from the server, until the connection ends.
        let me = self.clone();
        let c2 = conn.clone();
        self.spawn(async move {
            while let Some((_, bytes)) = pushes.recv().await {
                match msg::decode::<ServerMessage>(&bytes) {
                    Ok(ServerMessage::Denied(d)) => {
                        // Hung up first: once the refusal shows, nothing
                        // counts this connection as live.
                        c2.close();
                        me.note_denied(d);
                    }
                    Ok(m) => {
                        let resync = me.handle(m);
                        if !resync.is_empty() {
                            let _ = me.resync_live(&c2, resync).await;
                        }
                    }
                    Err(DecodeError::Version(v)) => {
                        let reason = VersionNotice::decode(&bytes).map(|n| n.refusal()).unwrap_or_else(|| msg::version_gap(v as u32, ""));
                        me.note_denied(reason);
                    }
                    Err(e) => tracing::debug!("bad push: {e}"),
                }
            }
            me.drop_conn(&c2);
        });

        self.resync_live(&conn, resync).await?;
        self.flush_live(&conn).await?;
        Ok(role)
    }

    async fn resync_live(&self, conn: &Connection, reqs: Vec<crate::msg::ResyncRequest>) -> Result<(), NetError> {
        for r in reqs {
            let reply = self.request(conn, &ClientMessage::Resync(r)).await?;
            let _ = self.handle(reply);
        }
        Ok(())
    }

    async fn flush_live(&self, conn: &Connection) -> Result<(), NetError> {
        let batches = self.replica().batches();
        for b in batches {
            let reply = self.request(conn, &ClientMessage::Submit(b)).await?;
            let resync = self.handle(reply);
            self.resync_live(conn, resync).await?;
        }
        // Rolls after the edits they may have been made after.
        let rolls = self.replica().rolls_message();
        if let Some(m) = rolls {
            let reply = self.request(conn, &m).await?;
            let _ = self.handle(reply);
        }
        // Board changes.
        let ops = self.replica().scenes().outbox().to_vec();
        if !ops.is_empty() {
            let reply = self.request(conn, &ClientMessage::Scenes(ops)).await?;
            let _ = self.handle(reply);
        }
        // Commlink messages.
        let ops = self.replica().commlink().outbox().to_vec();
        if !ops.is_empty() {
            let reply = self.request(conn, &ClientMessage::Commlink(ops)).await?;
            let _ = self.handle(reply);
        }
        // Notes vault changes.
        let ops = self.replica().notes().outbox().to_vec();
        if !ops.is_empty() {
            let reply = self.request(conn, &ClientMessage::Notes(ops)).await?;
            let _ = self.handle(reply);
        }
        // The GM's knowledge base, in order.
        let reqs = self.replica().knowledge_outbox().to_vec();
        for (id, req) in reqs {
            let reply = self.request(conn, &ClientMessage::Knowledge { id, req }).await?;
            // Taken or refused, it is not sent again (a refusal shows).
            self.replica().knowledge_sent(id);
            let _ = self.handle(reply);
        }
        let posts: Vec<ChatPost> = self.replica().chat_outbox().to_vec();
        for p in posts {
            let id = p.id;
            let reply = self.request(conn, &ClientMessage::Chat(p)).await?;
            if let ServerMessage::Error(e) = &reply {
                self.emit(vec![Event::Error(format!("the message was not sent: {e}"))]);
            }
            self.replica().chat_answered(&id);
            let _ = self.handle(reply);
        }
        Ok(())
    }

    /// Connects when it is not connected, and sends the outboxes.
    pub async fn sync(&self) -> SyncMode {
        let _one = self.inner.syncing.lock().await;
        let mode = self.sync_inner().await;
        *self.inner.last_mode.lock().unwrap_or_else(|e| e.into_inner()) = Some(mode);
        mode
    }

    async fn sync_inner(&self) -> SyncMode {
        if let Some(c) = self.conn() {
            match self.flush_live(&c).await {
                Ok(()) => return SyncMode::Online,
                Err(e) => {
                    tracing::info!("lost the connection to the server: {e}");
                    self.drop_conn(&c);
                }
            }
        }
        match self.connect().await {
            Ok(_) => SyncMode::Online,
            Err(e) => {
                if !matches!(e, NetError::Denied(_)) {
                    tracing::info!("the server is not reachable: {e}");
                    *self.inner.last_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(e.to_string());
                    self.emit(vec![Event::Membership]);
                }
                SyncMode::Offline
            }
        }
    }
}

/// Appends one record (length, postcard) to a journal, opened on first
/// use; `seq` is the newest sequence number it holds.
fn append_log<T: serde::Serialize>(log: &Mutex<OutboxLog>, path: &std::path::Path, record: &T, seq: u64) -> std::io::Result<()> {
    use std::io::Write;
    let bytes = crate::persist::encode(record);
    let mut rec = crate::persist::record_len(bytes.len()).to_be_bytes().to_vec();
    rec.extend(bytes);
    let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
    if log.file.is_none() {
        log.file = Some(std::fs::OpenOptions::new().create(true).append(true).open(path)?);
    }
    log.file.as_mut().expect("opened").write_all(&rec)?;
    log.max_seq = log.max_seq.max(seq);
    Ok(())
}

/// A save with records up to `seq` is on disk: empty the journal when it
/// holds nothing newer.
fn trim_log(log: &Mutex<OutboxLog>, path: &std::path::Path, seq: u64) {
    let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
    if log.max_seq > seq || (log.file.is_none() && log.max_seq == 0) {
        return;
    }
    log.file = None;
    log.max_seq = 0;
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!("could not empty the journal {}: {e}", path.display());
        }
    }
}
