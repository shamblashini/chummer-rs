//! What the user sets for online campaigns (`online.json` in the config
//! folder): their name, the authority servers they manage, and extra
//! trusted certificates.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::invite::ServerUrl;

/// The guide to authority servers (what one is, how to run one), opened
/// from the app.
pub const SERVER_GUIDE_URL: &str = "https://github.com/shamblashini/chummer-rs/blob/delta/docs/authority-server.md";

/// The port `chummer-authority serve` listens on by default.
pub const DEFAULT_PORT: u16 = 7470;

/// An authority server this app is an admin of (the GM's servers).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedServer {
    pub url: ServerUrl,
    /// The user's name for it; empty: the host.
    #[serde(default)]
    pub label: String,
}

impl SavedServer {
    pub fn title(&self) -> String {
        if self.label.trim().is_empty() {
            self.url.host().to_owned()
        } else {
            self.label.clone()
        }
    }
}

/// Kept as `online.json` in the config folder, shared by the app and
/// `chummer-authority`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineSettings {
    /// Shown to the GM and the other players.
    pub name: String,
    /// Authority servers this app has been made an admin of (with the
    /// server's setup key).
    pub servers: Vec<SavedServer>,
    /// PEM files with extra trusted certificates, for servers with a
    /// private or self-signed certificate.
    pub ca_files: Vec<PathBuf>,
    /// The port of the server run inside the app (default [`DEFAULT_PORT`]).
    pub local_port: Option<u16>,
    /// The address players reach the app's server at (default: this
    /// machine's network address and the port).
    pub local_url: String,
}

/// File name of [`OnlineSettings`] in the config directory.
pub const SETTINGS_FILE: &str = "online.json";

impl OnlineSettings {
    pub fn default_path() -> Option<PathBuf> {
        crate::identity::config_dir().map(|d| d.join(SETTINGS_FILE))
    }

    /// The saved settings; defaults when there are none.
    pub fn load() -> OnlineSettings {
        Self::default_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = Self::default_path().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no user config directory found"))?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(p, serde_json::to_string_pretty(self).expect("serialises"))
    }

    /// Adds `url` to the saved servers (once).
    pub fn add_server(&mut self, url: ServerUrl, label: &str) {
        match self.servers.iter_mut().find(|s| s.url == url) {
            Some(s) => {
                if !label.trim().is_empty() {
                    s.label = label.trim().to_owned();
                }
            }
            None => self.servers.push(SavedServer { url, label: label.trim().to_owned() }),
        }
    }

    /// The TLS settings for `wss://` servers: the usual web roots and the
    /// certificates in [`OnlineSettings::ca_files`].
    pub fn tls(&self) -> Result<Arc<rustls::ClientConfig>, String> {
        let mut extra = Vec::new();
        for f in &self.ca_files {
            extra.extend(read_pem_certs(f)?);
        }
        tls_config(&extra)
    }
}

/// A rustls client configuration trusting the web roots and `extra`
/// certificates (DER).
pub fn tls_config(extra: &[Vec<u8>]) -> Result<Arc<rustls::ClientConfig>, String> {
    let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    for der in extra {
        roots.add(rustls::pki_types::CertificateDer::from(der.clone())).map_err(|e| format!("a trusted certificate is not usable: {e}"))?;
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// The certificates (DER) in a PEM file.
pub fn read_pem_certs(path: &Path) -> Result<Vec<Vec<u8>>, String> {
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::CertificateDer;
    let certs = CertificateDer::pem_file_iter(path).and_then(|it| it.collect::<Result<Vec<_>, _>>()).map_err(|e| format!("{}: {e}", path.display()))?;
    if certs.is_empty() {
        return Err(format!("{}: no certificate in the file", path.display()));
    }
    Ok(certs.into_iter().map(|c| c.to_vec()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_kept_once() {
        let mut s = OnlineSettings::default();
        s.add_server("https://a.example".parse().unwrap(), "");
        s.add_server("https://a.example/".parse().unwrap(), "Home");
        assert_eq!(s.servers.len(), 1);
        assert_eq!(s.servers[0].title(), "Home");
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<OnlineSettings>(&json).unwrap(), s);
        // Settings of the relay era load (their fields are ignored).
        let old: OnlineSettings = serde_json::from_str(r#"{"name":"Anna","relays":["https://r"],"port":7}"#).unwrap();
        assert_eq!(old.name, "Anna");
        assert!(tls_config(&[]).is_ok());
    }
}
