//! The authority server: many campaigns behind one WebSocket endpoint
//! (`chummer-authority serve`, or inside the GM's app).
//!
//! Its folder:
//! - `server.key`: the server's own key (its id in the campaigns it hosts);
//! - `setup-key`: the key a GM's app claims the server with (made on the
//!   first start unless the operator sets one);
//! - `server.json`: its name and admins (the GMs' devices);
//! - `campaigns/<id>/`: one [`CampaignHub`] each;
//! - `settings/`: the GMs' settings presets (house rules);
//! - `deleted/`: campaigns deleted from the app, kept until the operator
//!   removes them.
//!
//! HTTP: `GET /ws` is the WebSocket ([`chummer_net::wire`]), `GET /`
//! and `GET /health` say what the server is, and `GET /join/...` (an
//! invite link opened in a browser) says how to join with the app.
//! `GET /blob/<campaign>/<hash>` and `PUT /blob/<campaign>` fetch and
//! store the pictures boards show, with a token from the WebSocket
//! (`Authorization: Bearer`); a picture never changes under its hash, so
//! it may be cached for good. `POST /mcp` serves AI assistants the notes
//! vault ([`crate::mcp`]), on an authority server only
//! ([`Server::enable_ai`]).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::Router;
use chummer_core::engine::Engine;
use chummer_net::invite::CampaignId;
use chummer_net::wire::{self, AdminInfo, Challenge, DenyReason, Frame, Hello, ReplyBody, Request, RequestBody, ServerReply, ServerRequest, Welcome, APP_VERSION, PROTOCOL_VERSION};
use chummer_net::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::hub::{self, Caller, CampaignHub};
use crate::Authority;

/// The refusal of a campaign that is on the server already (putting it
/// online again resumes).
pub const ALREADY_ON_SERVER: &str = "a campaign with this id is already on the server";

/// How often unsaved changes are written.
const SAVE_EVERY: Duration = Duration::from_secs(2);

/// How long the app has to answer the challenge.
const HELLO_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct ServerFile {
    name: String,
    admins: Vec<AdminInfo>,
}

/// A running server's state. Cheap to clone.
#[derive(Clone, Debug)]
pub struct Server {
    inner: Arc<Inner>,
}

struct Inner {
    dir: PathBuf,
    engine: Arc<Engine>,
    key: SecretKey,
    setup_key: String,
    file: Mutex<ServerFile>,
    campaigns: Mutex<BTreeMap<CampaignId, Arc<CampaignHub>>>,
    next_conn: AtomicU64,
    /// Exports in progress: when they started, and the parts as they
    /// were at part 0 (later parts come from it, so a change meanwhile
    /// moves nothing between them; a blob's bytes are read with its part).
    exports: Mutex<BTreeMap<CampaignId, Export>>,
    /// Where the campaigns' blobs are kept.
    media: Arc<dyn crate::media::MediaStore>,
    /// The AI keys, when the server serves AI assistants (`/mcp`).
    ai: std::sync::OnceLock<Arc<crate::mcp::AiKeys>>,
}

fn random_setup_key() -> String {
    // 20 characters from an alphabet without look-alikes: about 100 bits.
    const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let bytes = chummer_net::keys::random32();
    let s: String = bytes.iter().take(20).map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect();
    format!("{}-{}-{}-{}", &s[0..5], &s[5..10], &s[10..15], &s[15..20])
}

/// Compares in constant time (the setup key).
fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim().as_bytes(), b.trim().as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").field("dir", &self.dir).finish_non_exhaustive()
    }
}

impl Server {
    /// Opens (or makes) the server in `dir`. `engine` must read its user
    /// presets from `<dir>/settings` ([`Server::settings_dir`]).
    /// `setup_key`: the operator's; else the saved one, else a new one.
    pub fn open(dir: &Path, engine: Arc<Engine>, setup_key: Option<String>) -> std::io::Result<Server> {
        let media = Arc::new(crate::media::DiskMedia::new(dir.join("campaigns")));
        Self::open_with_media(dir, engine, setup_key, media)
    }

    /// [`Server::open`] with the campaigns' blobs in `media` (an
    /// S3-compatible bucket on an authority server).
    pub fn open_with_media(dir: &Path, engine: Arc<Engine>, setup_key: Option<String>, media: Arc<dyn crate::media::MediaStore>) -> std::io::Result<Server> {
        std::fs::create_dir_all(dir.join("campaigns"))?;
        let key_path = dir.join("server.key");
        let key = chummer_net::identity::load_or_create(&key_path)?;
        let setup_path = dir.join("setup-key");
        let setup_key = match setup_key.filter(|k| !k.trim().is_empty()) {
            Some(k) => k.trim().to_owned(),
            None => match std::fs::read_to_string(&setup_path) {
                Ok(k) if !k.trim().is_empty() => k.trim().to_owned(),
                _ => {
                    let k = random_setup_key();
                    crate::persist::write_atomic_private(&setup_path, format!("{k}\n").as_bytes())?;
                    k
                }
            },
        };
        let file: ServerFile = std::fs::read_to_string(dir.join("server.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let mut campaigns = BTreeMap::new();
        for e in std::fs::read_dir(dir.join("campaigns"))?.flatten() {
            let Ok(id) = e.file_name().to_string_lossy().parse::<CampaignId>() else { continue };
            match CampaignHub::open_in(&e.path(), engine.clone(), media.clone()) {
                Ok(h) => {
                    campaigns.insert(id, Arc::new(h));
                }
                Err(err) => tracing::error!("campaign {id} could not be opened: {err}"),
            }
        }
        tracing::info!("{} campaign(s) in {}", campaigns.len(), dir.display());
        Ok(Server { inner: Arc::new(Inner { dir: dir.to_owned(), engine, key, setup_key, file: Mutex::new(file), campaigns: Mutex::new(campaigns), next_conn: AtomicU64::new(1), exports: Mutex::default(), media, ai: std::sync::OnceLock::new() }) })
    }

    /// Serves AI assistants: `POST /mcp`, and AI keys for the GMs
    /// ([`crate::mcp`]; `ai-keys.json`). An authority server's, not the
    /// app's own. Call it before [`Server::serve`].
    pub fn enable_ai(&self) {
        let keys = self.inner.ai.get_or_init(|| Arc::new(crate::mcp::AiKeys::open(&self.inner.dir.join("ai-keys.json")))).clone();
        for c in self.campaigns() {
            c.allow_ai(keys.clone());
        }
    }

    /// The AI keys, when the server serves AI assistants.
    pub fn ai_keys(&self) -> Option<Arc<crate::mcp::AiKeys>> {
        self.inner.ai.get().cloned()
    }

    fn adopt(&self, hub: &CampaignHub) {
        if let Some(k) = self.inner.ai.get() {
            hub.allow_ai(k.clone());
        }
    }

    /// Where the server keeps the GMs' settings presets.
    pub fn settings_dir(dir: &Path) -> PathBuf {
        dir.join("settings")
    }

    pub fn id(&self) -> EndpointId {
        self.inner.key.public()
    }

    pub fn setup_key(&self) -> &str {
        &self.inner.setup_key
    }

    pub fn dir(&self) -> &Path {
        &self.inner.dir
    }

    pub fn admins(&self) -> Vec<AdminInfo> {
        self.file().admins.clone()
    }

    pub fn is_admin(&self, device: &EndpointId) -> bool {
        self.file().admins.iter().any(|a| a.device == *device)
    }

    fn file(&self) -> std::sync::MutexGuard<'_, ServerFile> {
        self.inner.file.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_file(&self) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&*self.file()).expect("serialises");
        crate::persist::write_atomic_private(&self.inner.dir.join("server.json"), text.as_bytes())
    }

    /// The campaigns, by id.
    pub fn campaigns(&self) -> Vec<Arc<CampaignHub>> {
        self.inner.campaigns.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect()
    }

    pub fn campaign(&self, id: &CampaignId) -> Option<Arc<CampaignHub>> {
        self.inner.campaigns.lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned()
    }

    /// Makes `device` an admin (as the setup key does).
    pub fn add_admin(&self, device: EndpointId, name: &str) -> std::io::Result<()> {
        {
            let mut f = self.file();
            match f.admins.iter_mut().find(|a| a.device == device) {
                Some(a) => a.name = name.trim().to_owned(),
                None => f.admins.push(AdminInfo { device, name: name.trim().to_owned(), since: hub::now_secs() }),
            }
        }
        self.save_file()
    }

    /// Makes campaign `id` (refused with [`ALREADY_ON_SERVER`] when it
    /// is here already).
    pub fn create_campaign(&self, id: CampaignId, name: &str) -> Result<(), String> {
        let mut list = self.inner.campaigns.lock().unwrap_or_else(|e| e.into_inner());
        if list.contains_key(&id) {
            return Err(ALREADY_ON_SERVER.into());
        }
        let hub = CampaignHub::create_in(&hub::campaign_dir(&self.inner.dir.join("campaigns"), &id), self.inner.engine.clone(), id, self.id(), name, self.inner.media.clone()).map_err(|e| e.to_string())?;
        self.adopt(&hub);
        list.insert(id, Arc::new(hub));
        Ok(())
    }

    /// Takes campaign `id` out (its folder goes to `deleted/`, kept).
    /// Returns where it went.
    pub fn delete_campaign(&self, id: &CampaignId) -> Result<PathBuf, String> {
        let hub = self.inner.campaigns.lock().unwrap_or_else(|e| e.into_inner()).remove(id).ok_or("no such campaign")?;
        let _ = hub.save_now();
        let from = hub::campaign_dir(&self.inner.dir.join("campaigns"), id);
        let to = self.inner.dir.join("deleted").join(format!("{id}-{}", hub::now_secs()));
        std::fs::create_dir_all(to.parent().expect("has a parent")).map_err(|e| e.to_string())?;
        std::fs::rename(&from, &to).map_err(|e| e.to_string())?;
        Ok(to)
    }

    /// Everything kept of campaign `id` (saved first), as (relative path,
    /// bytes), sorted; its blobs as `blobs/<xx>/<hash>` wherever the
    /// server keeps them.
    pub fn export_campaign(&self, id: &CampaignId) -> Result<Vec<(String, Vec<u8>)>, String> {
        let items = self.export_items(id)?;
        let mut out = Vec::with_capacity(items.len());
        for i in items {
            out.push(self.export_read(id, i)?);
        }
        Ok(out)
    }

    /// What an export holds (saved first): the folder's files, and the
    /// blobs kept elsewhere (read when sent).
    fn export_items(&self, id: &CampaignId) -> Result<Vec<ExportItem>, String> {
        let hub = self.campaign(id).ok_or("no such campaign")?;
        hub.save_now().map_err(|e| e.to_string())?;
        let mut items: Vec<ExportItem> = crate::archive::read_dir(&hub::campaign_dir(&self.inner.dir.join("campaigns"), id)).map_err(|e| e.to_string())?.into_iter().map(|(p, b)| ExportItem::File(p, b)).collect();
        if !self.inner.media.in_folders() {
            items.extend(hub.blob_list().into_iter().map(|(b, size)| ExportItem::Blob(b, size)));
        }
        Ok(items)
    }

    fn export_read(&self, id: &CampaignId, item: ExportItem) -> Result<(String, Vec<u8>), String> {
        match item {
            ExportItem::File(p, b) => Ok((p, b)),
            ExportItem::Blob(b, _) => {
                let bytes = self.inner.media.get(id, &b).map_err(|e| e.to_string())?.ok_or_else(|| format!("picture {b} is missing"))?;
                Ok((crate::media::archive_path(&b), bytes))
            }
        }
    }

    /// Part `part` of [`Server::export_campaign`], and whether more follow.
    fn export_part(&self, id: &CampaignId, part: u32) -> Result<(crate::archive::Files, bool), String> {
        let mut exports = self.inner.exports.lock().unwrap_or_else(|e| e.into_inner());
        // (An export left halfway is dropped after an hour.)
        exports.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(3600));
        if part == 0 {
            // The campaign as it is now, kept until its last part is sent.
            let items = self.export_items(id)?;
            exports.insert(*id, (std::time::Instant::now(), export_parts(items)));
        }
        let (_, parts) = exports.get_mut(id).ok_or("ask for part 0 first")?;
        let n = parts.len();
        let i = part as usize;
        if i >= n {
            return Err("no such part".into());
        }
        let mine = std::mem::take(&mut parts[i]);
        let more = i + 1 < n;
        if !more {
            exports.remove(id);
        }
        drop(exports);
        let mut files = Vec::with_capacity(mine.len());
        for item in mine {
            files.push(self.export_read(id, item)?);
        }
        Ok((files, more))
    }

    fn import_part(&self, id: &CampaignId, part: u32, files: Vec<(String, Vec<u8>)>, done: bool, replace: bool) -> Result<(), String> {
        if self.campaign(id).is_some() && !replace {
            return Err(ALREADY_ON_SERVER.into());
        }
        let staging = self.inner.dir.join("incoming").join(id.to_string());
        if part == 0 {
            let _ = std::fs::remove_dir_all(&staging);
        }
        crate::archive::write_files(&staging, &files)?;
        if done {
            self.import_staged(id, &staging, replace)?;
        }
        Ok(())
    }

    /// Campaign `id` from files (a backup, another server's), checked and
    /// put in place. Refused when it is here already.
    pub fn import_campaign(&self, id: &CampaignId, files: &[(String, Vec<u8>)]) -> Result<(), String> {
        if self.campaign(id).is_some() {
            return Err(ALREADY_ON_SERVER.into());
        }
        let staging = self.inner.dir.join("incoming").join(id.to_string());
        let _ = std::fs::remove_dir_all(&staging);
        crate::archive::write_files(&staging, files)?;
        self.import_staged(id, &staging, false)
    }

    /// Campaign `id` from files (a backup) in place of the one here: that
    /// one goes to `deleted/` once these are checked.
    pub fn replace_campaign(&self, id: &CampaignId, files: &[(String, Vec<u8>)]) -> Result<(), String> {
        let staging = self.inner.dir.join("incoming").join(id.to_string());
        let _ = std::fs::remove_dir_all(&staging);
        crate::archive::write_files(&staging, files)?;
        self.import_staged(id, &staging, true)
    }

    /// A copy of a campaign from files (a backup), under the new id `as_id`
    /// and `name`: both campaigns go on side by side.
    pub fn import_campaign_as(&self, as_id: &CampaignId, name: &str, files: &[(String, Vec<u8>)]) -> Result<(), String> {
        if self.campaign(as_id).is_some() {
            return Err(ALREADY_ON_SERVER.into());
        }
        let staging = self.inner.dir.join("incoming").join(as_id.to_string());
        let _ = std::fs::remove_dir_all(&staging);
        crate::archive::write_files(&staging, files)?;
        let path = staging.join(hub::AUTHORITY_FILE);
        let mut a = Authority::load(&path).map_err(|e| format!("not a campaign: {e}"))?;
        a.set_campaign(*as_id);
        a.set_name(name);
        a.save(&path).map_err(|e| e.to_string())?;
        self.import_staged(as_id, &staging, false)
    }

    fn import_staged(&self, id: &CampaignId, staging: &Path, replace: bool) -> Result<(), String> {
        // This server keeps it now; it is checked before it goes in place.
        let path = staging.join(hub::AUTHORITY_FILE);
        let mut a = Authority::load(&path).map_err(|e| format!("not a campaign: {e}"))?;
        if a.campaign() != *id {
            return Err("the files are of another campaign".into());
        }
        a.rehome(self.id());
        a.save(&path).map_err(|e| e.to_string())?;
        drop(CampaignHub::open_in(staging, self.inner.engine.clone(), Arc::new(crate::media::DiskMedia::new(staging.parent().unwrap_or(staging))))?);
        if replace && self.campaign(id).is_some() {
            self.delete_campaign(id)?;
        }
        let mut list = self.inner.campaigns.lock().unwrap_or_else(|e| e.into_inner());
        if list.contains_key(id) {
            return Err(ALREADY_ON_SERVER.into());
        }
        let to = hub::campaign_dir(&self.inner.dir.join("campaigns"), id);
        std::fs::rename(staging, &to).map_err(|e| e.to_string())?;
        // Its blobs where the server keeps them (checked by their hash).
        self.inner.media.adopt(id, &to.join("blobs")).map_err(|e| format!("the pictures could not be kept: {e}"))?;
        if !self.inner.media.in_folders() {
            let _ = std::fs::remove_dir_all(to.join("blobs"));
        }
        let hub = CampaignHub::open_in(&to, self.inner.engine.clone(), self.inner.media.clone())?;
        self.adopt(&hub);
        list.insert(*id, Arc::new(hub));
        Ok(())
    }

    /// Saves every campaign that changed.
    pub fn save_all(&self) {
        for c in self.campaigns() {
            if let Err(e) = c.save_if_dirty() {
                tracing::warn!("{}: could not save: {e}", c.id());
            }
        }
    }

    /// The server stops: the campaigns' in-game time stands still, and all
    /// is saved.
    pub fn rest(&self) {
        for c in self.campaigns() {
            c.stop_clock();
        }
        self.save_all();
    }

    /// The HTTP routes.
    pub fn router(&self) -> Router {
        let mut r = Router::new();
        if self.inner.ai.get().is_some() {
            r = r.route("/mcp", post(crate::mcp::post).layer(DefaultBodyLimit::max(crate::mcp::MAX_BODY)));
        }
        r
            .route("/", get(index))
            .route("/health", get(|| async { "ok" }))
            .route("/join/{*rest}", get(join_page))
            .route("/ws", get(ws_upgrade))
            .route("/blob/{campaign}/{hash}", get(blob_get))
            .route("/blob/{campaign}", put(blob_put).layer(DefaultBodyLimit::max(chummer_core::blob::MAX_BLOB + 1024)))
            .with_state(self.clone())
    }

    /// Serves on `listener` until `shutdown` resolves, saving every couple
    /// of seconds and once more at the end.
    pub async fn serve(self, listener: tokio::net::TcpListener, shutdown: impl std::future::Future<Output = ()> + Send + 'static) -> std::io::Result<()> {
        let saver = self.clone();
        let save_task = tokio::spawn(async move {
            loop {
                tokio::time::sleep(SAVE_EVERY).await;
                let s = saver.clone();
                let _ = tokio::task::spawn_blocking(move || s.save_all()).await;
            }
        });
        let app = self.router().into_make_service_with_connect_info::<SocketAddr>();
        let r = axum::serve(listener, app).with_graceful_shutdown(shutdown).await;
        save_task.abort();
        let s = self.clone();
        let _ = tokio::task::spawn_blocking(move || s.rest()).await;
        r
    }

    fn server_request(&self, device: &EndpointId, admin: bool, r: ServerRequest) -> Result<ServerReply, String> {
        if !admin && !matches!(r, ServerRequest::Claim { .. }) {
            return Err(DenyReason::NotAdmin.to_string());
        }
        match r {
            ServerRequest::Claim { setup_key, name } => {
                if !same(&setup_key, &self.inner.setup_key) {
                    tracing::warn!("{} tried a wrong setup key", device.fmt_short());
                    return Err(DenyReason::BadSetupKey.to_string());
                }
                self.add_admin(*device, &name).map_err(|e| e.to_string())?;
                tracing::info!("{} ({name}) is an admin now", device.fmt_short());
                Ok(ServerReply::Done)
            }
            ServerRequest::Campaigns => Ok(ServerReply::Campaigns(self.campaigns().iter().map(|c| c.summary()).collect())),
            ServerRequest::CreateCampaign { id, name } => {
                self.create_campaign(id, &name)?;
                tracing::info!("campaign {id} ({name}) made by {}", device.fmt_short());
                Ok(ServerReply::Done)
            }
            ServerRequest::DeleteCampaign { id } => {
                let to = self.delete_campaign(&id)?;
                if let Some(k) = self.ai_keys() {
                    k.forget_campaign(id);
                }
                tracing::info!("campaign {id} deleted by {} (kept in {})", device.fmt_short(), to.display());
                Ok(ServerReply::Done)
            }
            ServerRequest::ExportCampaign { id, part } => {
                let (files, more) = self.export_part(&id, part)?;
                Ok(ServerReply::CampaignFiles { files, more })
            }
            ServerRequest::ImportCampaign { id, part, files, done, replace } => {
                self.import_part(&id, part, files, done, replace)?;
                if done {
                    tracing::info!("campaign {id} brought in by {}", device.fmt_short());
                }
                Ok(ServerReply::Done)
            }
            ServerRequest::Admins => Ok(ServerReply::Admins(self.admins())),
            ServerRequest::RemoveAdmin { device: d } => {
                {
                    let mut f = self.file();
                    if f.admins.len() <= 1 {
                        return Err("the last admin cannot be removed".into());
                    }
                    f.admins.retain(|a| a.device != d);
                }
                self.save_file().map_err(|e| e.to_string())?;
                Ok(ServerReply::Done)
            }
        }
    }
}

async fn index(State(s): State<Server>) -> Html<String> {
    let n = s.campaigns().len();
    Html(format!(
        "<!doctype html><meta charset=utf-8><title>chummer-rs authority server</title>\
         <body style=\"font-family:sans-serif;max-width:40em;margin:3em auto\">\
         <h1>chummer-rs authority server</h1><p>Version {APP_VERSION}, protocol {PROTOCOL_VERSION}. {n} campaign(s).</p>\
         <p>GMs add this server in chummer-rs (GM screen, Put online); players join with the invite link their GM sends them.</p>"
    ))
}

async fn join_page() -> Html<&'static str> {
    Html(
        "<!doctype html><meta charset=utf-8><title>Join a chummer-rs campaign</title>\
         <body style=\"font-family:sans-serif;max-width:40em;margin:3em auto\">\
         <h1>Join a chummer-rs campaign</h1>\
         <p>This is an invite link for <b>chummer-rs</b>, the Shadowrun character manager.</p>\
         <ol><li>Open chummer-rs.</li><li>Choose <b>File → Join Campaign…</b> (or Join a campaign on the home screen).</li>\
         <li>Paste this page's address (the whole link) and press Join.</li></ol>\
         <p>Keep the link to yourself: it is your seat in the campaign. It works on one device.</p>",
    )
}

fn bearer(headers: &HeaderMap) -> String {
    headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).unwrap_or_default().trim().to_owned()
}

fn refusal(r: hub::BlobRefusal) -> Response {
    let code = match r {
        hub::BlobRefusal::Unauthorized => StatusCode::UNAUTHORIZED,
        hub::BlobRefusal::NotFound => StatusCode::NOT_FOUND,
        hub::BlobRefusal::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        hub::BlobRefusal::Failed => StatusCode::INTERNAL_SERVER_ERROR,
    };
    code.into_response()
}

async fn blob_get(State(s): State<Server>, axum::extract::Path((campaign, hash)): axum::extract::Path<(String, String)>, headers: HeaderMap) -> Response {
    let id = chummer_core::blob::BlobId(hash);
    let Some(hub) = campaign.parse::<CampaignId>().ok().and_then(|c| s.campaign(&c)).filter(|_| id.is_valid()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let token = bearer(&headers);
    match tokio::task::spawn_blocking(move || hub.blob_get(&token, &id)).await {
        Ok(Ok(bytes)) => {
            let kind = match bytes.get(..4) {
                Some([0x89, b'P', b'N', b'G']) => "image/png",
                Some([0xff, 0xd8, 0xff, _]) => "image/jpeg",
                _ => "application/octet-stream",
            };
            ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "private, max-age=31536000, immutable")], bytes).into_response()
        }
        Ok(Err(r)) => refusal(r),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn blob_put(State(s): State<Server>, axum::extract::Path(campaign): axum::extract::Path<String>, headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let Some(hub) = campaign.parse::<CampaignId>().ok().and_then(|c| s.campaign(&c)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let token = bearer(&headers);
    match tokio::task::spawn_blocking(move || hub.blob_put(&token, &body)).await {
        Ok(Ok(id)) => id.0.into_response(),
        Ok(Err(r)) => refusal(r),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn ws_upgrade(State(s): State<Server>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(wire::MAX_MESSAGE).max_frame_size(wire::MAX_MESSAGE).on_upgrade(move |socket| connection(s, socket)).into_response()
}

async fn recv_text(socket: &mut WebSocket) -> Option<String> {
    while let Some(Ok(m)) = socket.recv().await {
        match m {
            Message::Text(t) => return Some(t.to_string()),
            Message::Close(_) => return None,
            _ => continue,
        }
    }
    None
}

async fn send_json<T: Serialize>(socket: &mut WebSocket, v: &T) -> bool {
    socket.send(Message::Text(serde_json::to_string(v).expect("serialises").into())).await.is_ok()
}

/// One app's connection: the handshake, then its requests in order.
async fn connection(server: Server, mut socket: WebSocket) {
    let nonce = chummer_net::hex::encode(&chummer_net::keys::random32());
    let name = server.file().name.clone();
    if !send_json(&mut socket, &Challenge { protocol: PROTOCOL_VERSION, app_version: APP_VERSION.to_owned(), nonce: nonce.clone(), server: name }).await {
        return;
    }
    let Ok(Some(text)) = tokio::time::timeout(HELLO_TIMEOUT, recv_text(&mut socket)).await else { return };
    let hello: Hello = match serde_json::from_str(&text) {
        Ok(h) => h,
        Err(_) => {
            // An app that speaks another protocol may send another hello.
            let _ = send_json(&mut socket, &Welcome::Denied(DenyReason::version(0, ""))).await;
            return;
        }
    };
    if hello.protocol != PROTOCOL_VERSION {
        tracing::info!("refused {}: protocol {} (app {})", hello.device.fmt_short(), hello.protocol, hello.app_version);
        let _ = send_json(&mut socket, &Welcome::Denied(DenyReason::version(hello.protocol, &hello.app_version))).await;
        return;
    }
    let proven = wire::parse_signature(&hello.signature).is_some_and(|sig| hello.device.verify(&wire::hello_message(&nonce, &hello.device), &sig).is_ok());
    if !proven {
        let _ = send_json(&mut socket, &Welcome::Denied(DenyReason::BadProof)).await;
        return;
    }
    let device = hello.device;
    let admin = server.is_admin(&device);
    if !send_json(&mut socket, &Welcome::Accepted { admin }).await {
        return;
    }
    let conn = server.inner.next_conn.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::unbounded_channel::<Frame>();
    let mut joined: Vec<CampaignId> = Vec::new();
    let mut admin_now = admin;
    loop {
        tokio::select! {
            m = socket.recv() => {
                let bytes = match m {
                    Some(Ok(Message::Binary(b))) => b,
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => continue,
                };
                let req: Request = match wire::decode(&bytes) {
                    Ok(r) => r,
                    Err(e) => {
                        tracing::info!("{}: unreadable request: {e}", device.fmt_short());
                        break;
                    }
                };
                let body = match req.body {
                    RequestBody::Ping => Ok(ReplyBody::Pong),
                    RequestBody::Server(r) => {
                        let s = server.clone();
                        let claimed = matches!(r, ServerRequest::Claim { .. });
                        let r = tokio::task::spawn_blocking(move || s.server_request(&device, admin_now, r)).await.unwrap_or_else(|e| Err(e.to_string()));
                        if claimed && r.is_ok() {
                            admin_now = true;
                        }
                        r.map(ReplyBody::Server)
                    }
                    RequestBody::Campaign { campaign, payload } => match server.campaign(&campaign) {
                        None => Ok(hub::reply_body(crate::msg::encode(&crate::msg::ServerMessage::Denied(DenyReason::NoSuchCampaign)))),
                        Some(h) => {
                            if !joined.contains(&campaign) {
                                joined.push(campaign);
                            }
                            let admin_name = server.file().admins.iter().find(|a| a.device == device).map(|a| a.name.clone()).unwrap_or_default();
                            let caller = Caller { device, admin: admin_now, admin_name, conn, outbox: tx.clone() };
                            let reply = tokio::task::spawn_blocking(move || h.request(&caller, &payload)).await;
                            reply.map(hub::reply_body).map_err(|e| e.to_string())
                        }
                    },
                };
                if socket.send(Message::Binary(wire::encode(&Frame::Reply { id: req.id, body }).into())).await.is_err() {
                    break;
                }
            }
            f = rx.recv() => {
                let Some(f) = f else { break };
                if socket.send(Message::Binary(wire::encode(&f).into())).await.is_err() {
                    break;
                }
            }
        }
    }
    for c in joined {
        if let Some(h) = server.campaign(&c) {
            h.disconnect(&device, conn);
        }
    }
}

/// An export in progress: when it started, its parts.
type Export = (std::time::Instant, Vec<Vec<ExportItem>>);

/// One entry of an export: a file of the campaign's folder, or a blob
/// kept elsewhere (hash, size), read when its part is sent.
#[derive(Debug, Clone)]
enum ExportItem {
    File(String, Vec<u8>),
    Blob(chummer_core::blob::BlobId, u64),
}

impl ExportItem {
    fn size(&self) -> usize {
        match self {
            ExportItem::File(p, b) => p.len() + b.len(),
            ExportItem::Blob(b, n) => b.0.len() + *n as usize,
        }
    }
}

/// `items` in parts of at most [`crate::archive::PART_BYTES`].
fn export_parts(items: Vec<ExportItem>) -> Vec<Vec<ExportItem>> {
    let mut out: Vec<Vec<ExportItem>> = vec![Vec::new()];
    let mut size = 0;
    for i in items {
        let n = i.size();
        if size > 0 && size + n > crate::archive::PART_BYTES {
            out.push(Vec::new());
            size = 0;
        }
        size += n;
        out.last_mut().expect("one").push(i);
    }
    out
}
