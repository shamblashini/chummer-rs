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
//! ```
//!
//! The setup key is printed on the first start (and kept in
//! `<data>/setup-key`); the GM enters it in the app once, which makes
//! their device the server's admin. See `docs/authority-server.md`.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
        Cmd::Serve { listen, data, setup_key } => {
            let dir = data.dir()?;
            let server = Server::open(&dir, engine(&dir)?, setup_key).with_context(|| format!("could not open {}", dir.display()))?;
            let listener = tokio::net::TcpListener::bind(listen).await.with_context(|| format!("could not listen on {listen}"))?;
            tracing::info!("chummer-rs authority server {} listening on {listen} (data in {})", env!("CARGO_PKG_VERSION"), dir.display());
            if server.admins().is_empty() {
                tracing::info!("No admin yet. In chummer-rs, add this server with its address and the setup key: {}", server.setup_key());
            }
            server.serve(listener, shutdown_signal()).await?;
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
