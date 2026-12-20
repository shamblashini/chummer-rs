//! chummer-authority: the authority server for online campaigns.
//!
//! A GM sets it up once (in a container, or on any machine that stays
//! on), then does everything else from the app: put campaigns on it,
//! invite players, manage characters. Players' apps connect to it over a
//! WebSocket, normally through a TLS proxy (Traefik, Caddy, Coolify...).
//!
//! ```text
//! chummer-authority serve [--listen 0.0.0.0:7470] [--data DIR] [--setup-key KEY]
//! chummer-authority setup-key [--data DIR] [--new]
//! chummer-authority status [--data DIR]
//! chummer-authority backup [--data DIR] [--out DIR]
//! chummer-authority export --campaign ID|NAME --out DIR [--data DIR]
//! chummer-authority migrate-media [--data DIR]   (S3 settings as for serve)
//! ```
//!
//! Pictures and files (blobs) are kept in an S3-compatible bucket
//! (`CHUMMER_S3_ENDPOINT`, `_BUCKET`, `_REGION`, `_ACCESS_KEY`,
//! `_SECRET_KEY`, `_PATH_STYLE`; see `s3.rs`): `serve` does not start
//! without them (`--dev-disk-media` keeps them in the data folder, for
//! development only). `migrate-media` copies the blobs an older server
//! kept in its folder to the bucket, and checks each.
//!
//! The setup key is printed on the first start (and kept in
//! `<data>/setup-key`); the GM enters it in the app once, which makes
//! their device the server's admin. See `docs/authority-server.md`.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod s3;

use anyhow::{Context, Result};
use chummer_core::engine::Engine;
use chummer_sync::server::Server;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "chummer-authority", version, about = "The chummer-rs authority server: hosts online campaigns")]
struct Args {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the server.
    Serve {
        /// Address and port to listen on (plain HTTP/WebSocket; put a TLS
        /// proxy in front of it on the internet).
        #[arg(long, env = "CHUMMER_LISTEN", default_value = "0.0.0.0:7470")]
        listen: SocketAddr,
        #[command(flatten)]
        data: Data,
        /// The setup key a GM's app claims the server with (default: the
        /// saved one, or a new random one on the first start).
        #[arg(long, env = "CHUMMER_SETUP_KEY")]
        setup_key: Option<String>,
        #[command(flatten)]
        s3: s3::S3Config,
        /// Keep the pictures in the data folder instead of a bucket (for
        /// development and tests only).
        #[arg(long, env = "CHUMMER_DEV_DISK_MEDIA")]
        dev_disk_media: bool,
    },
    /// Copy the pictures an older server kept in its data folder to the
    /// S3 bucket (each read back and checked). The folder's copies stay
    /// until you remove them.
    MigrateMedia {
        #[command(flatten)]
        data: Data,
        #[command(flatten)]
        s3: s3::S3Config,
    },
    /// Print the setup key.
    SetupKey {
        #[command(flatten)]
        data: Data,
        /// Make a new one (the old one stops working; admins stay admins).
        #[arg(long)]
        new: bool,
    },
    /// Print the campaigns and admins.
    Status {
        #[command(flatten)]
        data: Data,
    },
    /// Copy the whole data folder (campaigns, history, keys) into a new
    /// dated folder. Safe while the server runs: files are replaced
    /// whole, and a log's last record cut off mid-write is skipped when
    /// read back. The copy holds the admins' and invites' keys: keep it
    /// private.
    Backup {
        #[command(flatten)]
        data: Data,
        /// Where the dated folder goes (default: the current folder).
        #[arg(long, default_value = ".")]
        out: PathBuf,
    },
    /// Write every character of a campaign, as it is now, as a .chumrs
    /// file (chummer-rs opens them; they convert to Chummer5a's .chum5).
    Export {
        #[command(flatten)]
        data: Data,
        /// The campaign: its id or its name.
        #[arg(long)]
        campaign: String,
        #[arg(long)]
        out: PathBuf,
    },
}

/// Copies the blobs in the campaigns' folders (`campaigns/<id>/blobs/`)
/// to `media`, each read back and checked. Returns (copied, there
/// already).
fn migrate_media(dir: &Path, media: &dyn chummer_sync::media::MediaStore) -> Result<(usize, usize)> {
    let (mut copied, mut there) = (0, 0);
    for e in std::fs::read_dir(dir.join("campaigns")).with_context(|| format!("no campaigns in {}", dir.display()))?.flatten() {
        let Ok(id) = e.file_name().to_string_lossy().parse::<chummer_net::invite::CampaignId>() else { continue };
        let blobs = e.path().join("blobs");
        let have: std::collections::BTreeSet<_> = media.list(&id)?.into_iter().map(|(b, _)| b).collect();
        let store = chummer_core::blob::Store::new(&blobs);
        for (b, _) in chummer_sync::media::files_in(&blobs) {
            if have.contains(&b) {
                there += 1;
                continue;
            }
            let bytes = store.get(&b).with_context(|| format!("{id}: picture {b} is damaged"))?;
            media.put(&id, &b, &bytes)?;
            anyhow::ensure!(media.get(&id, &b)?.as_deref() == Some(bytes.as_slice()), "{id}: picture {b} did not read back the same");
            copied += 1;
        }
    }
    Ok((copied, there))
}

/// Copies folder `from` into `to` (made), every file and subfolder.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<u64> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            n += copy_dir(&e.path(), &target)?;
        } else {
            std::fs::copy(e.path(), &target)?;
            n += 1;
        }
    }
    Ok(n)
}

/// A file name for `name` (no path separators), unique in `taken`.
fn file_name(name: &str, taken: &mut Vec<String>) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let base = if clean.trim().is_empty() { "character".to_owned() } else { clean.trim().to_owned() };
    let mut out = base.clone();
    let mut k = 2;
    while taken.contains(&out) {
        out = format!("{base} {k}");
        k += 1;
    }
    taken.push(out.clone());
    out
}

#[derive(clap::Args)]
struct Data {
    /// The server's folder (campaigns, keys, settings presets).
    #[arg(long, env = "CHUMMER_DATA")]
    data: Option<PathBuf>,
}

impl Data {
    fn dir(&self) -> Result<PathBuf> {
        match &self.data {
            Some(d) => Ok(d.clone()),
            None => chummer_core::paths::data_root().map(|d| d.join("server")).context("no data folder: pass --data"),
        }
    }
}

fn engine(dir: &Path) -> Result<Arc<Engine>> {
    let e = Engine::load().context("could not load the game data (set CHUMMER_RESOURCES to the resources folder)")?;
    Ok(Arc::new(e.with_settings_dir(Some(Server::settings_dir(dir)))?))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = term => {}
    }
    tracing::info!("stopping: saving every campaign");
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into())).init();
    match Args::parse().cmd {
        Cmd::Serve { listen, data, setup_key, s3, dev_disk_media } => {
            let dir = data.dir()?;
            let server = if dev_disk_media {
                tracing::warn!("pictures are kept in the data folder (--dev-disk-media): for development only");
                Server::open(&dir, engine(&dir)?, setup_key)
            } else {
                let media = s3::S3Media::new(&s3).map_err(|e| {
                    anyhow::anyhow!(
                        "{e}.\nPictures and files are kept in an S3-compatible bucket (AWS S3, MinIO, Garage, R2): set the variables above (the compose file of this release runs a MinIO and sets them). Upgrading from a server that kept them in its data folder: see \"Upgrading to delta.11\" in docs/authority-server.md (https://github.com/shamblashini/chummer-rs/blob/delta/docs/authority-server.md), then run `chummer-authority migrate-media`.\nFor development only, --dev-disk-media keeps them in the data folder."
                    )
                })?;
                media.ensure_bucket().map_err(|e| anyhow::anyhow!("the media store: {e}"))?;
                tracing::info!("pictures kept in {media:?}");
                Server::open_with_media(&dir, engine(&dir)?, setup_key, Arc::new(media))
            }
            .with_context(|| format!("could not open {}", dir.display()))?;
            // AI assistants reach the notes vault here (`/mcp`), with the
            // keys GMs make in the app.
            server.enable_ai();
            let listener = tokio::net::TcpListener::bind(listen).await.with_context(|| format!("could not listen on {listen}"))?;
            tracing::info!("chummer-rs authority server {} listening on {listen} (data in {})", env!("CARGO_PKG_VERSION"), dir.display());
            if server.admins().is_empty() {
                tracing::info!("No admin yet. In chummer-rs, add this server with its address and the setup key: {}", server.setup_key());
            }
            server.serve(listener, shutdown_signal()).await?;
        }
        Cmd::MigrateMedia { data, s3 } => {
            let dir = data.dir()?;
            let media = s3::S3Media::new(&s3).map_err(|e| anyhow::anyhow!(e))?;
            let n = migrate_media(&dir, &media)?;
            println!("Copied {} picture(s) to the bucket ({} there already).", n.0, n.1);
        }
        Cmd::SetupKey { data, new } => {
            let dir = data.dir()?;
            if new {
                let _ = std::fs::remove_file(dir.join("setup-key"));
            }
            let s = Server::open(&dir, engine(&dir)?, None)?;
            println!("{}", s.setup_key());
        }
        Cmd::Status { data } => {
            let dir = data.dir()?;
            let s = Server::open(&dir, engine(&dir)?, None)?;
            println!("Server {} (data in {})", s.id(), dir.display());
            let admins = s.admins();
            if admins.is_empty() {
                println!("No admin yet. Setup key: {}", s.setup_key());
            }
            for a in admins {
                println!("Admin: {} ({})", a.name, a.device.fmt_short());
            }
            for c in s.campaigns() {
                let sum = c.summary();
                println!("Campaign {} \"{}\": {} character(s), {} player(s)", sum.id, sum.name, sum.characters, sum.players);
            }
        }
        Cmd::Backup { data, out } => {
            let dir = data.dir()?;
            anyhow::ensure!(dir.is_dir(), "no server folder at {}", dir.display());
            let stamp = chummer_core::chargen::iso_from_unix(chummer_core::campaign::now_ms() / 1000).replace([':', 'T'], "-");
            let target = out.join(format!("chummer-authority-backup-{stamp}"));
            anyhow::ensure!(!target.starts_with(&dir), "the backup cannot go inside the server folder");
            let n = copy_dir(&dir, &target).with_context(|| format!("could not copy into {}", target.display()))?;
            println!("Copied {n} file(s) to {}", target.display());
        }
        Cmd::Export { data, campaign, out } => {
            let dir = data.dir()?;
            let e = engine(&dir)?;
            let s = Server::open(&dir, e.clone(), None)?;
            let hub = s
                .campaigns()
                .into_iter()
                .find(|c| {
                    let sum = c.summary();
                    sum.id.to_string() == campaign || sum.name.eq_ignore_ascii_case(&campaign)
                })
                .with_context(|| format!("no campaign \"{campaign}\" (`status` lists them)"))?;
            std::fs::create_dir_all(&out)?;
            let a = hub.authority();
            let mut taken = Vec::new();
            for id in a.characters().cloned().collect::<Vec<_>>() {
                let Some(ch) = a.character(&id) else { continue };
                let mut ch = ch.clone();
                let path = out.join(format!("{}.{}", file_name(&ch.display_name(), &mut taken), chummer_core::chumrs::EXTENSION));
                e.save(&mut ch, &path).with_context(|| format!("could not write {}", path.display()))?;
                println!("{}", path.display());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_folder_defaults() {
        let d = Data { data: Some("/srv/chummer".into()) };
        assert_eq!(d.dir().unwrap(), PathBuf::from("/srv/chummer"));
        let none = Data { data: None };
        assert!(none.dir().unwrap().ends_with(format!("{}/server", chummer_brand::APP)));
    }

    #[test]
    fn arguments() {
        let a = Args::try_parse_from(["chummer-authority", "serve", "--listen", "127.0.0.1:9000", "--data", "/d"]).unwrap();
        assert!(matches!(a.cmd, Cmd::Serve { listen, .. } if listen.port() == 9000));
        assert!(Args::try_parse_from(["chummer-authority", "setup-key", "--new"]).is_ok());
        assert!(Args::try_parse_from(["chummer-authority", "export", "--campaign", "Seattle", "--out", "/tmp/x"]).is_ok());
        assert!(Args::try_parse_from(["chummer-authority", "backup"]).is_ok());
    }

    #[test]
    fn setup_key_is_kept_and_renewed() {
        let dir = tempfile::tempdir().unwrap();
        let e = engine(dir.path()).unwrap();
        let a = Server::open(dir.path(), e.clone(), None).unwrap().setup_key().to_owned();
        assert_eq!(Server::open(dir.path(), e.clone(), None).unwrap().setup_key(), a, "kept");
        assert_eq!(a.len(), 23);
        std::fs::remove_file(dir.path().join("setup-key")).unwrap();
        assert_ne!(Server::open(dir.path(), e.clone(), None).unwrap().setup_key(), a, "renewed");
        assert_eq!(Server::open(dir.path(), e, Some("mine".into())).unwrap().setup_key(), "mine");
    }
}
