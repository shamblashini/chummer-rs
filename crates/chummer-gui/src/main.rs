#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! chummer-rs desktop application.

mod ai_ui;
mod app_io;
mod autosave;
mod backups;
mod bg;
mod book_viewer;
mod cutouts;
mod books_ui;
mod campaign_host;
mod browser;
mod canvas;
mod combat;
mod citymap;
mod cjk;
mod clipboard_keys;
mod campaign_ui;
mod career_ui;
mod combo;
mod dice_anim;
mod dice_ui;
mod doc;
mod drug_ui;
mod gm_screen;
mod gm_ui;
mod history_ui;
mod improvement_ui;
mod init_adjust;
mod initiative;
mod lifestyle_ui;
mod magic_ui;
mod memo;
mod metatype_ui;
mod item_editor;
mod lang_notice;
mod online;
mod pdf_ui;
mod knowledge_ui;
mod notes_ui;
mod knowledge_sync;
mod prefs;
mod relationships_ui;
mod rules_help;
mod turn_helper;
mod play_ui;
mod ruleset_ui;
mod pets;
mod safety;
mod settings_ui;
mod settings_defs;
mod settings_page;
mod setup_ui;
mod theme;
mod trace;
mod frame_cap;
mod tree_table;
mod ux;
mod open;
mod update;
mod view;
mod wizard;
mod workspace;
#[cfg(test)]
mod tr_coverage;
#[cfg(test)] mod ui_tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use chummer_core::data;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::sources::SourcebookLibrary;
use eframe::egui;

use view::CharacterView;

const RECENT_KEY: &str = "recent_files";
/// The space shown when the app closed (`App::ws_space_saved`).
const SPACE_KEY: &str = "last_space";
const LANG_KEY: &str = "language";
const MAX_RECENT: usize = 10;
const ROSTER_KEY: &str = "roster_folders";

/// The non-character MDI tabs (Chummer's "Master Index" and "Character
/// Roster").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Home {
    MasterIndex,
    Roster,
    /// The open campaign's GM screen (`gm_screen`).
    Campaign,
    /// A joined campaign's overview (its key's [`workspace::space_key`]).
    Joined(u64),
    /// The Settings page (`settings_page`).
    Settings,
}

/// What the MDI tab strip selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mdi {
    Home(Home),
    Character(usize),
}

pub(crate) enum Pending {
    CloseTab(usize),
    Quit,
    /// Quitting with changes the servers have not taken yet (how many).
    Unsent(usize),
}

struct App {
    engine: Arc<Engine>,
    lang: Language,
    lang_dir: PathBuf,
    languages: Vec<(String, String)>,
    views: Vec<CharacterView>,
    active: usize,
    /// A home tab in front of the characters, if one is selected.
    home: Option<Home>,
    show_dice: bool,
    /// Each local character's autosave (`autosave`), by view.
    autosave: std::collections::HashMap<u64, autosave::Entry>,
    /// The Dice Roller's chat (its composer, the pool builder, typed
    /// lines).
    dice_chat: gm_screen::chat::ChatState,
    /// The Knowledge window (definitions and rules).
    show_knowledge: bool,
    knowledge: knowledge_ui::KnowledgeWindow,
    /// The knowledge base between the GM and the campaigns' players.
    knowledge_sync: knowledge_sync::KnowledgeSync,
    show_initiative: bool,
    show_print: bool,
    show_export: bool,
    export_format: String,
    roster_folders: Vec<PathBuf>,
    roster: Vec<chummer_core::roster::Entry>,
    print_sheet: String,
    print_notes: bool,
    initiative: initiative::Tracker,
    settings_editor: settings_ui::SettingsEditor,
    wizard: Option<wizard::Wizard>,
    /// The engine's settings presets as last seen ([`Engine::settings_rev`]):
    /// open characters resolve theirs again when it moves.
    settings_rev: u64,
    critter: Option<gm_ui::CritterWizard>,
    /// The open campaign, shown as the GM Screen tab.
    gm: Option<gm_screen::GmScreen>,
    /// The New Campaign dialog, while open: the name, and the server to
    /// make it on (`None`: this computer only).
    new_campaign_form: Option<(String, Option<chummer_net::invite::ServerUrl>)>,
    pdfs: SourcebookLibrary,
    sources_window: pdf_ui::SourcesWindow,
    books_view: books_ui::BooksView,
    book: book_viewer::BookViewer,
    browser: browser::DataBrowser,
    dice: dice_ui::DiceRoller,
    recent: Vec<PathBuf>,
    status: Option<(String, bool)>,
    pending: Option<Pending>,
    allow_close: bool,
    updater: update::Updater,
    /// The theme (View → Appearance).
    appearance: theme::Appearance,
    /// Online campaigns: the network node, joined campaigns, settings.
    online: online::Online,
    /// The Workspace layout's state.
    ws: workspace::Workspace,
    /// For starting background jobs (`bg`) outside a frame.
    ctx: egui::Context,
    /// Loads, saves and file dialogs in flight (`app_io`).
    io: app_io::Io,
    /// Crash recovery, backups, first-start setup, preferences (`ux`).
    ux: ux::Ux,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, engine: Engine, files: Vec<PathBuf>, tab: Option<view::Tab>, theme_arg: Option<theme::ThemeKind>, join: Option<String>) -> Self {
        let mut appearance = theme::load_appearance();
        if let Some(k) = theme_arg {
            appearance = appearance.with_kind(k);
        }
        theme::apply(&cc.egui_ctx, &theme::Theme::of(appearance.kind()));
        // The UI size chosen on the Settings page.
        if let Some(z) = settings_page::saved_scale() {
            cc.egui_ctx.set_zoom_factor(z);
        }
        bg::set_context(&cc.egui_ctx);
        cc.egui_ctx.add_plugin(clipboard_keys::ClipboardKeys::default());
        let lang_dir = data::resource_dir("lang").unwrap_or_default();
        let storage = cc.storage;
        let code = storage.and_then(|s| s.get_string(LANG_KEY)).unwrap_or_else(|| "en-us".into());
        if cjk::needs(&code) {
            cjk::want(&cc.egui_ctx, &code);
        }
        let recent = storage
            .and_then(|s| s.get_string(RECENT_KEY))
            .map(|s| s.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect())
            .unwrap_or_default();
        let sources_window = pdf_ui::SourcesWindow::new(&engine.store);
        let books_view = books_ui::BooksView::new(&engine.store);
        let mut app = App {
            show_knowledge: false,
            knowledge: Default::default(),
            knowledge_sync: Default::default(),
            show_initiative: false,
            show_print: false,
            show_export: false,
            export_format: "JSON".into(),
            roster_folders: Vec::new(),
            roster: Vec::new(),
            print_sheet: chummer_core::print::DEFAULT_SHEET.to_owned(),
            print_notes: false,
            initiative: Default::default(),
            settings_editor: settings_ui::SettingsEditor::new(),
            wizard: None,
            settings_rev: 0,
            critter: None,
            gm: None,
            new_campaign_form: None,
            pdfs: SourcebookLibrary::load(),
            sources_window,
            books_view,
            book: Default::default(),
            engine: Arc::new(engine),
            lang: Language::load(&lang_dir, &code),
            languages: Language::available(&lang_dir),
            lang_dir,
            views: Vec::new(),
            active: 0,
            home: None,
            show_dice: false,
            autosave: Default::default(),
            dice_chat: Default::default(),
            browser: Default::default(),
            dice: Default::default(),
            recent,
            status: None,
            pending: None,
            allow_close: false,
            updater: update::Updater::start(&cc.egui_ctx),
            appearance,
            online: online::Online::new(),
            ws: Default::default(),
            ctx: cc.egui_ctx.clone(),
            io: Default::default(),
            ux: Default::default(),
        };
        app.online.start_joined(&app.engine);
        if let Some(link) = join {
            app.online.join = Some((link, app.online.display_name()));
        }
        app.roster_folders = storage
            .and_then(|s| s.get_string(ROSTER_KEY))
            .map(|s| s.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect())
            .unwrap_or_default();
        app.rescan_roster();
        if let Some(t) = storage.and_then(|s| s.get_string(workspace::POPOUTS_KEY)) {
            app.ws.pops.restore(&t);
        }
        if let Some(t) = storage.and_then(|s| s.get_string(gm_screen::chat::FOLDS_KEY)) {
            gm_screen::chat::load_folds(&t);
        }
        app.ws.chat_folded = storage.and_then(|s| s.get_string(workspace::CHAT_FOLD_KEY)).and_then(|t| t.parse::<bool>().ok());
        app.ws.campaign_chat_folded = storage.and_then(|s| s.get_string(workspace::CAMPAIGN_CHAT_FOLD_KEY)).is_some_and(|t| t == "true");
        if let Some(t) = storage.and_then(|s| s.get_string(workspace::GM_TABS_KEY)) {
            app.ws.gm_tabs = workspace::GmTabs::from_text(&t);
        }
        if let Some(t) = storage.and_then(|s| s.get_string(workspace::GM_RECENT_KEY)) {
            app.ws.gm_recent = t.split(',').filter_map(gm_screen::drawer::GmPage::from_code).collect();
        }
        app.io.start_tab = tab;
        app.io.startup = true;
        let asked_files = !files.is_empty();
        for f in files {
            app.open(&f);
        }
        // Back where the user was: the last campaign (unless files were
        // asked for on the command line).
        if !asked_files && app.io.start_tab.is_none() {
            if let Some(s) = storage.and_then(|s| s.get_string(SPACE_KEY)) {
                app.ws_space_restore(&s);
            }
        }
        app.io.startup = app.io.has_loads();
        app.ux_start(storage.and_then(|s| s.get_string(LANG_KEY)).is_some(), theme_arg.is_some());
        app
    }

    /// View → Appearance: switch the theme, and remember it.
    fn set_appearance(&mut self, ctx: &egui::Context, a: theme::Appearance) {
        self.appearance = a;
        theme::apply(ctx, &theme::Theme::of(a.kind()));
        if let Err(e) = theme::save_appearance(&a) {
            self.status = Some((format!("Could not save the theme choice: {e}"), true));
        }
    }

    /// Guided creation on or off, for every open character and new ones.
    fn set_guided(&mut self, on: bool) {
        view::save_guided_preference(on);
        for v in &mut self.views {
            v.set_guided(on);
        }
    }

    fn remember(&mut self, path: &Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(MAX_RECENT);
    }

    fn close_tab(&mut self, idx: usize, force: bool) {
        if idx >= self.views.len() {
            return;
        }
        if let Some(id) = self.views[idx].campaign_member.filter(|_| self.gm.is_some()) {
            // A campaign member: its changes stay in the GM screen.
            let doc = self.views.remove(idx).into_doc();
            if let Some(gm) = self.gm.as_mut() {
                gm.give_back(id, doc);
            }
            self.removed_before_active(idx);
            self.home = Some(Home::Campaign);
            return;
        } else {
            // A local character: its changes are written now; asked only
            // when that fails (or for a character with no file yet that
            // cannot get one).
            if self.views[idx].ch().dirty && !force && !self.autosave_flush(Some(idx)) {
                self.pending = Some(Pending::CloseTab(idx));
                return;
            }
            self.views.remove(idx);
        }
        self.removed_before_active(idx);
        if self.views.is_empty() {
            self.home = Some(Home::Roster);
        }
    }

    /// After the view at `idx` was removed: the same character stays in
    /// front (the one after it when the front one was removed).
    fn removed_before_active(&mut self, idx: usize) {
        if idx < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.views.len().saturating_sub(1));
    }

    /// The character in front, if any.
    fn current(&self) -> Option<usize> {
        (self.home.is_none() && self.active < self.views.len()).then_some(self.active)
    }

    fn mdi(&self) -> Mdi {
        match (self.home, self.current()) {
            (None, Some(i)) => Mdi::Character(i),
            (Some(h), _) => Mdi::Home(h),
            (None, None) => Mdi::Home(Home::Roster),
        }
    }

    fn select(&mut self, m: Mdi) {
        match m {
            Mdi::Home(h) => self.home = Some(h),
            Mdi::Character(i) => {
                self.active = i;
                self.home = None;
            }
        }
    }

    /// File → New Campaign: asks for the name and the server.
    fn new_campaign(&mut self) {
        if !self.close_campaign(false) {
            return;
        }
        self.new_campaign_form = Some((self.lang.tr("New Campaign"), self.online.settings.servers.first().map(|s| s.url.clone())));
    }

    /// Makes campaign `name`, saved in the Campaigns folder; on `server`,
    /// it is put online there at once.
    fn create_campaign(&mut self, name: &str, server: Option<chummer_net::invite::ServerUrl>) {
        if !self.close_campaign(false) {
            return;
        }
        let name = if name.trim().is_empty() { self.lang.tr("New Campaign") } else { name.trim().to_owned() };
        // It runs on the server in this app (a file in the Campaigns
        // folder names it: Open Campaign and the recent list open it);
        // on `server`, it moves there at once.
        let gm = gm_screen::GmScreen::new_campaign(&name);
        let file = gm_screen::campaign_file_for(&name).and_then(|p| gm.campaign.save(&p).map(|()| p).map_err(|e| e.to_string()));
        match file {
            Ok(p) => self.open_campaign(&p),
            Err(e) => {
                self.status = Some((e, true));
                return;
            }
        }
        if let Some(url) = server {
            let App { gm, online, engine, views, status, .. } = self;
            if let Some(gm) = gm.as_mut() {
                if let Err(e) = gm.put_online(online, engine, views, url) {
                    *status = Some((format!("Could not put the campaign online: {e}"), true));
                }
            }
        }
    }

    /// The New Campaign dialog.
    fn new_campaign_dialog(&mut self, ctx: &egui::Context) {
        let Some((mut name, mut pick)) = self.new_campaign_form.take() else { return };
        let lang = &self.lang;
        let servers = &self.online.settings.servers;
        let (mut create, mut cancel, mut settings) = (false, false, false);
        workspace::dialog::modal(ctx, "new_campaign", 460.0, |ui| {
            let ws = theme::ws(ui);
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.label(egui::RichText::new(lang.tr("New Campaign")).font(workspace::widgets::bold(16.0)).color(ws.text));
            workspace::dialog::caption(ui, &lang.tr("Name"));
            let r = workspace::dialog::text_input(ui, &mut name, "", ui.available_width());
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                create = true;
            }
            ui.add_space(4.0);
            workspace::dialog::caption(ui, &lang.tr("Where it runs"));
            for s in servers {
                if ui.radio(pick.as_ref() == Some(&s.url), format!("{}  ({})", s.title(), s.url)).clicked() {
                    pick = Some(s.url.clone());
                }
            }
            if ui.radio(pick.is_none(), lang.tr("Only on this computer")).clicked() {
                pick = None;
            }
            let note = match (&pick, servers.is_empty()) {
                (Some(_), _) => lang.tr("Players join with invite links you make on the GM screen. Their characters live on the server, save there by themselves, and every change shows here."),
                (None, true) => lang.tr("No server yet: the campaign stays here (encounters, initiative, NPCs, rolls). To invite players, add your server in Settings → Online; you can put the campaign online later."),
                (None, false) => lang.tr("The campaign stays here; you can put it online later from the GM screen."),
            };
            workspace::dialog::note(ui, note);
            if servers.is_empty() && workspace::widgets::button(ui, Some(workspace::icons::CLOUD_CHECK), &lang.tr("Online settings…"), workspace::widgets::Look::Ghost, 24.0).clicked() {
                settings = true;
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if workspace::widgets::button(ui, Some(workspace::icons::PLUS), &lang.tr("Create"), workspace::widgets::Look::Primary, 28.0).clicked() {
                    create = true;
                }
                if workspace::widgets::button(ui, None, &lang.tr("Cancel"), workspace::widgets::Look::Secondary, 28.0).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
            });
        });
        if settings {
            self.online.show_settings = true;
        }
        if create {
            self.create_campaign(&name, pick);
        } else if !cancel && !settings {
            self.new_campaign_form = Some((name, pick));
        }
    }

    fn open_campaign_dialog(&mut self) {
        // Picked on its own thread; `poll_io` opens it.
        bg::dialog(&self.ctx, app_io::OPEN_CAMPAIGN, || rfd::FileDialog::new().add_filter("chummer-rs campaign", &[chummer_core::campaign::EXTENSION, crate::app_io::BACKUP_EXTENSION]).add_filter("All files", &["*"]).pick_file());
    }

    fn open_campaign(&mut self, path: &Path) {
        // A backup comes back on the server in this app first.
        let restored;
        let head = {
            use std::io::Read;
            let mut b = [0u8; 64];
            let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut b)).unwrap_or(0);
            b[..n].to_vec()
        };
        let path = if chummer_sync::archive::Backup::is_backup(&head) {
            match self.restore_campaign(path) {
                Ok(Some(f)) => {
                    restored = f;
                    restored.as_path()
                }
                // Asked first (a copy, or in its place).
                Ok(None) => return,
                Err(e) => {
                    self.status = Some((e, true));
                    return;
                }
            }
        } else {
            path
        };
        if self.gm.as_ref().and_then(|g| g.path.as_deref()) == Some(path) {
            self.home = Some(Home::Campaign);
            return;
        }
        // An older file naming a server, not opened here before: that
        // server is asked first (on another thread), then it opens there
        // or here.
        let local = match self.ws.server_check.as_ref().filter(|c| c.path == path).and_then(|c| c.answer) {
            Some(a) => {
                self.ws.server_check = None;
                a
            }
            None => {
                let named = chummer_core::campaign::Campaign::load(path).ok().filter(|c| gm_screen::campaign_doc::record(&c.id.to_string()).is_none()).and_then(|c| c.server);
                if let Some(link) = named {
                    let host = link.url.parse::<chummer_net::invite::ServerUrl>().map(|u| u.host().to_owned()).unwrap_or_else(|_| link.url.clone());
                    let job = format!("{}{}", workspace::SERVER_CHECK, chummer_core::campaign::now_ms());
                    gm_screen::online::check_server(&mut self.online, &link, &self.ctx, &job, self.lang.tr_fmt("Checking {0}…", &[&host]));
                    self.ws.server_check = Some(workspace::ServerCheckState { path: path.to_owned(), host, job, answer: None, not_admin: false });
                    return;
                }
                false
            }
        };
        if !self.close_campaign(false) {
            self.status = Some(("Save or close the open campaign first.".into(), true));
            return;
        }
        match trace::time("open campaign", || gm_screen::GmScreen::open(path, &self.engine, &mut self.online, local)) {
            Ok(gm) => {
                self.gm = Some(gm);
                self.home = Some(Home::Campaign);
                self.remember(path);
                self.status = Some((format!("Opened {}", crate::app_io::shown_name(path)), false));
            }
            Err(e) => self.status = Some((e, true)),
        }
    }

    /// Save on the campaign: it is kept on its server as it changes; what
    /// is on its way goes now.
    fn save_campaign(&mut self) {
        let Some(gm) = self.gm.as_mut() else { return };
        gm.doc_send_now();
        self.status = Some((self.lang.tr("The campaign is kept on its server: changes go there as you make them"), false));
    }

    /// Close the campaign and its members' tabs (what is on its way to
    /// the server goes first, or is kept here for the next time).
    fn close_campaign(&mut self, _force: bool) -> bool {
        if self.gm.is_none() {
            return true;
        }
        // Keep the character in front when it stays; else the nearest
        // one before it.
        let before = self.views.iter().take(self.active).filter(|v| v.campaign_member.is_none()).count();
        let front_stays = self.views.get(self.active).is_some_and(|v| v.campaign_member.is_none());
        self.views.retain(|v| v.campaign_member.is_none());
        self.active = if front_stays { before } else { before.saturating_sub(1) };
        if let Some(gm) = self.gm.as_mut() {
            gm.close_online(&mut self.online);
        }
        self.gm = None;
        self.active = self.active.min(self.views.len().saturating_sub(1));
        if self.home == Some(Home::Campaign) || self.views.is_empty() {
            self.home = Some(Home::Roster);
        }
        true
    }

    /// Open a campaign member as a character tab (or bring its tab front).
    pub(crate) fn open_member(&mut self, id: chummer_core::campaign::MemberId) {
        if let Some(i) = self.views.iter().position(|v| v.campaign_member == Some(id)) {
            self.select(Mdi::Character(i));
            return;
        }
        let Some(doc) = self.gm.as_mut().and_then(|g| g.lend(id)) else { return };
        let mut v = CharacterView::from_doc(doc, &self.engine);
        v.campaign_member = Some(id);
        self.views.push(v);
        self.select(Mdi::Character(self.views.len() - 1));
    }

    /// Open a joined campaign's character (or bring its tab front).
    pub(crate) fn open_player(&mut self, campaign: usize, id: chummer_sync::CharacterId) {
        let Some(c) = self.online.joined.get(campaign) else { return };
        let key = (c.key.clone(), id.clone());
        if let Some(i) = self.views.iter().position(|v| v.doc().player_key().as_ref() == Some(&key)) {
            self.select(Mdi::Character(i));
            return;
        }
        let backend = doc::Backend::Player { session: c.session.clone(), id };
        match doc::Doc::online(backend, self.engine.clone()) {
            Some(d) => {
                self.views.push(CharacterView::from_doc(d, &self.engine));
                self.select(Mdi::Character(self.views.len() - 1));
            }
            None => self.status = Some(("The character has not arrived yet; try again in a moment.".into(), true)),
        }
    }

    /// Edit → Undo on the open character.
    fn undo(&mut self) {
        let engine = self.engine.clone();
        let Some(i) = self.current() else { return };
        if let Some(what) = self.views[i].undo(&engine) {
            self.status = Some((self.lang.tr_fmt("Undone: {0}", &[&what]), false));
        }
    }

    fn redo(&mut self) {
        let engine = self.engine.clone();
        let Some(i) = self.current() else { return };
        if let Some(what) = self.views[i].redo(&engine) {
            self.status = Some((self.lang.tr_fmt("Redone: {0}", &[&what]), false));
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::P)) && self.current().is_some() {
            self.show_print = true;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) {
            self.wizard = Some(wizard::Wizard::new());
        }
        let (open, save, close, quit) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::O),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::S),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::W),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Q),
            )
        });
        if open {
            // The Open dialog: what the app knows, or a file.
            self.ws.palette.show_open();
        }
        if save && self.current().is_some() {
            self.save(self.active, false);
        } else if save && self.home == Some(Home::Campaign) {
            self.save_campaign();
        }
        if close && self.current().is_some() {
            self.close_tab(self.active, false);
        }
        if quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Undo/redo, unless a text box has the keyboard (it has its own).
        if self.current().is_some() && !ctx.wants_keyboard_input() {
            let (redo_shift, redo_y, undo) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z),
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y),
                    i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z),
                )
            });
            if redo_shift || redo_y {
                self.redo();
            } else if undo {
                self.undo();
            }
        }
        // Pictures are the canvas's (boards take them where they are dropped).
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).filter(|p| !canvas::images::is_picture(p)).collect());
        for p in dropped {
            self.open(&p);
        }
    }

    fn export_ui(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.views.get(self.active) else {
            ui.label(self.lang.tr("Open a character first."));
            return;
        };
        // What each format is good for, where its name does not say it.
        let formats: Vec<(String, String)> = [("JSON", self.lang.tr("For scripts and other tools")), ("XML", self.lang.tr("Chummer5a's print data"))]
            .into_iter()
            .map(|(f, about)| (f.to_owned(), about))
            .chain(chummer_core::export::stylesheets().into_iter().map(|(n, _)| (n, self.lang.tr("A text made by a stylesheet"))))
            .collect();
        let mut go = false;
        workspace::dialog::list_frame(ui).show(ui, |ui| {
            for (f, about) in &formats {
                let r = workspace::dialog::list_row(ui, self.export_format == *f, f, about, false);
                if r.clicked() {
                    self.export_format = f.clone();
                }
                go |= r.double_clicked();
            }
        });
        workspace::dialog::buttons(ui, |ui| go |= workspace::dialog::button(ui, &self.lang.tr("Export…"), true).clicked());
        if go {
            let ext = match self.export_format.as_str() {
                "JSON" => "json",
                "XML" => "xml",
                _ => "txt",
            };
            // The dialog and the export run on their own thread.
            let (ch, engine, lang, format) = (v.ch().clone(), self.engine.clone(), self.lang.clone(), self.export_format.clone());
            let name = format!("{}.{ext}", ch.display_name());
            bg::spawn(ui.ctx(), format!("{}export", app_io::STATUS), self.lang.tr("Exporting…"), move || {
                let out = rfd::FileDialog::new().set_file_name(name).save_file()?;
                Some(match chummer_core::export::export(&ch, &engine, &lang, &format, &out) {
                    Ok(()) => (format!("Exported to {}", crate::app_io::shown_name(&out)), false),
                    Err(e) => (e.to_string(), true),
                })
            });
        }
    }

    /// Render the active character with a Chummer sheet and open it.
    fn print_ui(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.views.get(self.active) else {
            ui.label(self.lang.tr("Open a character first."));
            return;
        };
        let sheets = chummer_core::print::available_sheets(&self.lang.code);
        // The default is named by its file; the list has the sheets' names
        // (and another language's are others).
        if !sheets.iter().any(|(n, _)| *n == self.print_sheet) {
            let by_file = sheets.iter().find(|(_, p)| p.file_stem().is_some_and(|s| s.to_string_lossy() == self.print_sheet));
            if let Some((n, _)) = by_file.or_else(|| sheets.iter().find(|(n, _)| n.starts_with("Shadowrun 5"))).or(sheets.first()) {
                self.print_sheet = n.clone();
            }
        }
        let mut open_sheets = false;
        let mut go = false;
        // It opens at the sheet chosen (over a few frames: the first ones
        // only measure the window), then stays where it is scrolled.
        let first = ui.data_mut(|d| {
            let n: &mut u8 = d.get_temp_mut_or(egui::Id::new("sheets_seen"), 0);
            *n = n.saturating_add(1);
            *n <= 4
        });
        workspace::dialog::list_frame(ui).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("sheets").max_height(340.0).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, _) in &sheets {
                    let r = workspace::dialog::list_row(ui, self.print_sheet == *name, name, "", false);
                    if first && self.print_sheet == *name {
                        r.scroll_to_me_animation(Some(egui::Align::Center), egui::style::ScrollAnimation::none());
                    }
                    if r.clicked() {
                        self.print_sheet = name.clone();
                    }
                    go |= r.double_clicked();
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if workspace::widgets::check_box(ui, self.print_notes, &self.lang.tr("Include notes")).clicked() {
                self.print_notes ^= true;
            }
            open_sheets = crate::prefs::open_button(ui, &self.lang, "Your sheets folder").on_hover_text(self.lang.tr("Your own character sheets (*.xsl) go here; one with a bundled sheet's file name replaces it")).clicked();
        });
        workspace::dialog::note(ui, self.lang.tr("The sheet opens in your browser; use its Print command for paper or PDF."));
        workspace::dialog::buttons(ui, |ui| go |= workspace::dialog::button(ui, &self.lang.tr("Open sheet"), true).clicked());
        if go {
            let Some((_, path)) = sheets.iter().find(|(n, _)| *n == self.print_sheet).or(sheets.first()) else {
                self.status = Some(("No character sheets found".into(), true));
                return;
            };
            let opts = chummer_core::print::PrintOptions { notes: self.print_notes, ..Default::default() };
            // The print data and the stylesheet run on their own thread.
            let (ch, engine, lang, path) = (v.ch().clone(), self.engine.clone(), self.lang.clone(), path.clone());
            bg::spawn(ui.ctx(), format!("{}print", app_io::STATUS), self.lang.tr("Rendering the sheet…"), move || {
                let xml = trace::time("print xml", || chummer_core::print::print_xml_with(&ch, &engine, &lang, opts));
                let name: String = ch.display_name().chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
                let out = std::env::temp_dir().join(format!("chummer-rs-{name}.html"));
                Some(match trace::time("print render (xslt)", || chummer_core::print::render(&xml, &path, &out)) {
                    Ok(()) => match crate::open::open(&out) {
                        Ok(()) => (format!("Opened {}", crate::app_io::shown_name(&out)), false),
                        Err(e) => (format!("Sheet written to {} (could not open it: {e})", out.display()), true),
                    },
                    Err(e) => (e.to_string(), true),
                })
            });
        }
        if open_sheets {
            self.open_folder(chummer_core::paths::user_dir(chummer_core::paths::UserDir::Sheets));
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.pending else { return };
        let (idx, what) = match p {
            Pending::CloseTab(i) => (Some(*i), self.views.get(*i).map(|v| v.ch().display_name()).unwrap_or_default()),
            Pending::Quit => {
                let chars = self.views.iter().any(|v| v.ch().dirty && !v.doc().is_online());
                let what = match (chars, self.settings_editor.dirty) {
                    (true, true) => "your characters and house rules",
                    (false, true) => "your house rules",
                    _ => "your characters",
                };
                (None, what.to_owned())
            }
            Pending::Unsent(n) => {
                let n = *n;
                let mut choice = None;
                workspace::dialog::modal(ctx, "unsent", 420.0, |ui| {
                    workspace::dialog::heading(ui, &self.lang.tr("Not on the server yet"));
                    ui.add_space(4.0);
                    ui.label(self.lang.tr_fmt("{0} changes could not reach the campaign's server. They are kept here and go the next time it connects.", &[&n]));
                    workspace::dialog::buttons(ui, |ui| {
                        if workspace::dialog::button(ui, &self.lang.tr("Quit"), true).clicked() {
                            choice = Some(true);
                        }
                        if workspace::dialog::button(ui, &self.lang.tr("Cancel"), false).clicked() {
                            choice = Some(false);
                        }
                    });
                });
                match choice {
                    Some(true) => {
                        self.pending = None;
                        self.quit_now();
                    }
                    Some(false) => self.pending = None,
                    None => {}
                }
                return;
            }
        };
        let mut choice = None;
        workspace::dialog::modal(ctx, "unsaved", 400.0, |ui| {
            workspace::dialog::heading(ui, &self.lang.tr("Unsaved Changes"));
            ui.add_space(4.0);
            ui.label(format!("Save changes to {what} before closing?"));
            workspace::dialog::buttons(ui, |ui| {
                if workspace::dialog::button(ui, &self.lang.tr("Save"), true).clicked() {
                    choice = Some(0);
                }
                if workspace::dialog::button(ui, &self.lang.tr("Don't save"), false).clicked() {
                    choice = Some(1);
                }
                if workspace::dialog::button(ui, &self.lang.tr("Cancel"), false).clicked() {
                    choice = Some(2);
                }
            });
        });
        match (choice, idx) {
            (Some(0), Some(i)) => {
                // The tab closes once the save is written.
                self.save_then(i, false, app_io::Then::CloseTab);
                self.pending = None;
            }
            (Some(1), Some(i)) => {
                self.close_tab(i, true);
                self.pending = None;
            }
            (Some(0), None) => {
                // House rules first (a file, written now); a refused save
                // (a name taken, a campaign's rules) keeps the window open.
                if self.settings_editor.dirty {
                    if self.settings_editor.save_now(&self.engine) {
                        self.reload_settings();
                    }
                    if self.settings_editor.dirty {
                        self.pending = None;
                        self.open_settings(settings_page::Part::HouseRules);
                        return;
                    }
                }
                // The window closes once the saves are written.
                self.save_all_and_quit();
                self.pending = None;
            }
            (Some(1), None) => {
                self.allow_close = true;
                self.pending = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            (Some(_), _) => self.pending = None,
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        frame_cap::wait();
        trace::begin_frame(frame.info().cpu_usage);
        // Whether a text box has the keys before anything is drawn (an
        // Enter it takes is not also a screen's shortcut).
        workspace::widgets::note_typing(ctx);
        // A panic: copy the unsaved characters to the recovery folder and exit.
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.frame(ctx))) {
            self.safety_crashed(panic);
        }
        trace::end_frame();
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(gm) = self.gm.as_mut() {
            gm.close_online(&mut self.online);
        }
        // Saves still writing (and the campaign's last one) finish first.
        self.finish_io();
        self.online.shutdown();
        self.ux_exit();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let recent: Vec<String> = self.recent.iter().map(|p| p.display().to_string()).collect();
        storage.set_string(RECENT_KEY, recent.join("\n"));
        storage.set_string(LANG_KEY, self.lang.code.clone());
        let folders: Vec<String> = self.roster_folders.iter().map(|p| p.display().to_string()).collect();
        storage.set_string(ROSTER_KEY, folders.join("\n"));
        storage.set_string(workspace::POPOUTS_KEY, self.ws_popouts_text());
        storage.set_string(workspace::GM_TABS_KEY, self.ws.gm_tabs.to_text());
        storage.set_string(workspace::GM_RECENT_KEY, self.ws.gm_recent.iter().map(|p| p.code()).collect::<Vec<_>>().join(","));
        storage.set_string(gm_screen::chat::FOLDS_KEY, gm_screen::chat::folds_text());
        if let Some(f) = self.ws.chat_folded {
            storage.set_string(workspace::CHAT_FOLD_KEY, f.to_string());
        }
        storage.set_string(workspace::CAMPAIGN_CHAT_FOLD_KEY, self.ws.campaign_chat_folded.to_string());
        storage.set_string(SPACE_KEY, self.ws_space_saved());
    }
}

impl App {
    /// One frame.
    fn frame(&mut self, ctx: &egui::Context) {
        self.poll_io();
        // Local characters are written as they change (no Save).
        let now = ctx.input(|i| i.time);
        self.autosave_tick(now);
        self.online.host_tick();
        if self.autosave.values().any(|e| matches!(e.state, autosave::State::Saving)) || self.views.iter().any(|v| v.ch().dirty && !v.doc().is_online()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        self.follow_settings();
        // Which campaigns require their rules (the settings pickers of
        // their characters offer nothing else).
        let mut required: Vec<(String, String)> = self.online.joined.iter().filter_map(|j| {
            let r = j.session.try_replica()?;
            let rules = r.membership()?.rules.clone().filter(|r| r.required)?;
            Some((r.presets_scope()?, rules.preset))
        }).collect();
        if let Some(g) = self.gm.as_ref() {
            if let Some(scope) = g.rules_scope().filter(|_| g.campaign.settings_required && !g.campaign.default_settings.is_empty()) {
                required.push((scope, g.campaign.default_settings.clone()));
            }
        }
        ruleset_ui::set_required_rules(ctx, required);
        // Quitting: the local characters' changes are written now; asked
        // only about the house rules or a write that failed; told about
        // changes no server has taken yet (they are kept here).
        let quitting = ctx.input(|i| i.viewport().close_requested()) && !self.allow_close;
        let flushed = !quitting || self.autosave_flush(None);
        if quitting && (self.settings_editor.dirty || !flushed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        } else if quitting && self.pending.is_none() {
            let n = self.unsent();
            if n > 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending = Some(Pending::Unsent(n));
            }
        }
        {
            let _s = trace::span("workspace layout");
            self.workspace_update(ctx);
        }
        let _s = trace::span("windows");
        self.windows(ctx);
        self.ux_frame(ctx);
        if self.updater.ui(ctx, &self.lang, self.settings_editor.dirty || self.views.iter().any(|v| v.ch().dirty && !v.doc().is_online())) {
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    /// The tool windows and dialogs.
    fn windows(&mut self, ctx: &egui::Context) {
        let dice = workspace::PanelId::Dice;
        if !self.ws_out(dice) {
            let mut open = self.show_dice;
            let mut pop = false;
            if open {
                let (title, tip) = (self.lang.tr("Dice Roller"), self.lang.tr("Pop out into its own window"));
                let tools = |ui: &mut egui::Ui| pop = workspace::widgets::icon_button(ui, workspace::icons::ARROW_SQUARE_OUT, 24.0).on_hover_text(&tip).clicked();
                workspace::dialog::window_with(ctx, "dice_roller", &title, &mut open, egui::vec2(380.0, 480.0), false, tools, |ui| {
                    let h = (ui.available_height() - 8.0).clamp(240.0, 600.0);
                    self.dice_chat(ui, h)
                });
            }
            self.show_dice = open;
            self.ws_pop(ctx, dice, pop);
        }
        self.knowledge_sync.tick(ctx, &self.online.joined, &self.lang);
        // Asked from a book link's popup or the palette.
        if let Some(r) = knowledge_ui::take_request(ctx) {
            self.show_knowledge = true;
            self.knowledge.handle(r);
        }
        self.knowledge.tick(ctx, &self.lang, &self.engine, &self.pdfs);
        let mut open = self.show_knowledge;
        if open {
            let engine = self.engine.clone();
            let gm_campaigns: Vec<knowledge_ui::GmCampaign> = self.online.joined.iter().filter(|j| j.gm).map(|j| (j.key.clone(), j.name(), workspace::share::players_of(Some(&j.session)))).collect();
            let mut pdf = None;
            workspace::dialog::window(ctx, "knowledge", &self.lang.tr("Knowledge base"), &mut open, egui::vec2(980.0, 640.0), true, |ui| {
                pdf = self.knowledge.ui(ui, &self.lang, &engine, &self.pdfs, &gm_campaigns);
            });
            if let Some(r) = pdf {
                pdf_ui::open(&self.pdfs, &r, &mut self.status);
            }
        }
        self.show_knowledge = open;
        if pdf_ui::take_chosen(ctx, &self.engine.store, &mut self.pdfs, &mut self.status) {
            if let Err(e) = self.pdfs.save() {
                self.status = Some((format!("Could not save sourcebook settings: {e}"), true));
            }
        }
        books_ui::tick(ctx, &self.pdfs, &self.lang);
        rules_help::suggest_from(&self.online.joined);
        if let Some(p) = self.books_view.ui(ctx, &self.lang) {
            books_ui::open(&self.pdfs, &p.path, &p.book, p.pdf_page, &p.label, &p.query, &mut self.status);
        }
        let mut open = self.show_export;
        if open {
            workspace::dialog::window(ctx, "export_character", &self.lang.tr("Export Character"), &mut open, egui::vec2(420.0, 0.0), false, |ui| self.export_ui(ui));
        }
        self.show_export = open;
        self.export_question(ctx);
        self.move_dialog(ctx);
        self.export_campaign_done();
        self.restore_dialog(ctx);
        self.server_check_dialog(ctx);
        // A copy restored beside its campaign: its own name, once its
        // document is here.
        if let (Some((id, name)), Some(g)) = (self.ws.rename_restored.clone(), self.gm.as_mut()) {
            if g.campaign.id == id && g.doc_mode() {
                g.campaign.name = name;
                g.changed = true;
                self.ws.rename_restored = None;
            }
        }
        let mut open = self.show_print;
        if open {
            workspace::dialog::window(ctx, "character_sheet", &self.lang.tr("Character Sheet"), &mut open, egui::vec2(480.0, 0.0), false, |ui| self.print_ui(ui));
        }
        self.show_print = open;
        let initiative = workspace::PanelId::Initiative;
        if !self.ws_out(initiative) {
            let mut open = self.show_initiative;
            let mut pop = false;
            // Only while it shows: the suggestions read every open character.
            let chars = if open { self.initiative_characters() } else { Vec::new() };
            if open {
                let tip = self.lang.tr("Pop out into its own window");
                let tools = |ui: &mut egui::Ui| pop = workspace::widgets::icon_button(ui, workspace::icons::ARROW_SQUARE_OUT, 24.0).on_hover_text(&tip).clicked();
                workspace::dialog::window_with(ctx, "initiative_tracker", &self.lang.tr("Initiative tracker"), &mut open, egui::vec2(480.0, 0.0), false, tools, |ui| {
                    self.initiative.ui(ui, &self.lang, &chars)
                });
            }
            self.show_initiative = open;
            self.ws_pop(ctx, initiative, pop);
        }
        // Settings: requests from where no App is at hand, and the
        // house rules' campaign outbox.
        self.settings_requests(ctx);
        if let Some(w) = self.wizard.as_mut() {
            match w.show(ctx, &self.engine, &self.lang) {
                wizard::WizardResult::Open => {}
                wizard::WizardResult::Cancel => {
                    self.wizard = None;
                    self.ws.bring_new = None;
                }
                wizard::WizardResult::Created(ch) if self.ws.bring_new.is_some() => {
                    // Made for a campaign: it goes there (no local copy).
                    let key = self.ws.bring_new.take().unwrap_or_default();
                    self.wizard = None;
                    if let Some(i) = self.online.joined.iter().position(|c| c.key == key) {
                        self.bring_to(i, &ch);
                    }
                }
                wizard::WizardResult::Created(ch) => {
                    let mut v = CharacterView::new(*ch, &self.engine);
                    // Guided: the guide already opened its first step.
                    if !v.guided() {
                        v.set_tab(view::Tab::Common);
                    }
                    self.views.push(v);
                    self.active = self.views.len() - 1;
                    self.home = None;
                    self.wizard = None;
                    self.status = Some(("New character created. Spend your points, then Finish creation.".into(), false));
                }
            }
        }
        if let Some(w) = self.critter.as_mut() {
            match w.show(ctx, &self.engine, &self.lang) {
                gm_ui::CritterResult::Open => {}
                gm_ui::CritterResult::Cancel => self.critter = None,
                gm_ui::CritterResult::Created(ch) => {
                    self.views.push(CharacterView::new(*ch, &self.engine));
                    self.active = self.views.len() - 1;
                    self.home = None;
                    self.critter = None;
                    self.status = Some(("New critter created.".into(), false));
                }
            }
        }
        let engine = self.engine.clone();
        trace::time("online windows", || self.online.windows(ctx, &engine, &self.lang, &mut self.status));
        self.new_campaign_dialog(ctx);
        self.dialogs(ctx);
    }

    /// The open characters' initiative, for the tracker.
    fn initiative_characters(&self) -> Vec<initiative::OpenCharacter> {
        self.views
            .iter()
            .map(|v| initiative::OpenCharacter {
                name: v.ch().display_name(),
                base: v.sheet.initiative,
                dice: v.sheet.initiative_dice.max(1) as u32,
                boosts: chummer_core::campaign::boosts::suggestions(v.ch(), &v.sheet, &self.engine.store_for_character(v.ch())),
            })
            .collect()
    }
}

/// `file:///home/x/My%20Runner.chum5` → `/home/x/My Runner.chum5`.
fn url_to_path(url: &str) -> PathBuf {
    let rest = url.trim_start_matches("file://");
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    PathBuf::from(String::from_utf8_lossy(&out).into_owned())
}

fn main() -> anyhow::Result<()> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut tab = None;
    let mut window: Option<String> = None;
    let mut theme_arg = None;
    let mut join = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--tab" => tab = args.next().and_then(|t| view::Tab::parse(&t)),
            "--window" => window = args.next(),
            "--theme" => theme_arg = args.next().and_then(|t| theme::ThemeKind::parse(&t)),
            // Gone with the Classic layout; ignored so old launchers work.
            "--layout" => {
                args.next();
            }
            "--new" => window = Some("new".into()),
            "-h" | "--help" => {
                println!("usage: chummer-rs [chummer-rs://join/... invite link] [--tab <common|skills|limits|martial|spells|adept|complex|critter|initiation|cyberware|street|vehicles|character|karma|calendar|game|improvements|relationships>] [--window <sources|browser|dice|settings|prefs>] [--theme <dark|light>] [file.chumrs|file.chum5|file.chum5lz|file.chummercampaign ...]");
                return Ok(());
            }
            // An invite link (the chummer-rs:// handler passes it as an argument).
            _ if a.starts_with("chummer-rs://") => join = Some(a),
            // Desktop launchers with %U pass files as file:// URLs.
            _ if a.starts_with("file://") => files.push(url_to_path(&a)),
            _ => files.push(PathBuf::from(a)),
        }
    }
    trace::init();
    // Before anything reads or writes a user file: move files from older
    // locations and create the user folders.
    chummer_core::paths::init();
    safety::start();
    let engine = match trace::time("engine load", Engine::load) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("chummer-rs: {e}");
            std::process::exit(1);
        }
    };
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(chummer_brand::DISPLAY)
            .with_app_id(chummer_brand::APP)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0])
            .with_drag_and_drop(true),
        // No vsync: on Wayland a hidden window (another workspace) gets no
        // frame callbacks, so a vsync'd buffer swap blocks the event loop
        // until it is shown again and the compositor reports the app as
        // not responding. `frame_cap` paces frames instead.
        vsync: frame_cap::vsync(),
        // The window state in the data root, so XDG_DATA_HOME moves it too.
        persistence_path: chummer_core::paths::data_root().map(|d| d.join("app.ron")),
        ..Default::default()
    };
    if let Some(icon) = workspace::app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    eframe::run_native(chummer_brand::DISPLAY, options, Box::new(move |cc| {
        let mut app = trace::time("startup (App::new)", || App::new(cc, engine, files, tab, theme_arg, join));
        match window.as_deref() {
            Some("sources") => app.open_settings(settings_page::Part::Sourcebooks),
            Some("browser") => app.home = Some(Home::MasterIndex),
            Some("dice") => app.show_dice = true,
            Some("new") => app.wizard = Some(wizard::Wizard::new()),
            Some("settings") => app.open_settings(settings_page::Part::HouseRules),
            Some("prefs") => app.open_settings(settings_page::Part::Files),
            _ => {}
        }
        Ok(Box::new(app))
    }))
        .map_err(|e| anyhow::anyhow!("{e}"))
}

#[cfg(test)]
mod url_tests {
    #[test]
    fn file_urls_become_paths() {
        assert_eq!(super::url_to_path("file:///home/x/My%20Runner.chum5"), std::path::PathBuf::from("/home/x/My Runner.chum5"));
        assert_eq!(super::url_to_path("file:///a/b%"), std::path::PathBuf::from("/a/b%"));
    }
}
