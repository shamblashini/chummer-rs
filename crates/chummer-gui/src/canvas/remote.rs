//! Pictures of online boards: downloaded from the campaign's server when a
//! board shows one this computer does not have, uploaded when this user
//! adds one (`GET`/`HEAD`/`PUT /blob/<campaign>/<hash>`, with a token from
//! the session).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use chummer_core::blob::{BlobId, Store};
use chummer_sync::PlayerSession;
use eframe::egui;

/// How many pictures move at once (each its own request on one kept
/// connection).
const AT_ONCE: usize = 4;

/// How long to wait before trying a picture again after its `n`th
/// failure in a row: soon at first (a picture asked for a moment before
/// its upload finished), then less often.
fn retry_after(n: u32) -> f64 {
    (0.5 * f64::from(1u32 << n.min(5))).min(15.0)
}

#[derive(Default)]
struct State {
    token: Option<(String, u64)>,
    /// One client for every transfer: its connections are kept open.
    client: Option<reqwest::Client>,
    busy: HashSet<BlobId>,
    /// Pictures the server has (checked or uploaded).
    on_server: HashSet<BlobId>,
    retry_at: HashMap<BlobId, f64>,
    /// Failures in a row, by picture.
    failures: HashMap<BlobId, u32>,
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

/// Which way a picture goes.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Down,
    Up,
}

impl BlobSync {
    /// Fetch what `want` lacks here; upload what `mine` (pictures this
    /// user added) lacks on the server. Call every frame; work runs in the
    /// background, [`AT_ONCE`] pictures at a time (uploads first: others
    /// are waiting for them).
    pub fn tick(&self, ctx: &egui::Context, session: &PlayerSession, want: &[BlobId], mine: &[BlobId]) {
        let Some(store) = Store::user() else { return };
        let now = ctx.input(|i| i.time);
        let mut st = self.state.lock().expect("blob sync");
        let free = AT_ONCE.saturating_sub(st.busy.len());
        if free == 0 {
            return;
        }
        let due = |st: &State, id: &BlobId| !st.busy.contains(id) && st.retry_at.get(id).is_none_or(|t| now >= *t);
        let mut work: Vec<(BlobId, Way)> = Vec::new();
        for id in mine {
            if work.len() < free && store.has(id) && !st.on_server.contains(id) && due(&st, id) && !work.iter().any(|(w, _)| w == id) {
                work.push((id.clone(), Way::Up));
            }
        }
        for id in want {
            if work.len() < free && !store.has(id) && due(&st, id) && !work.iter().any(|(w, _)| w == id) {
                work.push((id.clone(), Way::Down));
            }
        }
        for (id, _) in &work {
            st.busy.insert(id.clone());
        }
        drop(st);
        for (id, way) in work {
            let me = self.clone();
            let s = session.clone();
            let ctx = ctx.clone();
            let store = store.clone();
            session.run(async move {
                let result = me.transfer(&s, &store, &id, way).await;
                let now = ctx.input(|i| i.time);
                let mut st = me.state.lock().expect("blob sync");
                st.busy.remove(&id);
                match result {
                    Ok(()) => {
                        st.failures.remove(&id);
                        st.retry_at.remove(&id);
                    }
                    Err(e) => {
                        let n = st.failures.entry(id.clone()).or_insert(0);
                        *n += 1;
                        let wait = retry_after(*n);
                        st.retry_at.insert(id.clone(), now + wait);
                        // A picture not there yet is no problem to show
                        // while it is tried again soon.
                        if let Some(e) = e {
                            eprintln!("chummer-rs: pictures: {e}");
                            st.problem = Some(e);
                        }
                    }
                }
                drop(st);
                if way == Way::Down {
                    // Shown at once, not at the next look for missing ones.
                    if let Ok(mut images) = super::images::Images::of(&ctx).lock() {
                        images.arrived(&id);
                    }
                }
                ctx.request_repaint();
            });
        }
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

    fn client(&self, session: &PlayerSession) -> Result<reqwest::Client, String> {
        let mut st = self.state.lock().expect("blob sync");
        if let Some(c) = &st.client {
            return Ok(c.clone());
        }
        let c = http(session)?;
        st.client = Some(c.clone());
        Ok(c)
    }

    /// One picture down or up. `Err(None)`: not there yet (tried again
    /// soon, nothing to show); `Err(Some(why))`: a problem to show.
    async fn transfer(&self, session: &PlayerSession, store: &Store, id: &BlobId, way: Way) -> Result<(), Option<String>> {
        let client = self.client(session).map_err(Some)?;
        let token = self.token(session).await.map_err(Some)?;
        match way {
            Way::Down => {
                let resp = client.get(url(session, Some(id))).bearer_auth(&token).send().await.map_err(|e| Some(format!("A picture could not be downloaded: {e}")))?;
                if resp.status() == reqwest::StatusCode::NOT_FOUND {
                    // Its upload may not have finished yet.
                    return Err(None);
                }
                if !resp.status().is_success() {
                    return Err(Some(format!("The server would not send a picture: {}", resp.status())));
                }
                let b = resp.bytes().await.map_err(|e| Some(format!("A picture's download broke off: {e}")))?;
                if BlobId::of(&b) != *id {
                    return Err(Some("A picture from the server arrived damaged; trying again.".into()));
                }
                store.put(&b).map_err(|e| Some(format!("A picture could not be kept on this computer: {e}")))?;
                Ok(())
            }
            Way::Up => {
                // Already there (another device, or before): nothing to send.
                let there = client.head(url(session, Some(id))).bearer_auth(&token).send().await.is_ok_and(|r| r.status().is_success());
                if !there {
                    let Some(bytes) = store.get(id) else { return Ok(()) };
                    let mb = bytes.len() as f64 / 1_048_576.0;
                    match client.put(url(session, None)).bearer_auth(&token).body(bytes).send().await {
                        Ok(r) if r.status().is_success() => {}
                        Ok(r) => {
                            // 413 from a proxy in front of the server: its upload limit.
                            let hint = if r.status() == reqwest::StatusCode::PAYLOAD_TOO_LARGE { " (a proxy in front of the server may limit uploads: allow at least 50 MB)" } else { "" };
                            return Err(Some(format!("The server refused a picture of {mb:.1} MB: {}{hint}", r.status())));
                        }
                        Err(e) => return Err(Some(format!("A picture of {mb:.1} MB could not be uploaded: {e}"))),
                    }
                }
                self.state.lock().expect("blob sync").on_server.insert(id.clone());
                Ok(())
            }
        }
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
