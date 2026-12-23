//! The Settings page: every setting of the app in one place (R15), a page
//! of the library's Home with its parts in the sidebar (as a character's
//! sections are): Appearance & language, Files & backups, House rules
//! (the character settings presets), Sourcebooks, Online, Updates, About
//! & help. A search over all of them sits on top. What is a preference
//! applies at once and says so; house rules are files (a GM's go to the
//! campaign's server), so they keep their explicit Save.
//!
//! Everything that opened a window of its own for these (Preferences,
//! Character Settings, Sourcebooks, Online Settings, About) opens its part
//! here: [`App::open_settings`].

use eframe::egui::{self, RichText};

use crate::workspace::{icons, widgets, DocKey, Section};
use crate::App;

/// A part of the Settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Appearance,
    Files,
    HouseRules,
    Sourcebooks,
    Online,
    Updates,
    About,
}

impl Part {
    pub const ALL: [Part; 7] = [Part::Appearance, Part::Files, Part::HouseRules, Part::Sourcebooks, Part::Online, Part::Updates, Part::About];

    /// Its name (English; `lang.tr`).
    pub fn label(self) -> &'static str {
        match self {
            Part::Appearance => "Appearance & language",
            Part::Files => "Files & backups",
            Part::HouseRules => "House rules",
            Part::Sourcebooks => "Sourcebooks",
            Part::Online => "Online",
            Part::Updates => "Updates",
            Part::About => "About & help",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Part::Appearance => icons::PALETTE,
            Part::Files => icons::FLOPPY_DISK,
            Part::HouseRules => icons::SLIDERS,
            Part::Sourcebooks => icons::BOOK_OPEN,
            Part::Online => icons::CLOUD,
            Part::Updates => icons::ARROWS_CLOCKWISE,
            Part::About => icons::INFO,
        }
    }

    /// What it holds, in a line (the page's head).
    fn blurb(self) -> &'static str {
        match self {
            Part::Appearance => "How the app looks, how large, in which language, where the catalog is, the guide for new characters, and help learning the rules.",
            Part::Files => "Copies kept of your files, and where your own files are.",
            Part::HouseRules => "The rules a character is built and played with: presets of options, karma costs and books.",
            Part::Sourcebooks => "Link your sourcebook PDFs: page references then open at the page.",
            Part::Online => "Your name and the servers for online campaigns.",
            Part::Updates => "Look for a newer version of the app.",
            Part::About => "The app, the first-start setup and the logs for bug reports.",
        }
    }

    /// The words the search finds it by (English; `lang.tr`).
    fn keywords(self) -> &'static [&'static str] {
        match self {
            Part::Appearance => &["Theme", "Dark", "Light", "Size", "Zoom", "Scale", "Language", "Catalog", "Side", "Left", "Right", "Always open", "Guided creation", "Learning", "Rules", "Hints"],
            Part::Files => &["Autosave", "Backups", "Restore backup", "Folders", "User data folder"],
            Part::HouseRules => &["Character settings", "Presets", "Build method", "Karma costs", "Books", "Custom data", "Options"],
            Part::Sourcebooks => &["PDF", "Books", "Pages"],
            Part::Online => &["Name", "Servers", "Certificates", "Campaign"],
            Part::Updates => &["Check for updates", "Version"],
            Part::About => &["Version", "First-start setup", "Crash logs", "License"],
        }
    }
}

/// The page's own state (in the app's `Ux`).
#[derive(Default)]
pub struct PageState {
    pub search: String,
    /// When the shown part changed (the content fades and slides in).
    shown: Option<(Part, f64)>,
    /// When a preference was last saved ("Saved" shows for a moment).
    saved: Option<f64>,
}

/// The UI sizes offered (steps: nothing moves while a slider drags).
const SCALES: [f32; 6] = [0.9, 1.0, 1.1, 1.25, 1.5, 1.75];

/// gui.ini key of the UI size.
pub const SCALE_KEY: &str = "ui_scale";

/// The UI size saved, if any.
pub fn saved_scale() -> Option<f32> {
    crate::theme::load_value(SCALE_KEY).and_then(|v| v.parse::<f32>().ok()).filter(|v| (0.5..=3.0).contains(v))
}

impl App {
    /// Show the Settings page at `part`: its tab in the library.
    pub(crate) fn open_settings(&mut self, part: Part) {
        self.ws_go(DocKey::Home, Section::Settings(part));
        self.ws_select(DocKey::Home);
    }

    /// The old ways in (a flag set where no `App` is at hand: a GM's
    /// "set up a server", an import of house rules) turn into the page.
    pub(crate) fn settings_requests(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.online.show_settings) {
            self.open_settings(Part::Online);
        }
        // A chip asked for one house rule: its page, found by its label.
        if let Some(key) = crate::settings_ui::take_option_request(ctx) {
            if let Some(o) = crate::settings_defs::OPTIONS.iter().find(|o| o.key == key) {
                self.open_settings(Part::HouseRules);
                // On the preset of the character it was asked from.
                if let Some(p) = self.views.get(self.active).and_then(|v| self.engine.settings().resolve_for(v.ch()).map(crate::settings_ui::ui_key)) {
                    self.settings_editor.show_preset(p);
                }
                self.settings_editor.find_option(o.label);
            }
        }
        if crate::ruleset_ui::take_import_request(ctx) {
            self.open_settings(Part::HouseRules);
            self.settings_editor.start_import(ctx);
        }
        // The campaign this app is the GM of: its rulesets are edited in
        // House rules, and go to its server.
        self.settings_editor.gm_scopes = self.gm.as_ref().and_then(|g| g.rules_scope()).into_iter().collect();
        for (scope, key, xml, base) in std::mem::take(&mut self.settings_editor.outbox) {
            match self.gm.as_mut() {
                Some(g) if g.rules_scope().as_deref() == Some(scope.as_str()) => {
                    g.send_ruleset(key, xml, base);
                }
                Some(g) if g.is_online() && g.rules_scope().is_none() => self.settings_editor.outbox.push((scope, key, xml, base)),
                _ => {
                    self.engine.remove_campaign_presets(&scope);
                    self.status = Some((self.lang.tr("The campaign is not open: the change was not sent"), true));
                }
            }
        }
    }

    /// The parts the search finds (all without a search).
    pub(crate) fn settings_parts(&self) -> Vec<Part> {
        let q = self.ux.page.search.trim().to_lowercase();
        if q.is_empty() {
            return Part::ALL.to_vec();
        }
        Part::ALL
            .into_iter()
            .filter(|p| {
                let mut words: Vec<String> = vec![self.lang.tr(p.label())];
                words.extend(p.keywords().iter().map(|k| self.lang.tr(k)));
                if *p == Part::HouseRules {
                    words.extend(crate::settings_defs::OPTIONS.iter().chain(crate::settings_defs::KARMA).chain(crate::settings_defs::BUDGET).map(|o| self.lang.tr(o.label)));
                }
                words.iter().any(|w| crate::combo::matches(&w.to_lowercase(), &q))
            })
            .collect()
    }

    /// The page.
    pub(crate) fn settings_page(&mut self, ctx: &egui::Context, part: Part) {
        let ws = crate::theme::current(ctx).ws;
        let now = ctx.input(|i| i.time);
        if self.ux.page.shown.is_none_or(|(p, _)| p != part) {
            self.ux.page.shown = Some((part, now));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ws.ground).inner_margin(egui::Margin { left: 20, right: 16, top: 12, bottom: 8 })).show(ctx, |ui| {
            // Head: the part's name and what it holds; the search.
            ui.horizontal(|ui| {
                ui.label(icons::icon(part.icon(), 18.0, ws.accent));
                ui.label(RichText::new(self.lang.tr(part.label())).font(widgets::bold(17.0)).color(ws.text));
                if let Some(t) = self.ux.page.saved {
                    let age = now - t;
                    if age < 2.0 {
                        let a = (1.0 - (age - 1.4).max(0.0) / 0.6) as f32;
                        ui.label(RichText::new(format!("{}  {}", icons::CHECK, self.lang.tr("Saved"))).size(12.0).color(ws.stun.gamma_multiply(a)));
                        ctx.request_repaint();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = crate::workspace::dialog::search(ui, &mut self.ux.page.search, &self.lang.tr("Find a setting"), 240.0);
                    // A search that leaves the part shown out goes to the
                    // first part it finds.
                    if r.changed() {
                        let parts = self.settings_parts();
                        if let Some(first) = parts.first().copied().filter(|_| !parts.contains(&part)) {
                            self.ws_go(DocKey::Home, Section::Settings(first));
                        }
                        if parts.contains(&Part::HouseRules) && !self.ux.page.search.trim().is_empty() {
                            self.settings_editor.find_option(&self.ux.page.search);
                        }
                    }
                });
            });
            ui.label(RichText::new(self.lang.tr(part.blurb())).size(12.0).color(ws.muted));
            ui.add_space(10.0);
            // The content fades and slides in when the part changes.
            let t = self.ux.page.shown.map_or(1.0, |(_, at)| ((now - at) / 0.18).clamp(0.0, 1.0)) as f32;
            if t < 1.0 {
                ctx.request_repaint();
            }
            ui.multiply_opacity(t);
            let slide = (1.0 - t) * 14.0;
            let body = ui.available_rect_before_wrap().translate(egui::vec2(slide, 0.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
            let ui = &mut child;
            match part {
                // Its own panels and scrolling.
                Part::HouseRules => {
                    if self.settings_editor.embedded(ui, &self.engine, &self.lang) {
                        self.reload_settings();
                    }
                }
                _ => {
                    egui::ScrollArea::vertical().id_salt(("settings_part", part as u8)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(760.0));
                        self.settings_part(ui, part);
                    });
                }
            }
        });
    }

    fn settings_saved(&mut self, ctx: &egui::Context) {
        self.ux.page.saved = Some(ctx.input(|i| i.time));
    }

    /// One part's settings (but House rules).
    fn settings_part(&mut self, ui: &mut egui::Ui, part: Part) {
        let ws = crate::theme::ws(ui);
        let ctx = ui.ctx().clone();
        let heading = |ui: &mut egui::Ui, t: &str| {
            ui.add_space(6.0);
            ui.label(widgets::overline(t, &ws));
            ui.add_space(2.0);
        };
        let help = |ui: &mut egui::Ui, t: &str| {
            ui.add(egui::Label::new(RichText::new(t).size(11.5).color(ws.muted)).wrap());
        };
        match part {
            Part::Appearance => {
                heading(ui, &self.lang.tr("Theme"));
                let light = self.appearance.kind() == crate::theme::ThemeKind::Light;
                let (dark, lt) = (format!("{}  {}", icons::MOON, self.lang.tr("Dark")), format!("{}  {}", icons::SUN, self.lang.tr("Light")));
                if let Some(i) = widgets::segmented(ui, &[(dark.as_str(), ""), (lt.as_str(), "")], usize::from(light), 28.0) {
                    let k = if i == 0 { crate::theme::ThemeKind::Dark } else { crate::theme::ThemeKind::Light };
                    self.set_appearance(&ctx, self.appearance.with_kind(k));
                    self.settings_saved(&ctx);
                }
                help(ui, &self.lang.tr("Changes at once; also the switch at the bottom of the sidebar."));
                heading(ui, &self.lang.tr("Size"));
                let zoom = ctx.zoom_factor();
                let labels: Vec<String> = SCALES.iter().map(|s| format!("{}%", (s * 100.0).round())).collect();
                let items: Vec<(&str, &str)> = labels.iter().map(|l| (l.as_str(), "")).collect();
                let at = SCALES.iter().position(|s| (s - zoom).abs() < 0.01).unwrap_or(1);
                if let Some(i) = widgets::segmented(ui, &items, at, 28.0) {
                    ctx.set_zoom_factor(SCALES[i]);
                    let _ = crate::theme::save_value(SCALE_KEY, &SCALES[i].to_string());
                    self.settings_saved(&ctx);
                }
                help(ui, &self.lang.tr("Everything larger or smaller (Ctrl + and Ctrl − also change it for this session)."));
                heading(ui, &self.lang.tr("Language"));
                let current = self.languages.iter().find(|(c, _)| *c == self.lang.code).map(|(_, n)| n.clone()).unwrap_or_else(|| self.lang.code.clone());
                let mut pick = None;
                crate::combo::Combo::from_id_salt("settings_language").selected_text(current).width(240.0).show_ui(ui, |ui| {
                    crate::cjk::want(ui.ctx(), &self.lang.code);
                    for (code, name) in &self.languages {
                        if crate::combo::selectable_label(ui, self.lang.code == *code, name).clicked() {
                            pick = Some(code.clone());
                        }
                    }
                });
                if let Some(code) = pick {
                    self.set_language(&code);
                    self.settings_saved(&ctx);
                }
                help(ui, &self.lang.tr("The app's words and the game data's names, where a translation exists."));
                heading(ui, &self.lang.tr("Catalog"));
                let was = crate::prefs::Catalog::get(&ctx);
                let mut cat = was;
                // Two switches: what each is for, then its choices, in columns.
                let rows = [(self.lang.tr("Side"), [self.lang.tr("Left"), self.lang.tr("Right")], usize::from(!cat.left)), (self.lang.tr("Opens"), [self.lang.tr("When you ask for it"), self.lang.tr("Always open")], usize::from(cat.always))];
                let label_w = rows.iter().map(|(l, _, _)| widgets::text_width(ui, l, &egui::FontId::proportional(12.5))).fold(0.0, f32::max).ceil();
                for (k, (label, items, at)) in rows.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        widgets::cell(ui, label_w, 28.0, |ui| ui.label(RichText::new(label).size(12.5).color(ws.text)));
                        if let Some(i) = widgets::segmented(ui, &[(items[0].as_str(), ""), (items[1].as_str(), "")], *at, 28.0) {
                            match k {
                                0 => cat.left = i == 0,
                                _ => cat.always = i == 1,
                            }
                        }
                    });
                }
                if cat != was {
                    match cat.set(&ctx) {
                        Ok(()) => self.settings_saved(&ctx),
                        Err(e) => self.status = Some((self.lang.tr_fmt("Could not save the settings: {0}", &[&e]), true)),
                    }
                }
                help(ui, &self.lang.tr("Beside your items on their pages; in a narrow window it is under them. Always open: it is there on every item page, showing what the page is for; its arrows fold it until you go to another page."));
                heading(ui, &self.lang.tr("New characters"));
                let guided = crate::view::guided_preference();
                if widgets::toggle_pill(ui, guided, &self.lang.tr("Guided creation")).clicked() {
                    self.set_guided(!guided);
                    self.settings_saved(&ctx);
                }
                help(ui, &self.lang.tr("Walk through character creation one step at a time."));
                heading(ui, &self.lang.tr("Learning the rules"));
                let learning = crate::rules_help::learning();
                if widgets::toggle_pill(ui, learning, &self.lang.tr("Learning")).clicked() {
                    crate::rules_help::set_learning(!learning);
                    self.settings_saved(&ctx);
                }
                help(ui, &self.lang.tr("\"?\" beside actions and modifiers shows their rule, game terms in rule texts are underlined, and the rules of the newest roll open by themselves. The rules come from your knowledge base."));
                if !crate::rules_help::learning_chosen() && crate::rules_help::suggestion().is_some() {
                    help(ui, &self.lang.tr(if learning { "On as your GM suggests, until you switch it yourself." } else { "Off as your GM suggests, until you switch it yourself." }));
                }
            }
            Part::Files => {
                let mut changed = false;
                heading(ui, &self.lang.tr("Backups"));
                ui.horizontal(|ui| {
                    let mut v = self.ux.prefs.backup_count as i32;
                    ui.label(RichText::new(self.lang.tr("Keep")).size(12.5).color(ws.text));
                    if widgets::num_stepper(ui, "settings_backups", &mut v, 0, 100, &self.lang.tr("Lower"), &self.lang.tr("Raise")).changed() {
                        self.ux.prefs.backup_count = v.clamp(0, 100) as usize;
                        changed = true;
                    }
                    ui.label(RichText::new(self.lang.tr("versions of each file")).size(12.5).color(ws.text));
                });
                help(ui, &self.lang.tr("Saving over a file keeps its previous version."));
                ui.horizontal(|ui| {
                    if widgets::button(ui, Some(icons::CLOCK_COUNTER_CLOCKWISE), &self.lang.tr("Restore a backup…"), widgets::Look::Secondary, 26.0).on_hover_text(self.lang.tr("Earlier versions kept when you saved over a file")).clicked() {
                        self.show_restore_backup();
                    }
                    if widgets::button(ui, Some(icons::FOLDER_OPEN), &self.lang.tr("Show backups folder"), widgets::Look::Ghost, 26.0).on_hover_text(self.lang.tr("The characters' earlier versions and the copies of your campaigns kept on this computer")).clicked() {
                        self.open_folder(crate::backups::backups_dir());
                    }
                });
                // (Its own heading and line.)
                ui.add_space(8.0);
                if let Some(dir) = crate::prefs::folders_ui(ui, &self.lang) {
                    self.open_folder(Some(dir));
                }
                if changed {
                    match self.ux.prefs.save() {
                        Ok(()) => self.settings_saved(&ctx),
                        Err(e) => self.status = Some((format!("Could not save the settings: {e}"), true)),
                    }
                }
            }
            Part::Sourcebooks => {
                if self.sources_window.ui(ui, &mut self.pdfs, &self.lang) {
                    match self.pdfs.save() {
                        Ok(()) => self.settings_saved(&ctx),
                        Err(e) => self.status = Some((format!("Could not save sourcebook settings: {e}"), true)),
                    }
                }
            }
            Part::Online => self.online.settings_page(ui, &self.lang),
            Part::Updates => {
                heading(ui, &self.lang.tr("This version"));
                ui.label(RichText::new(format!("{} {}", chummer_brand::DISPLAY, env!("CARGO_PKG_VERSION"))).font(widgets::bold(13.0)).color(ws.text));
                ui.add_space(6.0);
                self.updater.settings_ui(ui, &self.lang);
                heading(ui, &self.lang.tr("On start"));
                if widgets::toggle_pill(ui, self.ux.prefs.check_updates, &self.lang.tr("Check for updates when the app starts")).clicked() {
                    self.ux.prefs.check_updates = !self.ux.prefs.check_updates;
                    match self.ux.prefs.save() {
                        Ok(()) => self.settings_saved(&ctx),
                        Err(e) => self.status = Some((format!("Could not save the settings: {e}"), true)),
                    }
                }
                help(ui, &self.lang.tr("Only asks; nothing is downloaded without you."));
            }
            Part::About => {
                heading(ui, &self.lang.tr("About"));
                ui.label(RichText::new(format!("{} {}", chummer_brand::DISPLAY, env!("CARGO_PKG_VERSION"))).font(widgets::bold(13.0)).color(ws.text));
                help(ui, &self.lang.tr("A Rust rewrite of Chummer5a, the Shadowrun 5e character manager."));
                help(ui, &self.lang.tr("Game data and translations come from Chummer5a (GPL-3.0)."));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    let repo = env!("CARGO_PKG_REPOSITORY");
                    ui.hyperlink_to(self.lang.tr("This app's source"), repo);
                    ui.hyperlink_to(self.lang.tr("Releases and what changed"), format!("{repo}/releases"));
                    ui.hyperlink_to(self.lang.tr("Report a problem"), format!("{repo}/issues"));
                    ui.hyperlink_to("Chummer5a", "https://github.com/chummer5a/chummer5a");
                });
                heading(ui, &self.lang.tr("Help"));
                ui.horizontal_wrapped(|ui| {
                    if widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &self.lang.tr("Run the first-start setup again…"), widgets::Look::Secondary, 26.0).clicked() {
                        self.open_setup();
                    }
                    if widgets::button(ui, Some(icons::BUG), &self.lang.tr("Show crash logs"), widgets::Look::Secondary, 26.0).on_hover_text(self.lang.tr("The folder with the logs of unexpected closes, for bug reports")).clicked() {
                        self.show_crash_logs();
                    }
                });
            }
            Part::HouseRules => {}
        }
    }
}
