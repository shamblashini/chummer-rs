//! Online campaigns in the app: the device key, the campaigns this app
//! has joined (as a player, or as the GM of a campaign on a server), the
//! authority servers the GM manages, a server run inside the app, and the
//! Join and Online Settings windows. The GM screen's online side is in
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
use chummer_sync::server::Server;
use chummer_sync::{PlayerConfig, PlayerSession};
use eframe::egui::{self, RichText};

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

/// The server running inside this app.
pub struct LocalServer {
    pub server: Server,
    /// Where players reach it (for invite links).
    pub url: ServerUrl,
    /// Where this app reaches it.
    pub local_url: ServerUrl,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
}

pub struct Online {
    rt: tokio::runtime::Runtime,
    pub settings: OnlineSettings,
    secret: Option<SecretKey>,
    pub joined: Vec<JoinedCampaign>,
    list: JoinedList,
    dir: Option<PathBuf>,
    pub show_settings: bool,
    form: SettingsForm,
    /// The Join window, when open: the link and the name to join with.
    pub join: Option<(String, String)>,
    pub error: Option<String>,
    pub local: Option<LocalServer>,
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

/// The local IP address other machines on the network reach this one at
/// (no packet is sent: a UDP socket is only pointed somewhere).
pub fn lan_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified())
}

impl Online {
    pub fn new() -> Online {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("chummer-net").enable_all().build().expect("a tokio runtime");
        let dir = chummer_sync::joined::dir();
        let list = dir.as_deref().map(JoinedList::load).unwrap_or_default();
        Online { rt, settings: OnlineSettings::load(), secret: None, joined: Vec::new(), list, dir, show_settings: false, form: SettingsForm::default(), join: None, error: None, local: None }
    }

    /// The runtime, for entering it on another thread.
    pub fn handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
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
        !self.joined.is_empty() || self.local.is_some()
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

    /// Ends every session and the local server (at exit).
    pub fn shutdown(&mut self) {
        for c in self.joined.drain(..) {
            let _ = c.session.save();
            c.session.close();
        }
        self.stop_local_server();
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

    /// Starts the server inside this app (its folder in the data root),
    /// with this device as its admin. Players on the same network reach it
    /// at the machine's address; from the internet, only with a port
    /// forwarded or a tunnel.
    pub fn start_local_server(&mut self, engine: &Arc<Engine>) -> Result<ServerUrl, String> {
        if let Some(l) = &self.local {
            return Ok(l.local_url.clone());
        }
        let dir = chummer_core::paths::data_root().ok_or("no data folder")?.join("server");
        let server = Server::open(&dir, engine.clone(), None).map_err(|e| format!("Could not open the server folder {}: {e}", dir.display()))?;
        let me = self.secret()?.public();
        server.add_admin(me, &self.name_or("GM")).map_err(|e| e.to_string())?;
        let port = self.settings.local_port.unwrap_or(chummer_net::config::DEFAULT_PORT);
        // The port stays the same (it is in the links players have):
        // another program on it is an error, not a reason to move.
        let listener = self.rt.block_on(tokio::net::TcpListener::bind(("0.0.0.0", port))).map_err(|e| format!("Could not listen for players on port {port} ({e}). Is another server running on this computer? Choose another port in Online Settings."))?;
        let (stop, rx) = tokio::sync::oneshot::channel::<()>();
        self.rt.spawn(server.clone().serve(listener, async move {
            let _ = rx.await;
        }));
        let host = lan_address().map_or_else(|| "127.0.0.1".to_owned(), |ip| ip.to_string());
        let public = if self.settings.local_url.trim().is_empty() { format!("http://{host}:{port}") } else { self.settings.local_url.trim().to_owned() };
        let url: ServerUrl = public.parse().map_err(|e| format!("{e}"))?;
        let local_url: ServerUrl = format!("http://127.0.0.1:{port}").parse().map_err(|e| format!("{e}"))?;
        self.local = Some(LocalServer { server, url: url.clone(), local_url: local_url.clone(), stop: Some(stop) });
        Ok(local_url)
    }

    /// Whether the server in this app hosts campaign `id` (its folder is
    /// in the app's server folder).
    pub fn local_server_has(&self, id: &chummer_net::invite::CampaignId) -> bool {
        chummer_core::paths::data_root().is_some_and(|d| d.join("server").join("campaigns").join(id.to_string()).is_dir())
    }

    pub fn stop_local_server(&mut self) {
        if let Some(mut l) = self.local.take() {
            if let Some(s) = l.stop.take() {
                let _ = s.send(());
            }
            l.server.save_all();
        }
    }

    /// The address players use for a server this app reaches at `url`
    /// (the local server's network address; else `url` itself).
    pub fn public_url(&self, url: &ServerUrl) -> ServerUrl {
        match &self.local {
            Some(l) if l.local_url == *url => l.url.clone(),
            _ => url.clone(),
        }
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
                    chummer_sync::Event::Error(e) => *status = Some((e, true)),
                    chummer_sync::Event::Admin(chummer_sync::msg::AdminReply::Reverted { .. }) => *status = Some((lang.tr("Done: the character changed back."), false)),
                    _ => {}
                }
            }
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
            crate::workspace::dialog::fit(ctx, egui::Window::new(lang.tr("Join Campaign")).id(egui::Id::new("join_campaign")).open(&mut open).collapsible(false), egui::vec2(560.0, 300.0), egui::vec2(360.0, 180.0), true).show(ctx, |ui| {
                ui.label(lang.tr("Paste the invite link your GM sent you:"));
                ui.add(egui::TextEdit::singleline(&mut link).hint_text("https://…/join/…").desired_width(f32::INFINITY));
                let parsed = link.trim().parse::<InviteLink>();
                if let (Err(e), false) = (&parsed, link.trim().is_empty()) {
                    ui.colored_label(ui.visuals().error_fg_color, e.to_string());
                }
                if let Ok(l) = &parsed {
                    ui.weak(lang.tr_fmt("Campaign server: {0}", &[&l.server.host()]));
                }
                ui.horizontal(|ui| {
                    ui.label(lang.tr("Your name"));
                    ui.add(egui::TextEdit::singleline(&mut name).hint_text(lang.tr("Shown to your GM")).desired_width(220.0));
                });
                ui.weak(lang.tr("The GM sees this name. Your characters live on the campaign's server and save there by themselves; changes made offline are sent when you are back online."));
                ui.weak(lang.tr("An invite link is for one player: the first device that joins with it keeps it."));
                ui.horizontal(|ui| {
                    let ready = parsed.is_ok() && !name.trim().is_empty();
                    if crate::theme::primary_button_enabled(ui, ready, lang.tr("Join")).on_disabled_hover_text(lang.tr("Paste an invite link and enter your name")).clicked() {
                        match self.join(&link, &name, engine) {
                            Ok(_) => {
                                *status = Some((lang.tr("Joined. Your characters appear on the start screen once the GM gives them to you."), false));
                                keep = false;
                            }
                            Err(e) => *status = Some((e, true)),
                        }
                    }
                    if ui.button(lang.tr("Cancel")).clicked() {
                        keep = false;
                    }
                });
            });
            if open && keep {
                self.join = Some((link, name));
            }
        }
        if self.show_settings {
            if !self.form.loaded {
                self.form.name = self.settings.name.clone();
                self.form.ca_files = self.settings.ca_files.clone();
                self.form.loaded = true;
            }
            let mut open = true;
            crate::workspace::dialog::fit(ctx, egui::Window::new(lang.tr("Online Settings")).id(egui::Id::new("online_settings")).open(&mut open), egui::vec2(640.0, 600.0), egui::vec2(380.0, 240.0), true).show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, true]).show(ui, |ui| self.settings_ui(ui, engine, lang));
            });
            if !open {
                self.show_settings = false;
                self.form = SettingsForm::default();
            }
        }
    }

    fn settings_ui(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, lang: &Language) {
        if let Some(Some(p)) = crate::bg::take::<Option<PathBuf>>(PEM_DIALOG) {
            self.form.ca_files.push(p);
        }
        egui::Grid::new("online_settings_grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(lang.tr("Your name"));
            ui.add(egui::TextEdit::singleline(&mut self.form.name).hint_text(lang.tr("Shown to your GM")).desired_width(260.0));
            ui.end_row();
            ui.label(lang.tr("Device id"));
            match self.secret() {
                Ok(k) => {
                    let id = k.public().to_string();
                    ui.horizontal(|ui| {
                        ui.monospace(&id[..16]).on_hover_text(&id);
                        if ui.small_button(lang.tr("Copy")).on_hover_text(lang.tr("This device's identity in campaigns")).clicked() {
                            ui.ctx().copy_text(id.clone());
                        }
                    });
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
            }
            ui.end_row();
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang.tr("Your servers")).strong());
            let info = ui.add(egui::Button::new(crate::theme::glyph("ℹ")).frame(false)).on_hover_text(lang.tr("What an authority server is and how to run one (opens the guide in your browser)"));
            if info.clicked() {
                if let Err(e) = crate::open::open(SERVER_GUIDE_URL) {
                    self.error = Some(format!("{SERVER_GUIDE_URL}: {e}"));
                }
            }
        });
        ui.weak(lang.tr("GMs only. Campaigns run on an authority server you set up once (a container on your server, or this app). Add it here with its address and setup key; then put campaigns on it from the GM screen."));
        let mut remove = None;
        for (i, s) in self.settings.servers.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(s.title()).strong());
                ui.monospace(s.url.as_str());
                if ui.small_button("×").on_hover_text(lang.tr("Forget this server (its campaigns stay on it)")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.settings.servers.remove(i);
            let _ = self.settings.save();
        }
        let busy = crate::bg::busy(CLAIM_JOB);
        egui::Grid::new("online_add_server").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(lang.tr("Address"));
            ui.add(egui::TextEdit::singleline(&mut self.form.add.0).hint_text("https://chummer.example.org").desired_width(300.0));
            ui.end_row();
            ui.label(lang.tr("Setup key"));
            ui.add(egui::TextEdit::singleline(&mut self.form.add.1).hint_text(lang.tr("Printed by the server on its first start")).desired_width(300.0));
            ui.end_row();
            ui.label(lang.tr("Name"));
            ui.add(egui::TextEdit::singleline(&mut self.form.add.2).hint_text(lang.tr("Optional")).desired_width(300.0));
            ui.end_row();
        });
        let ready = !busy && self.form.add.0.trim().parse::<ServerUrl>().is_ok() && !self.form.add.1.trim().is_empty();
        ui.horizontal(|ui| {
            if ui.add_enabled(ready, egui::Button::new(lang.tr("Add server"))).clicked() {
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
        ui.add_space(8.0);
        ui.label(RichText::new(lang.tr("A server in this app")).strong());
        ui.weak(lang.tr("For a game on your local network, or to try things out: the app hosts your campaigns while it runs. Players elsewhere need the port forwarded (or a tunnel)."));
        match &self.local {
            Some(l) => {
                ui.horizontal(|ui| {
                    widgets_dot(ui);
                    ui.label(lang.tr_fmt("Running at {0}", &[&l.url.as_str()]));
                });
                if ui.button(lang.tr("Stop")).clicked() {
                    self.stop_local_server();
                }
            }
            None => {
                ui.horizontal(|ui| {
                    ui.label(lang.tr("Port"));
                    let mut port = self.settings.local_port.unwrap_or(chummer_net::config::DEFAULT_PORT);
                    if ui.add(egui::DragValue::new(&mut port).range(1024..=65535)).changed() {
                        self.settings.local_port = Some(port);
                        let _ = self.settings.save();
                    }
                });
                if ui.button(lang.tr("Start the server")).clicked() {
                    self.form.message = Some(match self.start_local_server(engine) {
                        Ok(_) => (lang.tr("The server runs. Put a campaign on it from the GM screen (This computer)."), false),
                        Err(e) => (e, true),
                    });
                }
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new(lang.tr("Trusted certificates")).strong());
        ui.weak(lang.tr("For a server with a private or self-signed certificate: its certificate (.pem)."));
        let mut remove = None;
        for (i, f) in self.form.ca_files.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.monospace(f.display().to_string());
                if ui.small_button("×").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.form.ca_files.remove(i);
        }
        if ui.button(lang.tr("Add certificate…")).clicked() {
            crate::bg::dialog(ui.ctx(), PEM_DIALOG, || rfd::FileDialog::new().add_filter("PEM", &["pem", "crt"]).add_filter("All files", &["*"]).pick_file());
        }
        ui.separator();
        if let Some((m, err)) = &self.form.message {
            if *err {
                ui.colored_label(ui.visuals().error_fg_color, m);
            } else {
                ui.label(m);
            }
        }
        if ui.add(crate::theme::primary_button(ui, lang.tr("Save"))).clicked() {
            let mut s = self.settings.clone();
            s.name = self.form.name.trim().to_owned();
            s.ca_files = self.form.ca_files.clone();
            self.form.message = Some(match s.tls().and_then(|_| s.save().map_err(|e| format!("Could not save: {e}"))) {
                Err(e) => (e, true),
                Ok(()) => {
                    self.settings = s;
                    (lang.tr("Saved."), false)
                }
            });
        }
    }
}

fn widgets_dot(ui: &mut egui::Ui) {
    let ws = crate::theme::ws(ui);
    crate::workspace::widgets::dot(ui, ws.primary, 7.0);
}
