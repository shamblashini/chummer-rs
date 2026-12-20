//! The server in this app: the GM's local campaigns run on it, as remote
//! ones run on an authority server. It is the same server
//! ([`chummer_sync::server::Server`]), listening on 127.0.0.1 on a port
//! of its own each start, with this device as its admin. Its data lives
//! in the state root (`campaign-server/`); each start keeps a copy of its
//! campaigns' files in the backups folder (the newest few per file).
//!
//! One app at a time: a second copy of the same install finds the folder
//! taken and its campaigns stay offline.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chummer_core::engine::Engine;
use chummer_net::invite::{CampaignId, ServerUrl};
use chummer_net::EndpointId;
use chummer_sync::server::{Server, ALREADY_ON_SERVER};

/// While a campaign changes, a copy of its files this often.
const COPY_EVERY: std::time::Duration = std::time::Duration::from_secs(30 * 60);

pub struct CampaignHost {
    url: ServerUrl,
    server: Server,
    dir: PathBuf,
    /// When the last copies were taken, and the campaigns' files' newest
    /// change then.
    copied: (std::time::Instant, std::sync::Arc<std::sync::Mutex<Option<std::time::SystemTime>>>),
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    /// Held while the app runs: the folder is this app's.
    _lock: std::fs::File,
}

/// Where the server in this app keeps its data.
pub fn default_dir() -> Option<PathBuf> {
    chummer_core::paths::state_root().map(|r| r.join("campaign-server"))
}

impl CampaignHost {
    /// Starts the server in `dir` on `rt`, `gm` its admin.
    pub fn start(dir: &Path, engine: &Arc<Engine>, gm: EndpointId, rt: &tokio::runtime::Handle) -> Result<CampaignHost, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("in-use.lock")).map_err(|e| e.to_string())?;
        if lock.try_lock().is_err() {
            return Err("Another Chummer is running your local campaigns: close it, then open the campaign again.".into());
        }
        let newest = newest_change(dir);
        let server = Server::open(dir, engine.clone(), None).map_err(|e| format!("Could not start the campaign server: {e}"))?;
        // (On a thread of its own: the campaigns may be large.)
        {
            let s = server.clone();
            std::thread::spawn(move || keep_copies(&s));
        }
        if !server.is_admin(&gm) {
            server.add_admin(gm, "GM").map_err(|e| e.to_string())?;
        }
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).map_err(|e| format!("Could not start the campaign server: {e}"))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let url: ServerUrl = format!("http://{addr}").parse().map_err(|e| format!("{e}"))?;
        let (stop, rx) = tokio::sync::oneshot::channel::<()>();
        rt.spawn(server.clone().serve(listener, async move {
            let _ = rx.await;
        }));
        Ok(CampaignHost { url, server, dir: dir.to_owned(), copied: (std::time::Instant::now(), std::sync::Arc::new(std::sync::Mutex::new(newest))), stop: Some(stop), _lock: lock })
    }

    pub fn url(&self) -> &ServerUrl {
        &self.url
    }

    pub fn server(&self) -> &Server {
        &self.server
    }

    /// Now and then (the app calls it each frame): after
    /// [`COPY_EVERY`], when a campaign changed since the last copies, its
    /// files are copied again (the backups keep the newest few).
    pub fn tick(&mut self) {
        if self.copied.0.elapsed() < COPY_EVERY {
            return;
        }
        self.copied.0 = std::time::Instant::now();
        // (On a thread of its own: the files may be large.)
        let (server, dir, last) = (self.server.clone(), self.dir.clone(), self.copied.1.clone());
        std::thread::spawn(move || {
            server.save_all();
            let newest = newest_change(&dir);
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            if newest != *last {
                keep_copies(&server);
                *last = newest;
            }
        });
    }

    /// Makes campaign `id` here unless it is here already. Returns whether
    /// it is new.
    pub fn ensure(&self, id: CampaignId, name: &str) -> Result<bool, String> {
        match self.server.create_campaign(id, name) {
            Ok(()) => Ok(true),
            Err(e) if e == ALREADY_ON_SERVER => Ok(false),
            Err(e) => Err(e),
        }
    }
}

impl Drop for CampaignHost {
    fn drop(&mut self) {
        self.server.save_all();
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
    }
}

/// When a campaign's file last changed, at any depth (the notes and
/// boards are in folders of their own).
fn newest_change(dir: &Path) -> Option<std::time::SystemTime> {
    fn walk(dir: &Path, depth: usize, newest: &mut Option<std::time::SystemTime>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if depth < 4 {
                    walk(&e.path(), depth + 1, newest);
                }
            } else if let Ok(t) = m.modified() {
                if newest.is_none_or(|n| t > n) {
                    *newest = Some(t);
                }
            }
        }
    }
    let mut newest = None;
    walk(&dir.join("campaigns"), 0, &mut newest);
    newest
}

/// A backup of every campaign here (`.chummerbackup`, as Export the
/// campaign writes; Open Campaign brings one back) in the backups folder,
/// `campaigns/<id>/`: the newest few, none when nothing changed since the
/// last.
fn keep_copies(server: &Server) {
    let Some(root) = crate::backups::backups_dir() else { return };
    let keep = crate::prefs::backup_count();
    if keep == 0 {
        return;
    }
    for hub in server.campaigns() {
        let id = hub.id();
        let files = match server.export_campaign(&id) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("chummer-rs: could not keep a copy of campaign {id}: {e}");
                continue;
            }
        };
        let name = hub.authority().name().to_owned();
        let dir = root.join("campaigns").join(id.to_string());
        if std::fs::create_dir_all(&dir).is_err() {
            continue;
        }
        let mut old: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == crate::app_io::BACKUP_EXTENSION)).collect();
        old.sort();
        // The same as the newest: nothing to keep.
        let newest = old.last().and_then(|p| std::fs::read(p).ok()).and_then(|b| chummer_sync::archive::Backup::from_bytes(&b).ok());
        if newest.is_some_and(|n| n.files == files) {
            continue;
        }
        let made = chummer_core::campaign::now_ms();
        let stamp = crate::safety::stamp(std::time::SystemTime::now());
        let b = chummer_sync::archive::Backup { campaign: id.to_string(), name, made, files };
        let path = dir.join(format!("{stamp}.{}", crate::app_io::BACKUP_EXTENSION));
        if let Err(e) = chummer_core::container::atomic_write(&path, &b.to_bytes()) {
            eprintln!("chummer-rs: could not keep a copy of campaign {id}: {e}");
            continue;
        }
        old.push(path);
        while old.len() > keep {
            let _ = std::fs::remove_file(old.remove(0));
        }
    }
}
