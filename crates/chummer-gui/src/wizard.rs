//! New character wizard: build method preset, priorities, metatype,
//! magic or resonance, free talent skills (the choices are
//! [`crate::metatype_ui::ChoicePicker`], shared with "Change Priority
//! Selection").

use chummer_core::character::Character;
use chummer_core::chargen::{self, NewCharacter, Priorities};
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::settings::CharacterSettings;
use eframe::egui;

use crate::metatype_ui::ChoicePicker;
use crate::workspace::dialog;

pub struct Wizard {
    preset: usize,
    /// The preset the priorities were made for: a new preset gets its own
    /// defaults (Street Scum, High Life and Sum-to-Ten Improved use other
    /// letters or totals).
    priorities_for: Option<usize>,
    picker: ChoicePicker,
    name: String,
    error: Option<String>,
    /// Open the character with guided creation (saved as the preference).
    guided: bool,
    /// The campaign the character is made for (its engine scope): its
    /// rulesets come first.
    scope: Option<String>,
    /// The preset the campaign requires: only it is offered.
    only: Option<String>,
}

pub enum WizardResult {
    Open,
    Cancel,
    Created(Box<Character>),
}

impl Wizard {
    pub fn new() -> Self {
        Wizard { preset: 0, priorities_for: None, picker: ChoicePicker::default(), name: String::new(), error: None, guided: crate::view::guided_offer(), scope: None, only: None }
    }

    /// Starting on the preset `key` names (a campaign's default), when it
    /// is one to create with; `scope`: the campaign's (its rulesets);
    /// `only`: the campaign requires it (nothing else is offered).
    pub fn with_preset(engine: &Engine, key: &str, scope: Option<String>, only: bool) -> Self {
        let preset = preset_index(engine, key, scope.as_deref());
        Wizard { preset, only: (only && !key.is_empty()).then(|| key.to_owned()), scope, ..Wizard::new() }
    }

    /// The letters chosen (Heritage, Talent, Attributes, Skills, Resources).
    #[cfg(test)]
    pub fn priorities(&self) -> [char; 5] {
        self.picker.priorities
    }

    pub fn show(&mut self, ctx: &egui::Context, engine: &Engine, lang: &Language) -> WizardResult {
        let presets = offered(engine, self.scope.as_deref(), self.only.as_deref());
        if presets.is_empty() {
            return WizardResult::Cancel;
        }
        self.preset = self.preset.min(presets.len() - 1);
        let settings: CharacterSettings = presets[self.preset].clone();
        if self.priorities_for != Some(self.preset) {
            self.picker.priorities = Priorities::default_for(&settings).0;
            self.priorities_for = Some(self.preset);
        }
        let sum_to_ten = settings.build_method() == "SumtoTen";
        let karma_build = crate::metatype_ui::karma_build(&settings);
        let mut result = WizardResult::Open;
        let mut open = true;
        dialog::window(ctx, "new_character", &lang.tr("New Character"), &mut open, egui::vec2(900.0, 0.0), true, |ui| {
            // As tall as the choices; when the app window is too short they
            // scroll and the footer (guided creation, Create) stays in view.
            let body_max = (dialog::max_window_size(ctx).y - 30.0 - 120.0).max(200.0);
            egui::ScrollArea::vertical().id_salt("wiz_body").max_height(body_max).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("wiz_top").num_columns(2).spacing([crate::workspace::widgets::FORM_GAP, 8.0]).show(ui, |ui| {
                crate::workspace::widgets::form_label(ui, &lang.tr("Name"));
                dialog::text_input(ui, &mut self.name, "", 260.0);
                ui.end_row();
                crate::workspace::widgets::form_label(ui, &lang.tr("Rules"));
                crate::combo::Combo::from_id_salt("wiz_preset").selected_text(settings.name()).width(260.0).show_ui(ui, |ui| {
                    for (i, p) in presets.iter().enumerate() {
                        crate::combo::selectable_value(ui, &mut self.preset, i, format!("{} ({})", crate::ruleset_ui::preset_label(p, lang), crate::settings_ui::build_method_label(&p.build_method(), lang)));
                    }
                });
                ui.end_row();
            });
            dialog::note(ui, lang.tr_fmt(
                "Build: {0}, {1} karma, availability {2}",
                &[
                    &if karma_build {
                        if settings.build_method() == "LifeModule" { lang.tr("Life modules (karma)") } else { lang.tr("Point buy (karma)") }
                    } else if sum_to_ten {
                        format!("{} ({})", lang.tr("Sum-to-Ten"), settings.int("sumtoten", 10))
                    } else {
                        lang.tr("Priority")
                    },
                    &settings.int("buildpoints", 25),
                    &settings.max_availability(),
                ],
            ));
            dialog::rule(ui);
            self.picker.ui(ui, engine, &settings, lang);
            });
            dialog::rule(ui);
            if let Some(e) = &self.error {
                dialog::warning(ui, e.clone());
            }
            if crate::workspace::widgets::toggle_pill(ui, self.guided, &lang.tr("Guided creation")).on_hover_text(lang.tr("Walk through character creation one step at a time")).clicked() {
                self.guided = !self.guided;
            }
            dialog::buttons(ui, |ui| {
                let ok = self.picker.ready(&settings);
                let create = ui.add_enabled_ui(ok, |ui| dialog::button(ui, &lang.tr("Create character"), true)).inner;
                if create.clicked() {
                    let p = &self.picker;
                    let spec = NewCharacter {
                        settings_id: settings.key(),
                        metatype: p.metatype.clone(),
                        metavariant: (!p.metavariant.is_empty()).then(|| p.metavariant.clone()),
                        priorities: Priorities(p.priorities),
                        talent: p.talent.clone(),
                        talent_skills: p.talent_skills.clone(),
                        name: if self.name.trim().is_empty() { "New Runner".into() } else { self.name.trim().to_owned() },
                    };
                    crate::view::save_guided_preference(self.guided);
                    match chargen::create_in(engine, &spec, self.scope.as_deref().filter(|_| settings.campaign.is_some())) {
                        Ok(ch) => result = WizardResult::Created(Box::new(ch)),
                        Err(e) => self.error = Some(e),
                    }
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    result = WizardResult::Cancel;
                }
            });
        });
        if !open {
            return WizardResult::Cancel;
        }
        result
    }
}

/// The presets to create with: campaign `scope`'s rulesets first, then
/// [`chargen::creation_presets`].
pub(crate) fn creation_presets(engine: &Engine, scope: Option<&str>) -> Vec<CharacterSettings> {
    let lib = engine.settings();
    let mut out: Vec<CharacterSettings> = scope.map(|s| lib.campaign_presets(s).filter(|p| matches!(p.build_method().as_str(), "Priority" | "SumtoTen" | "Karma" | "LifeModule")).cloned().collect()).unwrap_or_default();
    out.extend(chargen::creation_presets(engine));
    out
}

/// Where the preset `key` names (in campaign `scope`) is in
/// [`creation_presets`]; the first when it is not there.
pub(crate) fn preset_index(engine: &Engine, key: &str, scope: Option<&str>) -> usize {
    preset_position(engine, key, scope).unwrap_or(0)
}

fn preset_position(engine: &Engine, key: &str, scope: Option<&str>) -> Option<usize> {
    let lib = engine.settings();
    let want = lib.find_in(key, scope).or_else(|| lib.find(key))?;
    let ui_key = crate::settings_ui::ui_key(want);
    creation_presets(engine, scope).iter().position(|p| crate::settings_ui::ui_key(p) == ui_key)
}

/// What a wizard offers: [`creation_presets`], or only the preset `only`
/// names when the campaign requires it (and it is one to create with).
pub(crate) fn offered(engine: &Engine, scope: Option<&str>, only: Option<&str>) -> Vec<CharacterSettings> {
    let all = creation_presets(engine, scope);
    match only.and_then(|k| preset_position(engine, k, scope)) {
        Some(i) => vec![all[i].clone()],
        None => all,
    }
}
