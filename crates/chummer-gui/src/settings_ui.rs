//! Character settings (house rules) editor: duplicate a preset, change its
//! build method, budgets, books, karma costs and options, and save it as a
//! settings file in the user settings directory. Presets can be exported
//! as standalone Chummer settings files and imported from them.
//!
//! It is the Settings page's House rules part. It lists the presets on the left (yours, those online campaigns
//! shared, then the built-ins; the last two read-only) and shows the selected one's pages on the right; Save,
//! Duplicate, Export and Import sit in a footer that stays visible. A
//! written preset is usable at once: the app reloads the presets
//! ([`crate::App::reload_settings`]).

use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::settings::{self, CharacterSettings};
use chummer_core::sources;
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};


/// The parts of a preset, one page each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    General,
    Options,
    KarmaCosts,
    Books,
    CustomData,
}

impl Page {
    const ALL: [Page; 5] = [Page::General, Page::Options, Page::KarmaCosts, Page::Books, Page::CustomData];

    fn label(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Options => "Options",
            Page::KarmaCosts => "Karma costs",
            Page::Books => "Books",
            Page::CustomData => "Custom data",
        }
    }
}

/// What waits for the answer to "save your changes first?".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Then {
    /// Show another preset (its key).
    Select(String),
    /// Copy the shown preset under this name and show the copy.
    Duplicate(String),
    /// Pick a settings file to import.
    Import,
}

/// The answer to the unsaved-changes prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Save,
    Discard,
    Cancel,
}

pub struct SettingsEditor {
    /// The preset shown ([`ui_key`]).
    pub(crate) current: Option<String>,
    /// Working copy of the shown user preset.
    draft: Option<Element>,
    /// For a campaign's ruleset: its hash when the draft began (the
    /// version the edit starts from, which the server checks).
    draft_base: Option<[u8; 32]>,
    /// The engine scopes of the campaigns this app is the GM of: their
    /// rulesets can be edited here (set each frame by the app).
    pub(crate) gm_scopes: Vec<String>,
    /// Campaign rulesets saved here, for the app to send: (scope, key,
    /// XML, the version the edit started from).
    pub(crate) outbox: Vec<(String, String, String, Option<[u8; 32]>)>,
    /// The draft differs from the saved preset.
    pub(crate) dirty: bool,
    pub(crate) page: Page,
    /// The name field of the Duplicate prompt while it is open.
    pub(crate) dup_name: Option<String>,
    /// The last result: (text, is an error).
    message: Option<(String, bool)>,
    import: crate::ruleset_ui::ImportFlow,
    /// Waits for the unsaved-changes prompt.
    pub(crate) pending: Option<Then>,
    /// The prompt was shown last frame.
    asked: bool,
    pub(crate) book_filter: String,
    option_filter: String,
    /// A section of the Options or Karma Costs page to scroll to (its
    /// index on the left was clicked).
    jump: Option<&'static str>,
    /// The books with a PDF linked (Tools → Sourcebooks), read again
    /// every few seconds while the Books page shows.
    linked: Option<(std::time::Instant, std::collections::HashSet<String>)>,
}

impl Default for SettingsEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsEditor {
    pub fn new() -> Self {
        SettingsEditor {
            current: None,
            draft: None,
            draft_base: None,
            gm_scopes: Vec::new(),
            outbox: Vec::new(),
            dirty: false,
            page: Page::General,
            dup_name: None,
            message: None,
            import: Default::default(),
            pending: None,
            asked: false,
            book_filter: String::new(),
            option_filter: String::new(),
            jump: None,
            linked: None,
        }
    }

    /// Start importing a settings file (from a character's missing-preset
    /// warning): the file dialog, once unsaved edits are dealt with.
    pub fn start_import(&mut self, ctx: &egui::Context) {
        self.run(Then::Import, ctx, None);
    }

    /// The editor as a part of the Settings page (not a window): its
    /// draft stays while the page shows something else ("Unsaved changes"
    /// says so), and switching presets with unsaved edits asks first.
    /// Returns true when presets were written and must be reloaded.
    pub fn embedded(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language) -> bool {
        let mut reload = self.ui(ui, engine, lang);
        reload |= self.prompt(ui.ctx(), engine, lang);
        reload
    }

    /// Save the draft now (quitting with it unsaved). Returns true when
    /// presets were written and must be reloaded.
    pub fn save_now(&mut self, engine: &Engine) -> bool {
        self.save(engine)
    }

    /// Show preset `key` ([`ui_key`]), unless an unsaved draft of another
    /// is open (it stays).
    pub fn show_preset(&mut self, key: String) {
        if self.dirty || self.current.as_deref() == Some(key.as_str()) {
            return;
        }
        self.current = Some(key);
        self.draft = None;
        self.draft_base = None;
    }

    /// Show the options matching the Settings page's search.
    pub fn find_option(&mut self, query: &str) {
        let q = query.trim().to_lowercase();
        let hit = |list: &[crate::settings_defs::Opt]| list.iter().any(|o| crate::combo::matches(&o.label.to_lowercase(), &q));
        if hit(crate::settings_defs::OPTIONS) {
            self.page = Page::Options;
        } else if hit(crate::settings_defs::KARMA) {
            self.page = Page::KarmaCosts;
        } else if hit(crate::settings_defs::BUDGET) {
            self.page = Page::General;
            return;
        } else {
            return;
        }
        self.option_filter = query.trim().to_owned();
    }

    /// The unsaved-changes prompt while an action waits for it.
    fn prompt(&mut self, ctx: &egui::Context, engine: &Engine, lang: &Language) -> bool {
        let Some(then) = self.pending.clone() else { return false };
        if !self.dirty {
            self.pending = None;
            return self.run(then, ctx, Some(engine));
        }
        let lib = engine.settings();
        let name = self.draft.as_ref().map(|d| d.get("name")).or_else(|| self.current.as_deref().and_then(|k| by_key(&lib, k)).map(CharacterSettings::name)).unwrap_or_default();
        let mut answer = None;
        crate::workspace::dialog::modal(ctx, "settings_unsaved", 400.0, |ui| {
            crate::workspace::dialog::heading(ui, &lang.tr("Unsaved Changes"));
            ui.add_space(4.0);
            ui.label(lang.tr_fmt("Save your changes to {0} first?", &[&name]));
            crate::workspace::dialog::buttons(ui, |ui| {
                if crate::workspace::dialog::button(ui, &lang.tr("Save"), true).clicked() {
                    answer = Some(Answer::Save);
                }
                if crate::workspace::dialog::button(ui, &lang.tr("Don't save"), false).clicked() {
                    answer = Some(Answer::Discard);
                }
                if crate::workspace::dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    answer = Some(Answer::Cancel);
                }
            });
        });
        // Escape cancels (not the press that brought the prompt up).
        if self.asked && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            answer = Some(Answer::Cancel);
        }
        self.asked = true;
        let Some(answer) = answer else { return false };
        self.pending = None;
        self.asked = false;
        let mut reload = false;
        match answer {
            Answer::Cancel => return false,
            Answer::Save => {
                reload = self.save(engine);
                if self.dirty {
                    // Not saved: stay.
                    return reload;
                }
            }
            Answer::Discard => self.revert(),
        }
        reload | self.run(then, ctx, Some(engine))
    }

    /// Do `then` now, or ask first when there are unsaved edits.
    fn run(&mut self, then: Then, ctx: &egui::Context, engine: Option<&Engine>) -> bool {
        if self.dirty {
            self.pending = Some(then);
            return false;
        }
        match then {
            Then::Select(key) => {
                self.show(Some(key));
                false
            }
            Then::Import => {
                self.import.start(ctx);
                false
            }
            Then::Duplicate(name) => engine.is_some_and(|e| self.duplicate(e, &name)),
        }
    }

    /// Whether `p` can be changed here: a preset of the user's own, or a
    /// ruleset of a campaign this app is the GM of.
    fn editable(&self, p: &CharacterSettings) -> bool {
        p.is_user() || p.campaign.as_ref().is_some_and(|c| self.gm_scopes.contains(&c.scope))
    }

    /// Show the preset `key`, dropping the old draft.
    fn show(&mut self, key: Option<String>) {
        self.current = key;
        self.draft = None;
        self.draft_base = None;
        self.dirty = false;
        self.dup_name = None;
    }

    fn revert(&mut self) {
        self.draft = None;
        self.draft_base = None;
        self.dirty = false;
    }

    /// Copy the shown preset as `name` and show the copy (once reloaded).
    fn duplicate(&mut self, engine: &Engine, name: &str) -> bool {
        let lib = engine.settings();
        let Some(preset) = self.current.as_deref().and_then(|k| by_key(&lib, k)) else { return false };
        let res = engine.settings_dir().ok_or_else(|| "no settings directory".to_owned()).and_then(|d| settings::duplicate(preset, name.trim(), &d));
        match res {
            Ok(path) => {
                let key = path.file_name().map(|f| f.to_string_lossy().into_owned());
                self.message = Some((format!("Created {}", crate::app_io::shown_name(&path)), false));
                self.show(key);
                true
            }
            Err(e) => {
                self.message = Some((e, true));
                false
            }
        }
    }

    /// Write the draft to its file and reload the presets, so what runs
    /// next (a duplicate after "Save") sees it. Returns true when written.
    fn save(&mut self, engine: &Engine) -> bool {
        let lib = engine.settings();
        let Some(preset) = self.current.as_deref().and_then(|k| by_key(&lib, k)) else { return false };
        // A campaign's ruleset (its GM): to the server, and in use here at
        // once (the server's answer puts its copy back if it refuses).
        if let (Some(c), Some(d)) = (preset.campaign.clone(), self.draft.clone()) {
            if !self.gm_scopes.contains(&c.scope) {
                return false;
            }
            let base = self.draft_base.unwrap_or(c.hash);
            self.send_to_campaign(engine, &c, &d, base);
            self.revert();
            return false;
        }
        let (Some(path), Some(d)) = (preset.file.clone(), self.draft.clone()) else { return false };
        match std::fs::write(&path, settings::export_string(&d)) {
            Ok(()) => {
                self.message = Some((format!("Saved {}", crate::app_io::shown_name(&path)), false));
                // The reloaded preset becomes the new draft.
                self.revert();
                if let Err(e) = engine.reload_settings() {
                    self.message = Some((format!("Saved {}, but could not read the presets again: {e}", crate::app_io::shown_name(&path)), true));
                }
                true
            }
            Err(e) => {
                self.message = Some((format!("Could not save: {e}"), true));
                false
            }
        }
    }

    /// Puts `raw` in place of the campaign's ruleset `c` (this app is its
    /// GM): for the app to send, with the version it replaces (`base`),
    /// and in use here at once.
    fn send_to_campaign(&mut self, engine: &Engine, c: &settings::CampaignSource, raw: &Element, base: [u8; 32]) {
        let lib = engine.settings();
        let hash = CharacterSettings { raw: raw.clone(), file: None, campaign: None }.content_hash();
        let presets: Vec<CharacterSettings> = lib
            .campaign_presets(&c.scope)
            .map(|p| match &p.campaign {
                Some(pc) if pc.key == c.key => CharacterSettings { raw: raw.clone(), file: None, campaign: Some(std::sync::Arc::new(settings::CampaignSource { hash, ..(**pc).clone() })) },
                _ => p.clone(),
            })
            .collect();
        self.outbox.push((c.scope.clone(), c.key.clone(), raw.to_xml_string(), Some(base)));
        engine.set_campaign_presets(&c.scope, presets);
        self.message = Some((format!("Saved {} for {}: every player gets it now", raw.get("name"), c.campaign), false));
    }

    /// The ruleset of a campaign this app is the GM of that has the key
    /// of the user's preset `p` (the campaign's own copy of it).
    fn campaign_copy(&self, lib: &settings::SettingsLibrary, p: &CharacterSettings) -> Option<std::sync::Arc<settings::CampaignSource>> {
        if !p.is_user() {
            return None;
        }
        self.gm_scopes.iter().find_map(|s| lib.campaign_presets(s).find(|c| c.key() == p.key()).and_then(|c| c.campaign.clone()))
    }

    fn finish_import(&mut self, done: Option<Result<settings::Imported, String>>, lang: &Language) -> bool {
        match done {
            Some(Ok(i)) => {
                self.message = Some((lang.tr_fmt("Imported {0} as {1}", &[&i.name, &crate::app_io::shown_name(&i.path)]), false));
                self.show(Some(i.key));
                true
            }
            Some(Err(e)) => {
                self.message = Some((e, true));
                false
            }
            None => false,
        }
    }

    /// The window's contents: the preset list on the left, the shown
    /// preset's pages on the right, the actions in a footer that stays
    /// visible. Returns true when presets were written.
    pub fn ui(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language) -> bool {
        let mut reload = false;
        let lib = engine.settings();
        if lib.presets.is_empty() {
            ui.label(lang.tr("No settings found."));
            return false;
        }
        // The shown preset; the first when it is gone (or none yet).
        let key = match self.current.as_deref().and_then(|k| by_key(&lib, k)) {
            Some(p) => ui_key(p),
            None => {
                let k = ui_key(&lib.presets[0]);
                self.show(Some(k.clone()));
                k
            }
        };
        let preset = by_key(&lib, &key).expect("shown preset").clone();
        let editable = self.editable(&preset);
        if editable && self.draft.is_none() {
            self.draft = Some(preset.raw.clone());
            self.draft_base = preset.campaign.as_ref().map(|c| c.hash);
            self.dirty = false;
        }

        // Footer: always visible.
        let footer_id = egui::Id::new("settings_footer");
        egui::TopBottomPanel::bottom(footer_id).frame(egui::Frame::NONE).show_separator_line(false).show_inside(ui, |ui| {
            crate::workspace::dialog::rule(ui);
            reload |= self.footer(ui, engine, &preset, lang);
        });
        // The preset list.
        egui::SidePanel::left("settings_presets")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin { right: 8, ..Default::default() }))
            .resizable(true)
            .default_width(220.0)
            .width_range(150.0..=360.0)
            .show_inside(ui, |ui| {
                if let Some(k) = self.preset_list(ui, &lib, &key, lang) {
                    self.run(Then::Select(k), ui.ctx(), Some(engine));
                }
            });
        egui::CentralPanel::default().frame(egui::Frame::NONE.inner_margin(egui::Margin { left: 10, ..Default::default() })).show_inside(ui, |ui| {
            self.header(ui, &preset, editable, engine, lang);
            if let Some(p) = page_tabs(ui, self.page, lang) {
                self.page = p;
            }
            ui.add_space(4.0);
            let mut el = if editable { self.draft.clone().unwrap_or_else(|| preset.raw.clone()) } else { preset.raw.clone() };
            let mut changed = false;
            // Options and Karma Costs scroll beside their section index.
            if matches!(self.page, Page::Options | Page::KarmaCosts) {
                changed = self.page_ui(ui, &mut el, editable, engine, lang);
            } else {
                egui::ScrollArea::vertical().id_salt(("settings_page", self.page as u8)).auto_shrink([false, false]).show(ui, |ui| {
                    changed = self.page_ui(ui, &mut el, editable, engine, lang);
                });
            }
            if editable && changed {
                self.dirty = el.to_xml_string() != preset.raw.to_xml_string();
                self.draft = Some(el);
            }
        });
        reload
    }

    /// The presets: yours, each campaign's, the built-ins. Returns the
    /// [`ui_key`] of one clicked.
    fn preset_list(&self, ui: &mut egui::Ui, lib: &settings::SettingsLibrary, current: &str, lang: &Language) -> Option<String> {
        let mut picked = None;
        // The campaigns that shared presets, by scope, in order.
        let mut campaigns: Vec<(String, String)> = Vec::new();
        for c in lib.campaign.iter().filter_map(|p| p.campaign.as_ref()) {
            if !campaigns.iter().any(|(s, _)| *s == c.scope) {
                campaigns.push((c.scope.clone(), c.campaign.clone()));
            }
        }
        let mut groups: Vec<(String, Vec<&CharacterSettings>, Option<String>)> = vec![(lang.tr("Your presets"), lib.presets.iter().filter(|p| p.is_user()).collect(), Some(lang.tr("None yet: duplicate a preset to make your own.")))];
        for (scope, name) in &campaigns {
            let title = if self.gm_scopes.contains(scope) { lang.tr_fmt("Campaign {0} (yours as GM)", &[name]) } else { lang.tr_fmt("From campaign {0} (read-only)", &[name]) };
            groups.push((title, lib.campaign_presets(scope).collect(), None));
        }
        groups.push((lang.tr("Built-in (read-only)"), lib.presets.iter().filter(|p| p.is_builtin()).collect(), None));
        egui::ScrollArea::vertical().id_salt("settings_preset_list").auto_shrink([false, false]).show(ui, |ui| {
            for (title, presets, empty) in groups {
                crate::workspace::dialog::caption(ui, &title);
                for p in &presets {
                    let k = ui_key(p);
                    let selected = k == current;
                    let mut name = p.name();
                    if selected && self.dirty {
                        name = format!("{name} *");
                    }
                    let r = crate::workspace::dialog::list_row(ui, selected, &name, &build_method_label(&p.build_method(), lang), false);
                    let hover = match (&p.campaign, &p.file) {
                        (Some(c), _) if self.gm_scopes.contains(&c.scope) => lang.tr_fmt("The rules of {0}: its characters use them. Your saved changes reach every player at once.", &[&c.campaign]),
                        (Some(c), _) => lang.tr_fmt("Shared by the GM of {0}. Read-only: duplicate it to make your own.", &[&c.campaign]),
                        (None, Some(f)) => f.display().to_string(),
                        (None, None) => lang.tr("Built-in preset"),
                    };
                    if r.on_hover_text(hover).clicked() && !selected {
                        picked = Some(k);
                    }
                }
                if let Some(e) = empty.filter(|_| presets.is_empty()) {
                    crate::workspace::dialog::note(ui, e);
                }
                ui.add_space(8.0);
            }
        });
        picked
    }

    /// Which preset is shown, whether it can be changed, and whether it has
    /// unsaved changes.
    fn header(&mut self, ui: &mut egui::Ui, preset: &CharacterSettings, editable: bool, engine: &Engine, lang: &Language) {
        let name = self.draft.as_ref().map_or_else(|| preset.name(), |d| d.get("name"));
        let p = crate::theme::ws(ui);
        let (text, muted, warn) = (p.text, p.muted, p.warning);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(lang.tr("Editing")).color(muted));
            let r = ui.label(RichText::new(&name).font(crate::workspace::widgets::bold(16.0)).color(text));
            if let Some(f) = &preset.file {
                r.on_hover_text(f.display().to_string());
            }
            if let Some(c) = preset.campaign.as_ref().filter(|_| editable) {
                ui.label(RichText::new(lang.tr_fmt("the rules of campaign {0}", &[&c.campaign])).color(muted)).on_hover_text(lang.tr("You are this campaign's GM. Saving sends your changes to the campaign: its characters use them, and every player gets them at once."));
            } else if editable {
                ui.label(RichText::new(lang.tr("your preset")).color(muted));
                // Duplicate: here, beside what it copies (one place).
                if crate::workspace::dialog::button(ui, &lang.tr("Duplicate…"), false).on_hover_text(lang.tr("Copy this preset as a new preset of your own")).clicked() {
                    self.dup_name = Some(lang.tr_fmt("{0} (copy)", &[&preset.name()]));
                }
            } else {
                let (what, why) = match &preset.campaign {
                    Some(c) => (
                        lang.tr_fmt("from campaign {0}, read-only", &[&c.campaign]),
                        lang.tr("The campaign's GM shared this preset; the campaign's characters use it. The GM's changes arrive with the campaign. Duplicate it to make your own house rules."),
                    ),
                    None => (lang.tr("built-in, read-only"), lang.tr("Built-in presets cannot be changed. Duplicate this one to make your own house rules.")),
                };
                ui.label(RichText::new(format!("{} {what}", crate::workspace::icons::LOCK_SIMPLE)).color(muted)).on_hover_text(why);
                if crate::workspace::dialog::button(ui, &lang.tr("Duplicate to edit…"), true).on_hover_text(lang.tr("Copy this preset as a new preset of your own and edit the copy")).clicked() {
                    self.dup_name = Some(lang.tr_fmt("{0} (house rules)", &[&preset.name()]));
                }
            }
            if self.dirty {
                ui.label(RichText::new(format!("{} {}", crate::workspace::icons::PENCIL_SIMPLE, lang.tr("Unsaved changes"))).color(warn).strong());
            }
        });
        // A preset of the user's whose campaign (they are its GM) keeps its
        // own copy: editing this one does not change the campaign's.
        if let Some(c) = self.campaign_copy(&engine.settings(), preset) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} {}", crate::workspace::icons::WARNING, lang.tr_fmt("Campaign {0} has its own copy of this file: changes here do not reach it", &[&c.campaign]))).color(warn))
                    .on_hover_text(lang.tr("Edit the campaign's copy under the campaign in this list, or send this preset to the campaign to replace its copy."));
                let send = ui.add_enabled_ui(!self.dirty, |ui| crate::workspace::dialog::button(ui, &lang.tr("Send to the campaign"), false)).inner;
                if send.on_hover_text(lang.tr("Replace the campaign's copy with this preset: every player gets it at once")).on_disabled_hover_text(lang.tr("Save your changes first")).clicked() {
                    let raw = preset.raw.clone();
                    self.send_to_campaign(engine, &c, &raw, c.hash);
                }
            });
        }
        let missing = engine.missing_custom_data(preset);
        if !missing.is_empty() {
            let hint = if preset.campaign.is_some() { lang.tr("Ask your GM for these custom data folders.") } else { String::new() };
            ui.label(RichText::new(format!("{} {} {hint}", crate::workspace::icons::WARNING, lang.tr_fmt("Custom data not installed here: {0}.", &[&missing.join(", ")]))).color(warn));
        }
        ui.add_space(4.0);
    }

    /// The action buttons and messages. Returns true when presets were
    /// written.
    fn footer(&mut self, ui: &mut egui::Ui, engine: &Engine, preset: &CharacterSettings, lang: &Language) -> bool {
        let mut reload = false;
        let done = self.import.ui(ui, engine, lang);
        reload |= self.finish_import(done, lang);
        if let Some((m, err)) = &self.message {
            if *err {
                crate::workspace::dialog::warning(ui, m);
            } else {
                crate::workspace::dialog::note(ui, m);
            }
        }
        if let Some(mut name) = self.dup_name.take() {
            let mut keep = true;
            ui.horizontal_wrapped(|ui| {
                crate::workspace::dialog::label(ui, &lang.tr("Name of the copy"));
                let r = crate::workspace::dialog::text_input(ui, &mut name, "", 240.0);
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let ok = !name.trim().is_empty();
                let create = ui.add_enabled_ui(ok, |ui| crate::workspace::dialog::button(ui, &lang.tr("Create copy"), true)).inner.clicked();
                if ok && (create || enter) {
                    keep = false;
                    reload |= self.run(Then::Duplicate(name.trim().to_owned()), ui.ctx(), Some(engine));
                }
                if crate::workspace::dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    keep = false;
                }
            });
            if keep {
                self.dup_name = Some(name);
            }
        }
        let editable = self.editable(preset);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            // Read-only: no Save or Revert; Duplicate (in the header) is
            // the one action.
            if editable {
            let label = if preset.campaign.is_some() { lang.tr("Save for the campaign") } else { lang.tr("Save house rules") };
            let save = ui.add_enabled_ui(self.dirty, |ui| crate::workspace::dialog::button(ui, &label, true)).inner;
            if save.on_disabled_hover_text(lang.tr("No changes to save")).clicked() {
                reload |= self.save(engine);
            }
            if ui.add_enabled_ui(self.dirty, |ui| crate::workspace::dialog::button(ui, &lang.tr("Revert"), false)).inner.on_hover_text(lang.tr("Drop the unsaved changes")).clicked() {
                self.revert();
            }
            ui.separator();
            }
            if crate::workspace::dialog::button(ui, &lang.tr("Export…"), false).on_hover_text(lang.tr("Save this preset as a settings file to share, e.g. with your players. Chummer5a reads it too.")).clicked() {
                let file = if !preset.is_builtin() && preset.key().to_ascii_lowercase().ends_with(".xml") { preset.key() } else { format!("{}.xml", settings::file_stem_for(&preset.name())) };
                // The dialog and the write on their own thread.
                let preset = preset.clone();
                crate::bg::spawn(ui.ctx(), format!("{}settings-export", crate::app_io::STATUS), lang.tr("Exporting…"), move || {
                    let out = rfd::FileDialog::new().add_filter("Chummer settings", &["xml"]).set_file_name(file).save_file()?;
                    Some(match settings::export(&preset, &out) {
                        Ok(()) => (format!("Saved {}", crate::app_io::shown_name(&out)), false),
                        Err(e) => (format!("Could not save: {e}"), true),
                    })
                });
            }
            if crate::workspace::dialog::button(ui, &lang.tr("Import settings file…"), false).on_hover_text(lang.tr("Install a settings file someone shared, e.g. your GM's house rules.")).clicked() {
                reload |= self.run(Then::Import, ui.ctx(), Some(engine));
            }
        });
        reload
    }

    /// The shown page. Returns true when `el` changed.
    fn page_ui(&mut self, ui: &mut egui::Ui, el: &mut Element, editable: bool, engine: &Engine, lang: &Language) -> bool {
        match self.page {
            Page::General => general_ui(ui, el, editable, engine, lang),
            Page::Options => indexed_page(ui, el, editable, crate::settings_defs::OPTIONS, false, &mut self.option_filter, &mut self.jump, lang),
            Page::KarmaCosts => indexed_page(ui, el, editable, crate::settings_defs::KARMA, true, &mut self.option_filter, &mut self.jump, lang),
            Page::Books => {
                if self.linked.as_ref().is_none_or(|(at, _)| at.elapsed().as_secs() >= 3) {
                    let lib = sources::SourcebookLibrary::load();
                    let codes = lib.books.iter().filter(|(_, b)| b.path.is_some()).map(|(c, _)| c.clone()).collect();
                    self.linked = Some((std::time::Instant::now(), codes));
                }
                let linked = self.linked.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
                books_ui(ui, el, editable, &mut self.book_filter, &sources::book_list(&engine.store), &linked, lang)
            }
            Page::CustomData => custom_data_ui(ui, el, editable, engine, lang),
        }
    }
}

/// How the window names a preset: its key, or for a campaign's shared
/// preset the campaign scope and its key (a user file may have the same
/// key).
pub(crate) fn ui_key(p: &CharacterSettings) -> String {
    match &p.campaign {
        Some(c) => format!("campaign:{}:{}", c.scope, c.key),
        None => p.key(),
    }
}

/// The preset whose [`ui_key`] is `key`.
fn by_key<'a>(lib: &'a settings::SettingsLibrary, key: &str) -> Option<&'a CharacterSettings> {
    lib.presets.iter().chain(&lib.campaign).find(|p| ui_key(p) == key)
}

/// The row of page tabs. Returns the page clicked.
fn page_tabs(ui: &mut egui::Ui, page: Page, lang: &Language) -> Option<Page> {
    let labels: Vec<String> = Page::ALL.iter().map(|p| lang.tr(p.label())).collect();
    let mut picked = None;
    let font = egui::FontId::proportional(12.5);
    let need: f32 = labels.iter().map(|l| ui.painter().layout_no_wrap(l.clone(), font.clone(), egui::Color32::PLACEHOLDER).size().x + 15.0).sum();
    if need + 4.0 <= ui.available_width() {
        let items: Vec<&str> = labels.iter().map(String::as_str).collect();
        let at = Page::ALL.iter().position(|p| *p == page).unwrap_or(0);
        return crate::workspace::controls::tabs(ui, &items, at).map(|i| Page::ALL[i]);
    }
    // Too narrow for the segmented switch: buttons that wrap.
    ui.horizontal_wrapped(|ui| {
        for (p, l) in Page::ALL.iter().zip(&labels) {
            let look = if *p == page { crate::workspace::widgets::Look::Primary } else { crate::workspace::widgets::Look::Ghost };
            if crate::workspace::widgets::button(ui, None, l, look, 24.0).clicked() {
                picked = Some(*p);
            }
        }
    });
    picked
}

/// Name, build method, priority table and the numeric values.
fn general_ui(ui: &mut egui::Ui, el: &mut Element, editable: bool, engine: &Engine, lang: &Language) -> bool {
    let mut dirty = false;
    let ws = crate::theme::ws(ui);
    if !editable {
        // Read-only: the values as text.
        egui::Grid::new("set_general").num_columns(2).spacing([24.0, 8.0]).show(ui, |ui| {
            let row = |ui: &mut egui::Ui, k: String, v: String| {
                ui.label(RichText::new(k).color(ws.muted));
                ui.label(RichText::new(v).font(crate::workspace::widgets::bold(13.0)).color(ws.text));
                ui.end_row();
            };
            row(ui, lang.tr("Name"), el.get("name"));
            row(ui, lang.tr("Build method"), build_method_label(&el.get("buildmethod"), lang));
            let pt = el.get("prioritytable");
            row(ui, lang.tr("Priority table"), if pt.is_empty() { "—".into() } else { pt });
        });
    } else {
    egui::Grid::new("set_general").num_columns(2).striped(true).show(ui, |ui| {
        ui.label(lang.tr("Name"));
        let mut name = el.get("name");
        if crate::workspace::dialog::text_input(ui, &mut name, "", 240.0).changed() {
            el.set_child_text("name", name);
            dirty = true;
        }
        ui.end_row();
        ui.label(lang.tr("Build method"));
        // Four ways to build: a switch, one click.
        let methods = ["Priority", "SumtoTen", "Karma", "LifeModule"];
        let bm = el.get("buildmethod");
        let labels: Vec<String> = methods.iter().map(|m| build_method_label(m, lang)).collect();
        let items: Vec<(&str, &str)> = labels.iter().map(|l| (l.as_str(), "")).collect();
        let at = methods.iter().position(|m| *m == bm).unwrap_or(0);
        if let Some(k) = crate::workspace::widgets::segmented(ui, &items, at, 24.0) {
            if methods[k] != bm {
                el.set_child_text("buildmethod", methods[k]);
                dirty = true;
            }
        }
        ui.end_row();
        ui.label(lang.tr("Priority table"));
        let mut pt = el.get("prioritytable");
        let mut tables = priority_tables(engine);
        if !pt.is_empty() && !tables.contains(&pt) {
            tables.push(pt.clone());
        }
        crate::combo::Combo::from_id_salt("set_pt").selected_text(pt.clone()).show_ui(ui, |ui| {
            for t in &tables {
                if crate::combo::selectable_value(ui, &mut pt, t.clone(), t).changed() {
                    el.set_child_text("prioritytable", pt.clone());
                    dirty = true;
                }
            }
        });
        ui.end_row();
    });
    }
    // The creation budget, as the Options page's rows.
    ui.add_space(10.0);
    ui.label(crate::workspace::widgets::overline(&lang.tr("Creation budget"), &ws));
    ui.add_space(2.0);
    for o in crate::settings_defs::BUDGET {
        dirty |= opt_row(ui, el, o, false, editable, lang);
    }
    dirty
}

/// The priority tables `priorities.xml` names.
fn priority_tables(engine: &Engine) -> Vec<String> {
    let Ok(doc) = engine.store.doc("priorities.xml") else { return Vec::new() };
    doc.child("prioritytables").map(|t| t.children_named("prioritytable").map(Element::text).collect()).unwrap_or_default()
}

/// An option's value now: from `<karmacost>` for karma costs; its
/// default (or none) when the preset does not have it.
fn opt_value(el: &Element, o: &crate::settings_defs::Opt, karma: bool) -> String {
    let own = if karma { el.child("karmacost").and_then(|k| k.child_text(o.key)) } else { el.child_text(o.key) };
    own.or_else(|| o.default.map(str::to_owned)).unwrap_or_else(|| match o.kind {
        crate::settings_defs::Kind::Flag => "False".into(),
        crate::settings_defs::Kind::Int(..) => "0".into(),
        crate::settings_defs::Kind::Text => String::new(),
    })
}

fn set_opt(el: &mut Element, o: &crate::settings_defs::Opt, karma: bool, v: &str) {
    if karma {
        el.child_or_insert("karmacost").set_child_text(o.key, v);
    } else {
        el.set_child_text(o.key, v);
    }
}

/// Whether the option differs from the core rules' value.
fn opt_changed(el: &Element, o: &crate::settings_defs::Opt, karma: bool) -> bool {
    use crate::settings_defs::Kind;
    let Some(d) = o.default else { return false };
    let v = opt_value(el, o, karma);
    match o.kind {
        Kind::Flag => v.trim().eq_ignore_ascii_case("true") != d.eq_ignore_ascii_case("true"),
        Kind::Int(..) => v.trim().parse::<f64>().ok() != d.parse::<f64>().ok(),
        Kind::Text => v.trim() != d,
    }
}

/// Whether an option shows: its parent switch on (a sub-option).
fn opt_shown(el: &Element, o: &crate::settings_defs::Opt) -> bool {
    o.needs.is_none_or(|n| el.get_bool(n).unwrap_or(false))
}

/// One option: a toggle (its label on it), or its label and a stepper or
/// a field; a mark and a reset when it differs from the core rules; its
/// help under it. Returns true when it changed.
fn opt_row(ui: &mut egui::Ui, el: &mut Element, o: &crate::settings_defs::Opt, karma: bool, editable: bool, lang: &Language) -> bool {
    use crate::settings_defs::Kind;
    use crate::workspace::{icons, widgets};
    let ws = crate::theme::ws(ui);
    let mut dirty = false;
    let indent = if o.needs.is_some() { 26.0 } else { 0.0 };
    let label = lang.tr(o.label);
    let changed = opt_changed(el, o, karma);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(indent);
        if o.needs.is_some() {
            ui.label(icons::icon(icons::ARROW_ELBOW_DOWN_RIGHT, 12.0, ws.muted));
        }
        if !editable {
            // Read-only: the value as text, nothing that looks clickable.
            ro_value(ui, &label, &opt_value(el, o, karma), o.kind, indent, changed, lang);
            return;
        }
        ui.add_enabled_ui(editable, |ui| {
            let v = opt_value(el, o, karma);
            match o.kind {
                Kind::Flag => {
                    let on = v.trim().eq_ignore_ascii_case("true");
                    if widgets::toggle_pill(ui, on, &label).clicked() {
                        set_opt(el, o, karma, if on { "False" } else { "True" });
                        dirty = true;
                    }
                }
                Kind::Int(min, max) => {
                    let (r, _) = ui.allocate_exact_size(egui::vec2((300.0 - indent).max(160.0), 24.0), egui::Sense::hover());
                    ui.painter().text(egui::pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, &label, egui::FontId::proportional(12.5), ws.text);
                    let mut n: i32 = v.trim().parse::<f64>().map_or(0, |f| f.round() as i32);
                    if widgets::num_stepper(ui, ("set_opt", o.key), &mut n, min, max, &lang.tr_fmt("Lower {0}", &[&label]), &lang.tr_fmt("Raise {0}", &[&label])).changed() {
                        set_opt(el, o, karma, &n.to_string());
                        dirty = true;
                    }
                }
                Kind::Text => {
                    let (r, _) = ui.allocate_exact_size(egui::vec2((300.0 - indent).max(160.0), 24.0), egui::Sense::hover());
                    ui.painter().text(egui::pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, &label, egui::FontId::proportional(12.5), ws.text);
                    let mut t = v.clone();
                    let w = (ui.available_width() - 60.0).clamp(120.0, 240.0);
                    if widgets::text_field(ui, &mut t, o.default.unwrap_or(""), w).changed() {
                        set_opt(el, o, karma, &t);
                        dirty = true;
                    }
                }
            }
            // Changed from the core rules: a dot, and one click back.
            if changed {
                ui.add_space(4.0);
                let (dot, resp) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, ws.accent);
                resp.on_hover_text(lang.tr("Changed from the core rules"));
                let d = o.default.unwrap_or("");
                let shown = match o.kind {
                    Kind::Flag if d.eq_ignore_ascii_case("true") => lang.tr("on"),
                    Kind::Flag => lang.tr("off"),
                    _ => d.to_owned(),
                };
                if widgets::icon_button(ui, icons::ARROW_COUNTER_CLOCKWISE, 20.0).on_hover_text(lang.tr_fmt("Back to the core rules ({0})", &[&shown])).clicked() {
                    set_opt(el, o, karma, d);
                    dirty = true;
                }
            }
        });
    });
    if !o.help.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(indent + if o.needs.is_some() { 18.0 } else { 0.0 } + 2.0);
            ui.add(egui::Label::new(RichText::new(lang.tr(o.help)).size(11.0).color(ws.muted)).wrap());
        });
    }
    dirty
}

/// An option of a read-only preset: a mark and its label for a switch,
/// the label and the value for a number or a text; the accent dot when
/// it differs from the core rules.
#[allow(clippy::too_many_arguments)]
fn ro_value(ui: &mut egui::Ui, label: &str, v: &str, kind: crate::settings_defs::Kind, indent: f32, changed: bool, lang: &Language) {
    use crate::settings_defs::Kind;
    use crate::workspace::icons;
    let ws = crate::theme::ws(ui);
    match kind {
        Kind::Flag => {
            let on = v.trim().eq_ignore_ascii_case("true");
            let (glyph, c) = if on { (icons::CHECK, ws.accent) } else { (icons::MINUS, ws.muted) };
            ui.label(icons::icon(glyph, 13.0, c)).on_hover_text(if on { lang.tr("on") } else { lang.tr("off") });
            ui.label(RichText::new(label).size(12.5).color(if on { ws.text } else { ws.muted }));
        }
        Kind::Int(..) | Kind::Text => {
            let (r, _) = ui.allocate_exact_size(egui::vec2((300.0 - indent).max(160.0), 20.0), egui::Sense::hover());
            ui.painter().text(egui::pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(12.5), ws.text);
            let shown = if matches!(kind, Kind::Int(..)) { v.trim().parse::<f64>().map_or(0, |f| f.round() as i32).to_string() } else { v.to_owned() };
            ui.label(RichText::new(if shown.is_empty() { "—".to_owned() } else { shown }).font(crate::workspace::widgets::bold(12.5)).color(ws.text));
        }
    }
    if changed {
        ui.add_space(4.0);
        let (dot, resp) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, ws.accent);
        resp.on_hover_text(lang.tr("Changed from the core rules"));
    }
}

/// A page of options by section: the sections on the left (each with
/// how many differ from the core rules; a click scrolls to it), the
/// options on the right, with the search on top. Returns true when an
/// option changed.
#[allow(clippy::too_many_arguments)]
fn indexed_page(ui: &mut egui::Ui, el: &mut Element, editable: bool, list: &[crate::settings_defs::Opt], karma: bool, filter: &mut String, jump: &mut Option<&'static str>, lang: &Language) -> bool {
    use crate::workspace::widgets;
    let ws = crate::theme::ws(ui);
    let mut dirty = false;
    crate::workspace::dialog::search(ui, filter, &lang.tr(if karma { "Find a karma cost" } else { "Find an option" }), 260.0);
    ui.add_space(6.0);
    let needle = filter.trim().to_lowercase();
    let shown: Vec<&crate::settings_defs::Opt> = list
        .iter()
        .filter(|o| opt_shown(el, o) || !needle.is_empty())
        .filter(|o| needle.is_empty() || crate::combo::matches(&format!("{} {} {}", lang.tr(o.label), lang.tr(o.help), lang.tr(o.section)).to_lowercase(), &needle))
        .collect();
    let sections = crate::settings_defs::sections(list);
    let h = ui.available_height();
    ui.horizontal_top(|ui| {
        // The index.
        ui.allocate_ui_with_layout(egui::vec2(170.0, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(170.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            for sec in &sections {
                let n = shown.iter().filter(|o| o.section == *sec).count();
                let changed = list.iter().filter(|o| o.section == *sec && opt_changed(el, o, karma)).count();
                let r = ui.add_enabled_ui(n > 0, |ui| {
                    ui.horizontal(|ui| {
                        let b = widgets::button(ui, None, &lang.tr(sec), widgets::Look::Ghost, 24.0);
                        if changed > 0 {
                            ui.label(RichText::new(changed.to_string()).size(10.5).color(ws.accent)).on_hover_text(lang.tr_fmt("{0} changed from the core rules", &[&changed]));
                        }
                        b
                    })
                    .inner
                });
                if r.inner.clicked() {
                    *jump = Some(sec);
                }
            }
        });
        // A hairline between the index and the options.
        let (r, _) = ui.allocate_exact_size(egui::vec2(1.0, h), egui::Sense::hover());
        ui.painter().rect_filled(r, 0.0, ws.divider);
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt(("settings_indexed", karma)).auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical(|ui| {
                for sec in &sections {
                    let items: Vec<&&crate::settings_defs::Opt> = shown.iter().filter(|o| o.section == *sec).collect();
                    if items.is_empty() {
                        continue;
                    }
                    ui.add_space(8.0);
                    let r = ui.label(widgets::overline(&lang.tr(sec), &ws));
                    if *jump == Some(*sec) {
                        r.scroll_to_me(Some(egui::Align::TOP));
                        *jump = None;
                    }
                    for o in items {
                        dirty |= opt_row(ui, el, o, karma, editable, lang);
                    }
                }
                if shown.is_empty() {
                    crate::workspace::dialog::note(ui, lang.tr("Nothing matches."));
                }
            });
        });
    });
    dirty
}

/// The books whose code or name contain every word of `query` (any case).
pub(crate) fn filter_books<'a>(books: &'a [sources::BookInfo], query: &str) -> Vec<&'a sources::BookInfo> {
    let needle = query.trim().to_lowercase();
    books.iter().filter(|b| crate::combo::matches(&format!("{} {}", b.code, b.name).to_lowercase(), &needle)).collect()
}

/// The preset's enabled book codes.
fn enabled_books(el: &Element) -> Vec<String> {
    el.child("books").map(|b| b.children_named("book").map(Element::text).collect()).unwrap_or_default()
}

fn set_books(el: &mut Element, codes: Vec<String>) {
    let books = el.child_or_insert("books");
    books.children.clear();
    for b in codes {
        books.push(Element::with_text("book", b));
    }
}

/// The sourcebooks with a search and All / None / Mine (those with a
/// PDF linked, marked in the list).
fn books_ui(ui: &mut egui::Ui, el: &mut Element, editable: bool, filter: &mut String, books: &[sources::BookInfo], linked: &std::collections::HashSet<String>, lang: &Language) -> bool {
    let ws = crate::theme::ws(ui);
    let enabled = enabled_books(el);
    let mut set = enabled.clone();
    let on = books.iter().filter(|b| b.permanent || set.contains(&b.code)).count();
    ui.horizontal_wrapped(|ui| {
        crate::workspace::dialog::search(ui, filter, &lang.tr("Search books (code or name)"), 260.0);
        if editable {
            if crate::workspace::dialog::button(ui, &lang.tr("All"), false).on_hover_text(lang.tr("Enable every book")).clicked() {
                set = books.iter().map(|b| b.code.clone()).collect();
            }
            if crate::workspace::dialog::button(ui, &lang.tr("None"), false).on_hover_text(lang.tr("Only the core rulebook, which is always enabled")).clicked() {
                set = books.iter().filter(|b| b.permanent).map(|b| b.code.clone()).collect();
            }
            let mine = books.iter().filter(|b| linked.contains(&b.code)).count();
            let r = ui.add_enabled_ui(mine > 0, |ui| crate::workspace::dialog::button(ui, &lang.tr("Mine"), false)).inner;
            if r.on_hover_text(lang.tr("Only the books you have a PDF of (and the core rulebook)")).on_disabled_hover_text(lang.tr("No PDFs linked yet: Settings → Sourcebooks")).clicked() {
                set = books.iter().filter(|b| b.permanent || linked.contains(&b.code)).map(|b| b.code.clone()).collect();
            }
        }
        crate::workspace::dialog::note(ui, lang.tr_fmt("{0} of {1} enabled", &[&on, &books.len()]));
    });
    ui.add_space(4.0);
    let shown = filter_books(books, filter);
    {
        egui::Grid::new("set_books").num_columns(2).striped(true).show(ui, |ui| {
            for b in &shown {
                let mut checked = b.permanent || set.contains(&b.code);
                if !editable {
                    ro_check(ui, checked, &b.code);
                } else {
                let r = ui.add_enabled_ui(!b.permanent, |ui| crate::workspace::dialog::check(ui, &mut checked, &b.code)).inner;
                if b.permanent {
                    r.on_disabled_hover_text(lang.tr("The core rulebook is always enabled"));
                } else if r.changed() {
                    if checked {
                        set.push(b.code.clone());
                    } else {
                        set.retain(|x| *x != b.code);
                    }
                }
                }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let have = linked.contains(&b.code);
                    let (glyph, color, tip) = if have { (crate::workspace::icons::BOOK_OPEN, ws.accent, lang.tr("You have its PDF")) } else { (crate::workspace::icons::BOOK, ws.divider, lang.tr("No PDF linked (Settings → Sourcebooks)")) };
                    ui.label(crate::workspace::icons::icon(glyph, 13.0, color)).on_hover_text(tip);
                    ui.label(&b.name);
                });
                ui.end_row();
            }
        });
    }
    if shown.is_empty() {
        crate::workspace::dialog::note(ui, lang.tr("No books match."));
    }
    if set != enabled {
        set_books(el, set);
        return true;
    }
    false
}

/// A read-only check: a mark and the text, nothing to click.
fn ro_check(ui: &mut egui::Ui, on: bool, text: &str) {
    use crate::workspace::icons;
    let ws = crate::theme::ws(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (glyph, c) = if on { (icons::CHECK, ws.accent) } else { (icons::MINUS, ws.divider) };
        ui.label(icons::icon(glyph, 13.0, c));
        ui.label(RichText::new(text).color(if on { ws.text } else { ws.muted }));
    });
}

/// Display name of a `<buildmethod>` value.
pub(crate) fn build_method_label(m: &str, lang: &Language) -> String {
    match m {
        "SumtoTen" => lang.tr("Sum-to-Ten"),
        "LifeModule" => lang.tr("Life Modules"),
        "Karma" => lang.tr("Point Buy"),
        _ => lang.tr(m),
    }
}

/// "Open folder" for the user's custom data folder, with its path; a
/// failure to open it shows under the button.
fn user_folder_row(ui: &mut egui::Ui, lang: &Language) {
    let dir = chummer_core::paths::user_dir(chummer_core::paths::UserDir::CustomData);
    let err_id = egui::Id::new("custom_data_folder_error");
    ui.horizontal_wrapped(|ui| {
        if crate::prefs::open_button(ui, lang, "Open folder").on_hover_text(lang.tr("Put your own custom data folders here; they are listed at the next start")).clicked() {
            let res = dir.as_deref().map_or_else(|| Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no home folder")), crate::prefs::open_folder);
            let msg = res.err().map(|e| format!("{e}"));
            ui.ctx().data_mut(|d| d.insert_temp(err_id, msg));
        }
        if let Some(d) = &dir {
            ui.weak(d.display().to_string());
        }
    });
    if let Some(msg) = ui.ctx().data(|d| d.get_temp::<Option<String>>(err_id)).flatten() {
        ui.colored_label(ui.visuals().warn_fg_color, msg);
    }
    ui.add_space(4.0);
}

/// Toggle custom data directories for a preset. Writes Chummer's
/// `<customdatadirectorynames>` layout (directoryname, order, enabled).
fn custom_data_ui(ui: &mut egui::Ui, el: &mut Element, editable: bool, engine: &Engine, lang: &Language) -> bool {
    use chummer_core::custom_data;
    let dirs = engine.custom_data_directories();
    user_folder_row(ui, lang);
    if dirs.is_empty() {
        ui.weak(lang.tr("No custom data directories found."));
        return false;
    }
    let enabled: Vec<String> = custom_data::enabled_directories(el, dirs).iter().map(|d| d.name.clone()).collect();
    let mut set = enabled.clone();
    for d in dirs {
        let mut on = set.contains(&d.name);
        let r = if editable { crate::workspace::dialog::check(ui, &mut on, &d.name) } else { ui.horizontal(|ui| ro_check(ui, on, &d.name)).response };
        let r = match d.manifest.as_ref().and_then(|m| m.description("en-us")) {
            Some(desc) => r.on_hover_text(desc),
            None => r,
        };
        if r.changed() {
            if on {
                set.push(d.name.clone());
            } else {
                set.retain(|n| *n != d.name);
            }
        }
    }
    let chosen: Vec<&custom_data::CustomDataDirectory> = dirs.iter().filter(|d| set.contains(&d.name)).collect();
    for (dir, msg) in custom_data::check_dependencies(&chosen) {
        ui.colored_label(ui.visuals().warn_fg_color, format!("{dir}: {msg}"));
    }
    if set == enabled {
        return false;
    }
    let list = el.child_or_insert("customdatadirectorynames");
    list.children.clear();
    for (i, d) in chosen.iter().enumerate() {
        let mut e = Element::new("customdatadirectoryname");
        e.push(Element::with_text("directoryname", d.save_key()));
        e.push(Element::with_text("order", i.to_string()));
        e.push(Element::with_text("enabled", "True"));
        list.push(e);
    }
    true
}

impl crate::App {
    /// Read the settings presets again after one was added, imported or
    /// saved, and let open characters and the GM screen use them.
    pub(crate) fn reload_settings(&mut self) {
        if let Err(e) = self.engine.reload_settings() {
            self.status = Some((format!("Could not read the settings presets: {e}"), true));
            return;
        }
        self.follow_settings();
    }

    /// When the presets changed (a reload, a campaign's shared presets
    /// arriving or going): open characters and the GM screen resolve
    /// theirs again, and a hosted campaign sends the GM's changed presets.
    pub(crate) fn follow_settings(&mut self) {
        let rev = self.engine.settings_rev();
        if rev == self.settings_rev {
            return;
        }
        self.settings_rev = rev;
        for v in &mut self.views {
            v.refresh_settings(&self.engine);
        }
        if let Some(gm) = self.gm.as_mut() {
            gm.settings_changed(&self.engine);
        }
    }
}

/// Ask for Settings › House rules showing option `key` (a chip elsewhere
/// that says a house rule is on). `App::settings_requests` opens it.
pub fn request_option(ctx: &egui::Context, key: &'static str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings_option_request"), key));
}

/// The option asked for with [`request_option`], once.
pub fn take_option_request(ctx: &egui::Context) -> Option<&'static str> {
    ctx.data_mut(|d| d.remove_temp::<&'static str>(egui::Id::new("settings_option_request")))
}
