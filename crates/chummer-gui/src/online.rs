//! Online campaigns in the app: the device key, the campaigns this app
//! has joined (as a player, or as the GM of a campaign on a server), the
//! authority servers the GM manages, and the Join and Online Settings
//! windows. The GM screen's online side is in
//! `gm_screen::online`.
//!
//! Networking runs on a tokio runtime owned by [`Online`]; the UI thread
//! only calls synchronous methods (edits are applied locally and sent by
//! background tasks) and repaints twice a second while anything is online
//! so arriving changes show.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_net::client::Connection;
use chummer_net::config::{OnlineSettings, SERVER_GUIDE_URL};
use chummer_net::invite::{CampaignId, InviteLink, ServerUrl};
use chummer_net::wire::ServerRequest;
use chummer_net::SecretKey;
use chummer_sync::joined::{Joined, JoinedList};
use chummer_sync::{PlayerConfig, PlayerSession};
use eframe::egui::{self, RichText};

use crate::workspace::{dialog, icons, widgets};

/// The Online Settings window's certificate dialog (`bg`).
const PEM_DIALOG: &str = "dialog:pem";

/// The Add server job (`bg`).
pub const CLAIM_JOB: &str = "online:claim-server";

/// How often a session tries the server again while not connected.
pub const PLAYER_SYNC_EVERY: Duration = Duration::from_secs(30);

/// A joined campaign with its running session.
pub struct JoinedCampaign {
    pub key: String,
    pub session: PlayerSession,
    /// This app is the campaign's GM (opened from the GM screen).
    pub gm: bool,
}

impl JoinedCampaign {
    pub fn name(&self) -> String {
        let named = self.session.try_replica().and_then(|r| r.membership().map(|m| m.campaign_name.clone())).filter(|n| !n.trim().is_empty());
        match named {
            Some(n) => n,
            None => format!("Campaign {}", &self.key[..8.min(self.key.len())]),
        }
    }
}

pub struct Online {
    rt: tokio::runtime::Runtime,
    pub settings: OnlineSettings,
    secret: Option<SecretKey>,
    pub joined: Vec<JoinedCampaign>,
    list: JoinedList,
    dir: Option<PathBuf>,
    /// Asks for the Settings page's Online part (set where no `App` is
    /// at hand; `App::settings_requests`).
    pub show_settings: bool,
    form: SettingsForm,
    /// The Join window, when open: the link and the name to join with.
    pub join: Option<(String, String)>,
    pub error: Option<String>,
    /// The campaign just joined (its key): the app shows it.
    pub just_joined: Option<String>,
    /// The server in this app (the GM's local campaigns), once started;
    /// its folder (tests: one per app).
    host: Option<crate::campaign_host::CampaignHost>,
    host_dir: Option<PathBuf>,
    /// The players' characters: the newest version looked at for news
    /// (what the GM gave them), and whether to look again.
    news: std::collections::BTreeMap<(String, chummer_sync::CharacterId), (Option<u64>, bool)>,
}

#[derive(Default)]
struct SettingsForm {
    loaded: bool,
    name: String,
    ca_files: Vec<PathBuf>,
    /// Add server: address, setup key, name.
    add: (String, String, String),
    message: Option<(String, bool)>,
}

impl Online {
    pub fn new() -> Online {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("chummer-net").enable_all().build().expect("a tokio runtime");
        let dir = chummer_sync::joined::dir();
        let list = dir.as_deref().map(JoinedList::load).unwrap_or_default();
        Online { rt, settings: OnlineSettings::load(), secret: None, joined: Vec::new(), list, dir, show_settings: false, form: SettingsForm::default(), join: None, error: None, just_joined: None, host: None, host_dir: crate::campaign_host::default_dir(), news: Default::default() }
    }

    /// The runtime, for entering it on another thread.
    pub fn handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    /// A device key of its own (tests: each app is a device of its own,
    /// with no shared key file to race for).
    #[cfg(test)]
    pub(crate) fn set_secret(&mut self, s: SecretKey) {
        self.secret = Some(s);
    }

    /// The server in this app's folder (tests: one of their own; `None`:
    /// none, a local campaign does not open).
    #[cfg(test)]
    pub(crate) fn set_host_dir(&mut self, dir: Option<PathBuf>) {
        self.host = None;
        self.host_dir = dir;
    }

    /// The server in this app's rolling copies (each frame).
    pub fn host_tick(&mut self) {
        if let Some(h) = self.host.as_mut() {
            h.tick();
        }
    }

    /// The server in this app's folder (tests).
    #[cfg(test)]
    pub(crate) fn host_dir(&self) -> Option<PathBuf> {
        self.host_dir.clone()
    }

    /// The server in this app (started on first use), for the GM's local
    /// campaigns.
    pub fn host(&mut self, engine: &Arc<Engine>) -> Result<&crate::campaign_host::CampaignHost, String> {
        if self.host.is_none() {
            let dir = self.host_dir.clone().ok_or("no folder for the campaign server")?;
            let me = self.secret()?.public();
            self.host = Some(crate::campaign_host::CampaignHost::start(&dir, engine, me, &self.rt.handle().clone())?);
        }
        Ok(self.host.as_ref().expect("started"))
    }

    /// The server in this app, when running.
    #[cfg(test)]
    pub fn running_host(&self) -> Option<&crate::campaign_host::CampaignHost> {
        self.host.as_ref()
    }

    /// This device's key (made on first use).
    pub fn secret(&mut self) -> Result<SecretKey, String> {
        if let Some(s) = &self.secret {
            return Ok(s.clone());
        }
        let s = chummer_net::identity::load_or_create_default().map_err(|e| format!("Could not load the device key: {e}"))?;
        self.secret = Some(s.clone());
        Ok(s)
    }

    /// The name the player chose (empty until they pick one; never the
    /// computer's account name, which would be shared with the GM).
    pub fn display_name(&self) -> String {
        self.settings.name.trim().to_owned()
    }

    fn name_or(&self, fallback: &str) -> String {
        let n = self.display_name();
        if n.is_empty() {
            fallback.to_owned()
        } else {
            n
        }
    }

    /// Whether anything online is running (the UI then repaints now and
    /// then).
    pub fn active(&self) -> bool {
        !self.joined.is_empty()
    }

    /// Starts the sessions of the joined campaigns (at app start). The
    /// GM's campaigns start when the GM screen opens them.
    pub fn start_joined(&mut self, engine: &Arc<Engine>) {
        let list: Vec<Joined> = self.list.campaigns.iter().filter(|j| !j.gm).cloned().collect();
        for j in list {
            if let Err(e) = self.open_session(&j, engine) {
                self.error = Some(e);
            }
        }
    }

    fn open_session(&mut self, j: &Joined, engine: &Arc<Engine>) -> Result<usize, String> {
        let key = j.key();
        if let Some(i) = self.joined.iter().position(|c| c.key == key) {
            return Ok(i);
        }
        let link = j.link().ok_or("not a valid invite link")?;
        let secret = self.secret()?;
        let dir = self.dir.clone().ok_or("no user config directory found")?;
        let mut cfg = PlayerConfig::new(self.name_or(if j.gm { "GM" } else { "Player" }), link);
        cfg.path = Some(JoinedList::replica_path(&dir, j));
        cfg.tls = self.settings.tls()?;
        let session = {
            let _s = crate::trace::span("session start (replica load)");
            let _g = self.rt.enter();
            PlayerSession::new(secret, engine.clone(), cfg).map_err(|e| e.to_string())?
        };
        self.rt.spawn(session.clone().keep_synced(PLAYER_SYNC_EVERY));
        self.joined.push(JoinedCampaign { key, session, gm: j.gm });
        Ok(self.joined.len() - 1)
    }

    /// File → Join Campaign: joins with `link`.
    pub fn join(&mut self, link: &str, name: &str, engine: &Arc<Engine>) -> Result<usize, String> {
        let link: InviteLink = link.trim().parse().map_err(|e| format!("{e}"))?;
        if !name.trim().is_empty() && name.trim() != self.settings.name {
            self.settings.name = name.trim().to_owned();
            let _ = self.settings.save();
        }
        if self.joined.iter().any(|c| c.gm && c.key == link.campaign.to_string()) {
            return Err("This is your own campaign (you are its GM): open it from the GM screen.".into());
        }
        let j = self.list.add(&link);
        self.save_list();
        // Joining again with a new link replaces the old session.
        if let Some(i) = self.joined.iter().position(|c| c.key == j.key()) {
            self.joined.remove(i).session.close();
        }
        self.open_session(&j, engine)
    }

    /// The GM's session of the campaign at `link` (started on first use).
    pub fn gm_session(&mut self, link: &InviteLink, engine: &Arc<Engine>) -> Result<PlayerSession, String> {
        let key = link.campaign.to_string();
        if let Some(c) = self.joined.iter().find(|c| c.key == key) {
            return Ok(c.session.clone());
        }
        // The server in this app (a port of its own each start): not kept
        // in the list of joined campaigns.
        let host = link.server.host();
        if matches!(host.rsplit_once(':').map_or(host, |(h, _)| h), "127.0.0.1" | "localhost" | "[::1]") {
            let j = chummer_sync::joined::Joined { link: link.to_string(), name: String::new(), gm: true };
            let i = self.open_session(&j, engine)?;
            return Ok(self.joined[i].session.clone());
        }
        let mut j = self.list.add(link);
        if !j.gm {
            j.gm = true;
            if let Some(e) = self.list.campaigns.iter_mut().find(|x| x.key() == key) {
                e.gm = true;
            }
        }
        self.save_list();
        let i = self.open_session(&j, engine)?;
        Ok(self.joined[i].session.clone())
    }

    /// Closes the GM's session of a campaign (the GM screen closed it).
    /// Forgets this app's copy of campaign `key` (its replica file: the
    /// characters and changes not sent): the campaign was put back from a
    /// backup, the next session starts from the server's.
    pub fn forget_copy(&mut self, key: &str) {
        if let Some(i) = self.joined.iter().position(|c| c.key == key) {
            self.joined.remove(i).session.close();
        }
        if let Some(dir) = &self.dir {
            for ext in ["replica", "replica.outbox", "replica.rolls"] {
                let _ = std::fs::remove_file(dir.join(format!("{key}.{ext}")));
            }
        }
    }

    pub fn close_gm_session(&mut self, campaign: &CampaignId) {
        let key = campaign.to_string();
        if let Some(i) = self.joined.iter().position(|c| c.gm && c.key == key) {
            let c = self.joined.remove(i);
            let _ = c.session.save();
            c.session.close();
        }
    }

    /// Forgets a campaign; its local copy file stays. The settings
    /// presets the campaign shared are gone.
    pub fn leave(&mut self, i: usize) {
        let c = self.joined.remove(i);
        c.session.forget_presets();
        c.session.close();
        self.list.remove(&c.key);
        self.save_list();
    }

    fn save_list(&mut self) {
        if let Some(d) = &self.dir {
            if let Err(e) = self.list.save(d) {
                self.error = Some(format!("Could not save the campaign list: {e}"));
            }
        }
    }

    /// Ends every session (at exit).
    pub fn shutdown(&mut self) {
        for c in self.joined.drain(..) {
            let _ = c.session.save();
            c.session.close();
        }
        // The server in this app saves its campaigns and stops.
        self.host = None;
    }

    // ----- servers -----

    /// Connects to `url` as this device (for the server's administration).
    pub fn connect_job(&mut self, url: ServerUrl) -> Result<impl std::future::Future<Output = Result<Connection, String>> + Send + 'static, String> {
        let secret = self.secret()?;
        let tls = self.settings.tls()?;
        Ok(async move { Connection::connect(&url, &secret, tls).await.map(|(c, _)| c).map_err(|e| e.to_string()) })
    }

    /// Adds a server: claims it with its setup key (on a background job,
    /// [`CLAIM_JOB`]; the answer is the server to save).
    pub fn claim_server(&mut self, url: &str, setup_key: &str, label: &str) -> Result<(), String> {
        let url: ServerUrl = url.parse().map_err(|e| format!("{e}"))?;
        let connect = self.connect_job(url.clone())?;
        let (key, name, label, rt) = (setup_key.trim().to_owned(), self.name_or("GM"), label.trim().to_owned(), self.handle());
        crate::bg::run(CLAIM_JOB, "Adding the server…", move || -> Result<(ServerUrl, String), String> {
            rt.block_on(async move {
                let c = connect.await?;
                if !c.is_admin() {
                    c.server_request(ServerRequest::Claim { setup_key: key, name }).await.map_err(|e| e.to_string())?;
                }
                Ok((url, label))
            })
        });
        Ok(())
    }

    /// A finished [`Online::claim_server`]: the server is saved.
    pub fn take_claimed(&mut self) -> Option<Result<String, String>> {
        let r = crate::bg::take::<Result<(ServerUrl, String), String>>(CLAIM_JOB)?;
        Some(r.and_then(|(url, label)| {
            self.settings.add_server(url.clone(), &label);
            self.settings.save().map_err(|e| format!("Could not save the settings: {e}"))?;
            Ok(url.to_string())
        }))
    }



    // ----- windows -----

    /// The Join Campaign and Online Settings windows.
    pub fn windows(&mut self, ctx: &egui::Context, engine: &Arc<Engine>, lang: &Language, status: &mut crate::pdf_ui::Status) {
        if self.active() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        if let Some(e) = self.error.take() {
            *status = Some((e, true));
        }
        // What players' sessions have to say (the GM's are read by the GM
        // screen).
        for c in self.joined.iter().filter(|c| !c.gm) {
            for ev in c.session.events() {
                match ev {
                    chummer_sync::Event::Updated(id) => {
                        self.news.entry((c.key.clone(), id)).or_default().1 = true;
                    }
                    chummer_sync::Event::Error(e) => *status = Some((e, true)),
                    chummer_sync::Event::Admin(chummer_sync::msg::AdminReply::Reverted { stayed: names, .. }) => {
                        let done = lang.tr("Done: the character changed back.");
                        *status = Some((chummer_sync::stayed(&names).map_or(done.clone(), |s| format!("{done} {s}")), false));
                    }
                    _ => {}
                }
            }
        }
        // What the GM gave them, or let them find out.
        for ((key, id), (seen, look)) in self.news.iter_mut().filter(|(_, n)| n.1) {
            let Some(r) = self.joined.iter().find(|c| c.key == *key).and_then(|c| c.session.try_replica()) else { continue };
            *look = false;
            let me = r.me();
            let mut newest = seen.unwrap_or(0);
            for f in r.feed().iter().filter(|f| f.character == *id && f.rejected.is_none()) {
                let Some(v) = f.version else { continue };
                newest = newest.max(v);
                // (Not what was there when the app started.)
                if seen.is_none_or(|s| v <= s) || Some(f.author) == me {
                    continue;
                }
                let who = &f.character_name;
                if let Some(what) = f.text.strip_prefix("Received ") {
                    *status = Some((lang.tr_fmt("{0} got {1}", &[who, &what]), false));
                } else if let Some(what) = f.text.strip_prefix("Found out about ") {
                    *status = Some((lang.tr_fmt("{0} found out about {1}", &[who, &what]), false));
                }
            }
            *seen = Some(newest);
        }
        if let Some(r) = self.take_claimed() {
            self.form.message = Some(match r {
                Ok(url) => (lang.tr_fmt("Added {0}. You are its admin: put campaigns on it from the GM screen.", &[&url]), false),
                Err(e) => (e, true),
            });
            self.form.add = Default::default();
        }
        if let Some((mut link, mut name)) = self.join.take() {
            let mut open = true;
            let mut keep = true;
            dialog::window(ctx, "join_campaign", &lang.tr("Join Campaign"), &mut open, egui::vec2(560.0, 300.0), false, |ui| {
                ui.label(lang.tr("Paste the invite link your GM sent you:"));
                let width = ui.available_width();
                widgets::text_field(ui, &mut link, "https://…/join/…", width);
                let parsed = link.trim().parse::<InviteLink>();
                if let (Err(e), false) = (&parsed, link.trim().is_empty()) {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                }
                if let Ok(l) = &parsed {
                    ui.weak(lang.tr_fmt("Campaign server: {0}", &[&l.server.host()]));
                }
                ui.horizontal(|ui| {
                    ui.label(lang.tr("Your name"));
                    widgets::text_field(ui, &mut name, &lang.tr("Shown to your GM"), 220.0);
                });
                ui.weak(lang.tr("The GM sees this name. Your characters live on the campaign's server and save there by themselves; changes made offline are sent when you are back online."));
                ui.weak(lang.tr("An invite link is for one player: the first device that joins with it keeps it."));
                ui.horizontal(|ui| {
                    let ready = parsed.is_ok() && !name.trim().is_empty();
                    if crate::theme::primary_button_enabled(ui, ready, lang.tr("Join")).on_disabled_hover_text(lang.tr("Paste an invite link and enter your name")).clicked() {
                        match self.join(&link, &name, engine) {
                            Ok(i) => {
                                *status = Some((lang.tr("Joined. Chat here; your characters show on the right once the GM gives you one or you bring one."), false));
                                self.just_joined = self.joined.get(i).map(|c| c.key.clone());
                                keep = false;
                            }
                            Err(e) => *status = Some((e, true)),
                        }
                    }
                    if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                        keep = false;
                    }
                });
            });
            if open && keep {
                self.join = Some((link, name));
            }
        }
    }

    /// The Settings page's Online part (the form is read from the
    /// settings when first shown; Save checks the certificates first).
    pub fn settings_page(&mut self, ui: &mut egui::Ui, lang: &Language) {
        if !self.form.loaded {
            self.form.name = self.settings.name.clone();
            self.form.ca_files = self.settings.ca_files.clone();
            self.form.loaded = true;
        }
        self.settings_ui(ui, lang);
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui, lang: &Language) {
        if let Some(Some(p)) = crate::bg::take::<Option<PathBuf>>(PEM_DIALOG) {
            self.form.ca_files.push(p);
            self.keep_form();
        }
        ui.horizontal(|ui| {
            widgets::form_label(ui, &lang.tr("Your name"));
            if widgets::text_field(ui, &mut self.form.name, &lang.tr("Shown to your GM"), 300.0).changed() {
                self.keep_form();
            }
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(widgets::overline(&lang.tr("Your servers"), &crate::theme::ws(ui)));
            let info = widgets::icon_button(ui, icons::INFO, 22.0).on_hover_text(lang.tr("What an authority server is and how to run one (opens the guide in your browser)"));
            if info.clicked() {
                if let Err(e) = crate::open::open(SERVER_GUIDE_URL) {
                    self.error = Some(format!("{SERVER_GUIDE_URL}: {e}"));
                }
            }
        });
        ui.weak(lang.tr("GMs only. Campaigns run on an authority server you set up once (see the guide). Add it here with its address and setup key; new campaigns are then made on it."));
        let mut remove = None;
        for (i, s) in self.settings.servers.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(s.title()).strong());
                ui.monospace(s.url.as_str());
                if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Forget this server (its campaigns stay on it)")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.settings.servers.remove(i);
            let _ = self.settings.save();
        }
        let busy = crate::bg::busy(CLAIM_JOB);
        let form = &mut self.form.add;
        for (label, field, hint) in [
            (lang.tr("Address"), &mut form.0, "https://chummer.example.org".to_owned()),
            (lang.tr("Setup key"), &mut form.1, lang.tr("Printed by the server on its first start")),
            (lang.tr("Name"), &mut form.2, lang.tr("Optional")),
        ] {
            ui.horizontal(|ui| {
                widgets::form_label(ui, &label);
                widgets::text_field(ui, field, &hint, 300.0);
            });
        }
        let ready = !busy && self.form.add.0.trim().parse::<ServerUrl>().is_ok() && !self.form.add.1.trim().is_empty();
        ui.horizontal(|ui| {
            if ui.add_enabled_ui(ready, |ui| widgets::button(ui, Some(icons::PLUS), &lang.tr("Add server"), widgets::Look::Secondary, 26.0)).inner.clicked() {
                let (u, k, l) = self.form.add.clone();
                self.form.message = None;
                if let Err(e) = self.claim_server(&u, &k, &l) {
                    self.form.message = Some((e, true));
                }
            }
            if busy {
                ui.spinner();
            }
        });
        if let Some((m, err)) = &self.form.message {
            if *err {
                ui.colored_label(ui.visuals().error_fg_color, m);
            } else {
                ui.label(m);
            }
        }
        ui.add_space(12.0);
        ui.label(widgets::overline(&lang.tr("Trusted certificates"), &crate::theme::ws(ui)));
        ui.weak(lang.tr("For a server with a private or self-signed certificate: its certificate (.pem)."));
        let mut remove = None;
        for (i, f) in self.form.ca_files.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.monospace(f.display().to_string());
                if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Remove")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.form.ca_files.remove(i);
            self.keep_form();
        }
        if widgets::button(ui, Some(icons::FILE_PLUS), &lang.tr("Add certificate…"), widgets::Look::Secondary, 26.0).clicked() {
            crate::bg::dialog(ui.ctx(), PEM_DIALOG, || rfd::FileDialog::new().add_filter("PEM", &["pem", "crt"]).add_filter("All files", &["*"]).pick_file());
        }
    }

    /// Save the name and the certificates as they are in the form (kept
    /// in the form when a certificate cannot be read: the message says why).
    fn keep_form(&mut self) {
        let mut s = self.settings.clone();
        s.name = self.form.name.trim().to_owned();
        s.ca_files = self.form.ca_files.clone();
        self.form.message = match s.tls().and_then(|_| s.save().map_err(|e| format!("Could not save: {e}"))) {
            Err(e) => Some((e, true)),
            Ok(()) => {
                self.settings = s;
                None
            }
        };
    }
}

