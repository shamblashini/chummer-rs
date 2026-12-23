//! The first-start setup: a short dialog on the very first start
//! (no gui.ini yet), skippable at every step and re-opened from Settings →
//! About & help. Steps: the basics
//! (language, colours, name, updates), sourcebooks, and a finish page with
//! shortcuts.
//! Choices apply at once, so the dialog itself turns into the picked
//! theme.

use eframe::egui::{self, RichText};

use crate::theme::{self, ThemeKind};
use crate::workspace::dialog;
use crate::workspace::widgets::{self, Look};
use crate::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Basics,
    Sourcebooks,
    Finish,
}

impl Step {
    pub const ALL: [Step; 3] = [Step::Basics, Step::Sourcebooks, Step::Finish];

    pub fn index(self) -> usize {
        Step::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// The step's title (English; goes through `lang.tr`).
    pub fn title(self) -> &'static str {
        match self {
            Step::Basics => "Welcome to chummer-rs",
            Step::Sourcebooks => "Sourcebooks",
            Step::Finish => "All set",
        }
    }
}

/// What the finish page's shortcuts ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    NewCharacter,
    OpenFile,
    JoinCampaign,
}

/// Height the setup's header, buttons and margins take besides its steps.
const SETUP_CHROME: f32 = 240.0;

/// How a frame of the setup ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Still open.
    Open,
    /// Finished (with a shortcut picked) or skipped.
    Done(Option<Shortcut>),
}

/// The setup's state.
pub struct Setup {
    pub step: Step,
    /// The online name typed so far.
    pub name: String,
    pub check_updates: bool,
}

impl Setup {
    pub fn new(name: String, check_updates: bool) -> Setup {
        Setup { step: Step::Basics, name, check_updates }
    }

    /// The next step; false on the last one.
    pub fn next(&mut self) -> bool {
        match Step::ALL.get(self.step.index() + 1) {
            Some(s) => {
                self.step = *s;
                true
            }
            None => false,
        }
    }

    pub fn back(&mut self) {
        if let Some(i) = self.step.index().checked_sub(1) {
            self.step = Step::ALL[i];
        }
    }

    pub fn is_last(&self) -> bool {
        self.step == Step::Finish
    }
}

/// Whether the setup opens at start: never with `--theme`,
/// else on the very first start (no gui.ini and nothing saved by an
/// earlier run), or when gui.ini says `setup_done=false`.
pub fn should_show(gui_ini: Option<&str>, ran_before: bool, look_from_command_line: bool) -> bool {
    if look_from_command_line {
        return false;
    }
    match gui_ini {
        None => !ran_before,
        Some(t) => theme::config_get(t, crate::prefs::SETUP_DONE).is_some_and(|v| v == "false"),
    }
}

/// A primary, secondary or ghost button.
fn button(ui: &mut egui::Ui, text: &str, look: Look) -> egui::Response {
    widgets::button(ui, None, text, look, 28.0)
}

/// A choice card, with a highlighted border when `selected`.
fn choice(ui: &mut egui::Ui, id: &str, selected: bool, width: f32, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let t = theme::current(ui.ctx());
    let r = widgets::click_card(ui, id, width, add).0;
    if selected {
        let color = t.ws.primary;
        ui.painter().rect_stroke(r.rect, egui::CornerRadius::same(7), egui::Stroke::new(2.0_f32, color), egui::StrokeKind::Inside);
    }
    r
}

impl App {
    /// Open the setup (first start, Help or Preferences).
    pub(crate) fn open_setup(&mut self) {
        self.ux.setup = Some(Setup::new(self.online.settings.name.clone(), self.ux.prefs.check_updates));
    }

    /// The setup dialog, while open.
    pub(crate) fn setup_window(&mut self, ctx: &egui::Context) {
        let Some(mut s) = self.ux.setup.take() else { return };
        let outcome = self.setup_ui(ctx, &mut s);
        match outcome {
            Outcome::Open => self.ux.setup = Some(s),
            Outcome::Done(shortcut) => {
                self.setup_done(&s);
                match shortcut {
                    Some(Shortcut::NewCharacter) => self.wizard = Some(crate::wizard::Wizard::new()),
                    Some(Shortcut::OpenFile) => self.open_dialog(),
                    Some(Shortcut::JoinCampaign) => self.online.join = Some((String::new(), self.online.display_name())),
                    None => {}
                }
            }
        }
    }

    /// Keep what the setup chose: gui.ini (`setup_done`, appearance,
    /// `check_updates`) and the online name.
    fn setup_done(&mut self, s: &Setup) {
        let mut errors = Vec::new();
        if let Err(e) = theme::save_appearance(&self.appearance) {
            errors.push(e.to_string());
        }
        self.ux.prefs.check_updates = s.check_updates;
        // The notice was on the first step.
        if crate::lang_notice::needs_notice(&self.lang.code, &self.ux.prefs.notice_seen) {
            self.ux.prefs.notice_seen.push(self.lang.code.clone());
        }
        self.ux.notice = None;
        if let Err(e) = self.ux.prefs.save() {
            errors.push(e.to_string());
        }
        if let Err(e) = theme::save_value(crate::prefs::SETUP_DONE, "true") {
            errors.push(e.to_string());
        }
        let name = s.name.trim().to_owned();
        if name != self.online.settings.name {
            self.online.settings.name = name;
            if let Err(e) = self.online.settings.save() {
                errors.push(e.to_string());
            }
        }
        if !errors.is_empty() {
            self.status = Some((format!("Could not save the settings: {}", errors.join("; ")), true));
        }
    }

    fn setup_ui(&mut self, ctx: &egui::Context, s: &mut Setup) -> Outcome {
        let t = theme::current(ctx);
        let mut outcome = Outcome::Open;
        let mut new_language = None;
        let mut open_files = false;
        let mut new_look = None;
        // The steps scroll in what the app window leaves after the header
        // and the buttons, so the buttons stay on screen in a short window.
        let body = (ctx.content_rect().height() - SETUP_CHROME).clamp(120.0, 400.0);
        let width = (ctx.content_rect().width() - 80.0).clamp(280.0, 640.0);
        dialog::modal(ctx, "first_start_setup", width, |ui| {
            // Header: the steps as dots and the step's title.
            ui.horizontal(|ui| {
                for (i, step) in Step::ALL.iter().enumerate() {
                    let done = i <= s.step.index();
                    let color = if done { t.ws.primary } else { t.ws.control };
                    let (r, _) = ui.allocate_exact_size(egui::vec2(if *step == s.step { 22.0 } else { 10.0 }, 6.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, egui::CornerRadius::same(3), color);
                }
                ui.add_space(8.0);
                ui.weak(self.lang.tr_fmt("Step {0} of {1}", &[&(s.step.index() + 1), &Step::ALL.len()]));
            });
            ui.add_space(6.0);
            let title = self.lang.tr(s.step.title());
            ui.label(RichText::new(title).font(widgets::bold(19.0)).color(t.ws.text));
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height(body).auto_shrink([false, true]).show(ui, |ui| {
                ui.set_min_height(body.min(340.0));
                match s.step {
                    Step::Basics => {
                        dialog::note(ui, self.lang.tr("Everything here can be changed later in Settings."));
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            widgets::form_label(ui, &self.lang.tr("Language"));
                            let current = self.languages.iter().find(|(c, _)| *c == self.lang.code).map_or_else(|| self.lang.code.clone(), |(_, n)| n.clone());
                            crate::combo::Combo::from_id_salt("setup_language").selected_text(current).width(240.0).show_ui(ui, |ui| {
                                crate::cjk::want(ui.ctx(), &self.lang.code);
                                for (code, name) in &self.languages {
                                    if crate::combo::selectable_label(ui, self.lang.code == *code, name).clicked() && self.lang.code != *code {
                                        new_language = Some(code.clone());
                                    }
                                }
                            });
                        });
                        if !self.lang.code.starts_with("en") {
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                widgets::form_label(ui, "");
                                ui.vertical(|ui| dialog::note(ui, crate::lang_notice::notice_text(&self.lang)));
                            });
                        }
                        ui.add_space(12.0);
                        ui.horizontal_top(|ui| {
                            widgets::form_label(ui, &self.lang.tr("Theme"));
                            for k in ThemeKind::ALL {
                                let p = theme::Theme::of(k);
                                let r = choice(ui, k.as_str(), self.appearance.kind() == k, 180.0, |ui| {
                                    // A swatch of the theme's colours.
                                    let (rect, _) = ui.allocate_exact_size(egui::vec2(154.0, 62.0), egui::Sense::hover());
                                    let (ground, card, ink, accent) = (p.ws.ground, p.ws.raised, p.ws.text, p.ws.primary);
                                    ui.painter().rect_filled(rect, egui::CornerRadius::same(5), ground);
                                    let c = egui::Rect::from_min_size(rect.min + egui::vec2(10.0, 9.0), egui::vec2(100.0, 44.0));
                                    ui.painter().rect_filled(c, egui::CornerRadius::same(4), card);
                                    ui.painter().rect_filled(egui::Rect::from_min_size(c.min + egui::vec2(10.0, 10.0), egui::vec2(70.0, 6.0)), egui::CornerRadius::same(2), ink);
                                    ui.painter().rect_filled(egui::Rect::from_min_size(c.min + egui::vec2(10.0, 25.0), egui::vec2(44.0, 9.0)), egui::CornerRadius::same(2), accent);
                                    ui.add_space(4.0);
                                    ui.label(theme::strong(ui, self.lang.tr(k.label())));
                                });
                                if r.clicked() {
                                    new_look = Some(self.appearance.with_kind(k));
                                }
                            }
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            widgets::form_label(ui, &self.lang.tr("Your name"));
                            let hint = self.online.display_name();
                            widgets::text_field(ui, &mut s.name, &hint, 240.0).on_hover_text(self.lang.tr("What the GM and the other players see in an online campaign"));
                        });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            widgets::form_label(ui, &self.lang.tr("Updates"));
                            if widgets::toggle_pill(ui, s.check_updates, &self.lang.tr("Check for updates when the app starts")).clicked() {
                                s.check_updates = !s.check_updates;
                            }
                        });
                    }
                    Step::Sourcebooks => {
                        ui.label(self.lang.tr("Link your sourcebook PDFs, and a reference like \"SR5 p. 143\" opens that page. Take the links from Chummer5a, or find the books in a folder."));
                        ui.add_space(8.0);
                        if self.sources_window.quick_ui(ui, &mut self.pdfs, &self.lang) {
                            if let Err(e) = self.pdfs.save() {
                                self.status = Some((format!("Could not save sourcebook settings: {e}"), true));
                            }
                        }
                    }
                    Step::Finish => {
                        ui.label(self.lang.tr("What would you like to do first?"));
                        ui.add_space(10.0);
                        for (shortcut, glyph, text, note) in [
                            (Shortcut::NewCharacter, "✨", self.lang.tr("New Character…"), self.lang.tr("Build a runner step by step")),
                            (Shortcut::OpenFile, "📂", self.lang.tr("Open…"), self.lang.tr("A .chum5 or .chum5lz file from Chummer5a or chummer-rs")),
                            (Shortcut::JoinCampaign, "🎭", self.lang.tr("Join Campaign…"), self.lang.tr("Play in a GM's online campaign with an invite link")),
                        ] {
                            let r = choice(ui, text.as_str(), false, ui.available_width() - 12.0, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(theme::glyph(glyph)).size(20.0));
                                    ui.vertical(|ui| {
                                        ui.label(theme::strong(ui, &text));
                                        ui.weak(&note);
                                    });
                                });
                            });
                            if r.clicked() {
                                outcome = Outcome::Done(Some(shortcut));
                            }
                            ui.add_space(4.0);
                        }
                        ui.add_space(6.0);
                        if let Some(root) = chummer_core::paths::data_root() {
                            ui.horizontal_wrapped(|ui| {
                                ui.weak(self.lang.tr_fmt("Your own files (custom data, character sheets, kits) live in {0}.", &[&root.display()]));
                                open_files |= crate::prefs::open_button(ui, &self.lang, "Open").on_hover_text(self.lang.tr("Later: Settings → Files & backups.")).clicked();
                            });
                        }
                    }
                }
            });
            ui.add_space(10.0);
            ui.separator();
            ui.horizontal(|ui| {
                if !s.is_last() && button(ui, &self.lang.tr("Skip setup"), Look::Ghost).on_hover_text(self.lang.tr("Keep the defaults; Settings → About & help opens this again")).clicked() {
                    outcome = Outcome::Done(None);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let next = if s.is_last() { self.lang.tr("Close") } else { self.lang.tr("Next") };
                    if button(ui, &next, Look::Primary).clicked() && !s.next() {
                        outcome = Outcome::Done(None);
                    }
                    if s.step != Step::Basics && button(ui, &self.lang.tr("Back"), Look::Secondary).clicked() {
                        s.back();
                    }
                });
            });
        });
        // Escape skips the setup, as "Skip setup" does.
        if outcome == Outcome::Open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            outcome = Outcome::Done(None);
        }
        if open_files {
            self.open_user_data_folder();
        }
        if let Some(code) = new_language {
            self.set_language(&code);
        }
        if let Some(a) = new_look {
            self.set_appearance(ctx, a);
        }
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_in_order() {
        let mut s = Setup::new(String::new(), true);
        assert_eq!(s.step, Step::Basics);
        s.back();
        assert_eq!(s.step, Step::Basics, "nothing before the first step");
        let mut seen = vec![s.step];
        while s.next() {
            seen.push(s.step);
        }
        assert_eq!(seen, Step::ALL.to_vec());
        assert!(s.is_last());
        assert!(!s.next(), "the finish page is the last");
        s.back();
        assert_eq!(s.step, Step::Sourcebooks);
        for st in Step::ALL {
            assert_eq!(Step::ALL[st.index()], st);
            assert!(!st.title().is_empty());
        }
    }

    #[test]
    fn shown_on_the_first_start_only() {
        // Very first start.
        assert!(should_show(None, false, false));
        // `--theme` given: the user (or a script) chose.
        assert!(!should_show(None, false, true));
        // An earlier run saved its language, but never a gui.ini.
        assert!(!should_show(None, true, false));
        // Existing users: gui.ini without the flag, or done.
        assert!(!should_show(Some("workspace=dark\n"), false, false));
        assert!(!should_show(Some("setup_done=true\n"), false, false));
        // Asked for again.
        assert!(should_show(Some("workspace=dark\nsetup_done=false\n"), true, false));
    }
}
