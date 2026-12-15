//! Pictures of online boards: downloaded from the campaign's server when a
//! board shows one this computer does not have, uploaded when this user
//! adds one (`GET`/`HEAD`/`PUT /blob/<campaign>/<hash>`, with a token from
//! the session).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use chummer_core::blob::{BlobId, Store};
use chummer_sync::PlayerSession;
use eframe::egui;

/// How long to wait before trying a picture again after a failure.
const RETRY: f64 = 10.0;

#[derive(Default)]
struct State {
    token: Option<(String, u64)>,
    busy: HashSet<BlobId>,
    /// Pictures the server has (checked or uploaded).
    on_server: HashSet<BlobId>,
    retry_at: HashMap<BlobId, f64>,
    /// Why the last transfer failed, not shown yet ([`BlobSync::problem`]).
    problem: Option<String>,
    /// The last problem shown (the same one is not shown again).
    shown: Option<String>,
}

/// One session's picture transfers. Cheap to clone.
#[derive(Clone, Default)]
pub struct BlobSync {
    state: Arc<Mutex<State>>,
}

fn http(session: &PlayerSession) -> Result<reqwest::Client, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder().use_preconfigured_tls((*session.tls()).clone()).connect_timeout(std::time::Duration::from_secs(20)).build().map_err(|e| e.to_string())
}

fn url(session: &PlayerSession, id: Option<&BlobId>) -> String {
    let base = format!("{}/blob/{}", session.server().as_str(), session.campaign_id());
    match id {
        Some(id) => format!("{base}/{id}"),
        None => base,
    }
}

impl BlobSync {
    /// Fetch what `want` lacks here; upload what `mine` (pictures this
    /// user added) lacks on the server. Call every frame; work runs in the
    /// background.
    pub fn tick(&self, ctx: &egui::Context, session: &PlayerSession, want: &[BlobId], mine: &[BlobId]) {
        let Some(store) = Store::user() else { return };
        let now = ctx.input(|i| i.time);
        let mut st = self.state.lock().expect("blob sync");
        let mut down: Vec<BlobId> = Vec::new();
        for id in want {
            if !store.has(id) && !st.busy.contains(id) && st.retry_at.get(id).is_none_or(|t| now >= *t) {
                down.push(id.clone());
            }
        }
        let mut up: Vec<BlobId> = Vec::new();
        for id in mine {
            if store.has(id) && !st.on_server.contains(id) && !st.busy.contains(id) && st.retry_at.get(id).is_none_or(|t| now >= *t) {
                up.push(id.clone());
            }
        }
        if down.is_empty() && up.is_empty() {
            return;
        }
        for id in down.iter().chain(&up) {
            st.busy.insert(id.clone());
        }
        drop(st);
        let me = self.clone();
        let s = session.clone();
        let ctx = ctx.clone();
        session.run(async move {
            let result = me.transfer(&s, &store, &down, &up).await;
            let now = ctx.input(|i| i.time);
            let mut st = me.state.lock().expect("blob sync");
            for id in down.iter().chain(&up) {
                st.busy.remove(id);
            }
            match result {
                Ok(failed) => {
                    for id in failed {
                        st.retry_at.insert(id, now + RETRY);
                    }
                }
                Err(e) => {
                    eprintln!("chummer-rs: pictures: {e}");
                    st.problem = Some(format!("Pictures: {e}"));
                    for id in down.iter().chain(&up) {
                        st.retry_at.insert(id.clone(), now + RETRY);
                    }
                }
            }
            drop(st);
            ctx.request_repaint();
        });
    }

    /// A picture transfer that failed since the last call, with the
    /// server's reason (each different one once): for the status line.
    pub fn problem(&self) -> Option<String> {
        let mut st = self.state.lock().expect("blob sync");
        let p = st.problem.take()?;
        if st.shown.as_ref() == Some(&p) {
            return None;
        }
        st.shown = Some(p.clone());
        Some(p)
    }

    /// Whether `id` is known to be on the server (checked or uploaded).
    pub fn on_server(&self, id: &BlobId) -> bool {
        self.state.lock().expect("blob sync").on_server.contains(id)
    }

    async fn token(&self, session: &PlayerSession) -> Result<String, String> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if let Some((t, exp)) = self.state.lock().expect("blob sync").token.clone() {
            if exp > now + 60 {
                return Ok(t);
            }
        }
        let (t, exp) = session.blob_token().await?;
        self.state.lock().expect("blob sync").token = Some((t.clone(), exp));
        Ok(t)
    }

    /// Returns the pictures that failed.
    async fn transfer(&self, session: &PlayerSession, store: &Store, down: &[BlobId], up: &[BlobId]) -> Result<Vec<BlobId>, String> {
        let client = http(session)?;
        let token = self.token(session).await?;
        let mut failed = Vec::new();
        let problem = |what: String| {
            eprintln!("chummer-rs: {what}");
            self.state.lock().expect("blob sync").problem = Some(what);
        };
        for id in down {
            let r = client.get(url(session, Some(id))).bearer_auth(&token).send().await;
            match r {
                Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                    Ok(b) if chummer_core::blob::BlobId::of(&b) == *id => {
                        if let Err(e) = store.put(&b) {
                            problem(format!("A picture could not be kept on this computer: {e}"));
                            failed.push(id.clone());
                        }
                    }
                    Ok(_) => {
                        problem("A picture from the server arrived damaged; trying again.".into());
                        failed.push(id.clone());
                    }
                    Err(e) => {
                        problem(format!("A picture's download broke off: {e}"));
                        failed.push(id.clone());
                    }
                },
                Ok(resp) => {
                    problem(format!("The server would not send a picture: {}", resp.status()));
                    failed.push(id.clone());
                }
                Err(e) => {
                    problem(format!("A picture could not be downloaded: {e}"));
                    failed.push(id.clone());
                }
            }
        }
        for id in up {
            // Already there (another device, or before): nothing to send.
            let there = client.head(url(session, Some(id))).bearer_auth(&token).send().await.is_ok_and(|r| r.status().is_success());
            if !there {
                let Some(bytes) = store.get(id) else { continue };
                let mb = bytes.len() as f64 / 1_048_576.0;
                match client.put(url(session, None)).bearer_auth(&token).body(bytes).send().await {
                    Ok(r) if r.status().is_success() => {}
                    Ok(r) => {
                        // 413 from a proxy in front of the server: its upload limit.
                        let hint = if r.status() == reqwest::StatusCode::PAYLOAD_TOO_LARGE { " (a proxy in front of the server may limit uploads: allow at least 50 MB)" } else { "" };
                        problem(format!("The server refused a picture of {mb:.1} MB: {}{hint}", r.status()));
                        failed.push(id.clone());
                        continue;
                    }
                    Err(e) => {
                        problem(format!("A picture of {mb:.1} MB could not be uploaded: {e}"));
                        failed.push(id.clone());
                        continue;
                    }
                }
            }
            self.state.lock().expect("blob sync").on_server.insert(id.clone());
        }
        Ok(failed)
    }
}

/// The pings to show on `scene`: those received (from the session) and
/// this user's own (`mine`: where, when in Unix ms), as (where, seconds
/// ago, who).
pub fn pings(session: Option<&PlayerSession>, scene: chummer_core::campaign::SceneId, mine: &[([f64; 2], i64)], now: i64) -> Vec<([f64; 2], f64, String)> {
    let mut out: Vec<([f64; 2], f64, String)> = mine.iter().map(|(w, t)| (*w, (now - t) as f64 / 1000.0, String::new())).filter(|p| p.1 < 3.0).collect();
    if let Some(r) = session.and_then(|s| s.try_replica()) {
        out.extend(r.pings().iter().filter(|(p, t)| p.scene == scene && p.pull.is_none() && now - t < 3000).map(|(p, t)| (p.at, (now - t) as f64 / 1000.0, p.who.clone())));
    }
    out
}
