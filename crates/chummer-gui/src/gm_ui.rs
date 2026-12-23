//! GM tools: the New Critter dialog (`SelectMetatypeKarma` for critters),
//! PACKS kits (`SelectPACKSKit`, `CreatePACKSKit`) and the custom spell
//! designer (`CreateSpell`). The rules live in `chummer_core::gm`.

use chummer_core::calc::Sheet;
use chummer_core::character::Character;
use chummer_core::command::Command;
use chummer_core::data::{self, DataStore};
use chummer_core::engine::Engine;
use chummer_core::gm::critter::{self, ForceKind, NewCritter};
use chummer_core::gm::custom_spell::{self, SpellDesign};
use chummer_core::gm::packs::{self, KitParts};
use chummer_core::lang::Language;
use chummer_core::settings::CharacterSettings;
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

use crate::doc::Doc;
use crate::pdf_ui::Status;
use crate::workspace::{dialog, widgets};

// ---------------------------------------------------------------------------
// New Critter
// ---------------------------------------------------------------------------

/// The file in the kits folder that holds the kits made here.
const KIT_FILE: &str = "custom_mykits_packs.xml";

pub struct CritterWizard {
    preset: usize,
    category: String,
    search: String,
    /// Id of the selected critter.
    selected: Option<String>,
    metavariant: String,
    force: i32,
    possession: bool,
    method: String,
    picks: Vec<String>,
    name: String,
    error: Option<String>,
    /// The campaign the critter is made for (its rulesets come first).
    scope: Option<String>,
    /// The preset the campaign requires: only it is offered.
    only: Option<String>,
    /// The critter as chosen, made to show its values.
    preview: Option<(String, Preview)>,
}

/// A critter's values, as they will be on its sheet.
#[derive(Default)]
struct Preview {
    attributes: Vec<(&'static str, i32)>,
    facts: Vec<(&'static str, String)>,
    skills: Vec<String>,
    powers: Vec<String>,
}

impl Preview {
    fn of(engine: &Engine, ch: &Character) -> Preview {
        let sheet = engine.sheet(ch);
        let attributes = ["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL", "EDG", "MAG", "RES", "DEP"].into_iter().enumerate().map(|(i, a)| (i, a, sheet.attr(a))).filter(|(i, _, v)| *i < 9 || *v > 0).map(|(_, a, v)| (a, v)).collect();
        let mut facts = vec![("Initiative", format!("{} + {}d6", sheet.initiative, sheet.initiative_dice)), ("Physical CM", sheet.physical_cm.to_string()), ("Stun CM", sheet.stun_cm.to_string())];
        if sheet.armor > 0 {
            facts.push(("Armor", sheet.armor.to_string()));
        }
        let skills = sheet.skills.iter().filter(|s| s.rating > 0).map(|s| format!("{} {}", s.name, s.rating)).collect();
        let powers = ch.items("critterpowers", "critterpower").iter().map(|p| p.get("name").to_owned()).collect();
        Preview { attributes, facts, skills, powers }
    }

    fn ui(&self, ui: &mut egui::Ui, lang: &Language) {
        let ws = crate::theme::ws(ui);
        egui::Grid::new("critter_attributes").num_columns(8).spacing([12.0, 6.0]).show(ui, |ui| {
            for row in self.attributes.chunks(4) {
                for (a, v) in row {
                    ui.label(RichText::new(lang.tr(a)).size(12.0).color(ws.muted));
                    ui.add_sized([22.0, 16.0], egui::Label::new(widgets::mono(v.to_string(), 13.0, ws.text)));
                }
                ui.end_row();
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(16.0, 4.0);
            for (label, v) in &self.facts {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(lang.tr(label)).size(12.0).color(ws.muted));
                    ui.label(widgets::mono(v.clone(), 12.5, ws.text));
                });
            }
        });
        for (title, list) in [("Skills", &self.skills), ("Powers", &self.powers)] {
            if !list.is_empty() {
                ui.add_space(4.0);
                ui.label(widgets::overline(&lang.tr(title), &ws));
                ui.add(egui::Label::new(RichText::new(list.iter().map(|x| x.replace(' ', "\u{a0}")).collect::<Vec<_>>().join(", ")).size(12.5).color(ws.text)).wrap().halign(egui::Align::LEFT));
            }
        }
    }
}

pub enum CritterResult {
    Open,
    Cancel,
    Created(Box<Character>),
}

impl CritterWizard {
    /// Starting on the preset `key` names (a campaign's default).
    pub fn with_preset(engine: &Engine, key: &str, scope: Option<String>, only: bool) -> Self {
        CritterWizard { preset: crate::wizard::preset_index(engine, key, scope.as_deref()), only: (only && !key.is_empty()).then(|| key.to_owned()), scope, ..CritterWizard::new() }
    }

    pub fn new() -> Self {
        CritterWizard {
            preset: 0,
            category: String::new(),
            search: String::new(),
            selected: None,
            metavariant: String::new(),
            force: 1,
            possession: false,
            method: "Possession".into(),
            picks: Vec::new(),
            name: String::new(),
            error: None,
            scope: None,
            only: None,
            preview: None,
        }
    }

    fn select(&mut self, o: &critter::CritterOption) {
        self.selected = Some(o.id.clone());
        self.metavariant.clear();
        self.picks.clear();
        self.force = self.force.clamp(1, o.force.max().max(1));
    }

    /// Materialization, Possession or Inhabitation, by its place.
    fn arrives(&mut self, n: usize) {
        self.possession = n > 0;
        if n > 0 {
            self.method = if n == 1 { "Possession" } else { "Inhabitation" }.into();
        }
    }

    fn spec(&self, settings: &CharacterSettings, o: &critter::CritterOption) -> NewCritter {
        NewCritter {
            settings_id: settings.key(),
            metatype: o.id.clone(),
            metavariant: (!self.metavariant.is_empty()).then(|| self.metavariant.clone()),
            force: self.force,
            possession: (self.possession && o.offers_possession()).then(|| self.method.clone()),
            optional_powers: self.picks.iter().filter(|p| !p.is_empty()).cloned().collect(),
            name: if self.name.trim().is_empty() { o.name.clone() } else { self.name.trim().to_owned() },
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, engine: &Engine, lang: &Language) -> CritterResult {
        let presets = crate::wizard::offered(engine, self.scope.as_deref(), self.only.as_deref());
        if presets.is_empty() {
            return CritterResult::Cancel;
        }
        self.preset = self.preset.min(presets.len() - 1);
        let settings: CharacterSettings = presets[self.preset].clone();
        let store = engine.store_for(&settings);
        let options = critter::critter_options(&store, &settings.books());
        let mut result = CritterResult::Open;
        let mut open = true;
        dialog::window(ctx, "new_critter", &lang.tr("New Critter"), &mut open, egui::vec2(760.0, 600.0), true, |ui| {
            let form = |ui: &mut egui::Ui, id: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                egui::Grid::new(id).num_columns(2).spacing([widgets::FORM_GAP, 8.0]).show(ui, |ui| add(ui));
            };
            let needle = self.search.to_lowercase();
            let mut rows: Vec<_> = options.iter().filter(|o| (self.category.is_empty() || o.category == self.category) && (needle.is_empty() || o.name.to_lowercase().contains(&needle))).collect();
            rows.sort_by_cached_key(|o| o.name.to_lowercase());
            // One is always chosen: the first of what is listed.
            if !rows.iter().any(|o| Some(&o.id) == self.selected.as_ref()) {
                if let Some(o) = rows.first() {
                    self.select(o);
                }
            }
            let height = 440.0;
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let half = (ui.available_width() - 8.0) / 2.0;
                    dialog::search(ui, &mut self.search, &lang.tr("Search"), half);
                    let shown = if self.category.is_empty() { lang.tr("Show All") } else { self.category.clone() };
                    crate::combo::Combo::from_id_salt("critter_cat").selected_text(shown).width(half).show_ui(ui, |ui| {
                        crate::combo::selectable_value(ui, &mut self.category, String::new(), lang.tr("Show All"));
                        for c in critter::categories(&store) {
                            if options.iter().any(|o| o.category == c) {
                                crate::combo::selectable_value(ui, &mut self.category, c.clone(), c);
                            }
                        }
                    });
                });
                ui.add_space(4.0);
                let all = self.category.is_empty();
                dialog::list_frame(ui).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt("critter_list").auto_shrink([false; 2]).max_height(height - 46.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if rows.is_empty() {
                            dialog::note(ui, &lang.tr("Nothing found."));
                        }
                        for o in &rows {
                            let extra = if all { o.category.as_str() } else { "" };
                            if dialog::list_row(ui, self.selected.as_deref() == Some(o.id.as_str()), &o.name, extra, false).clicked() {
                                self.select(o);
                            }
                        }
                    });
                });
                let ui = &mut cols[1];
                let Some(o) = self.selected.as_ref().and_then(|id| options.iter().find(|o| &o.id == id)) else { return };
                let ws = crate::theme::ws(ui);
                egui::ScrollArea::vertical().id_salt("critter_details").auto_shrink([false; 2]).max_height(height).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&o.name).font(widgets::bold(16.0)).color(ws.text));
                        ui.label(RichText::new(format!("{} p. {}", o.source, o.page)).size(12.0).color(ws.muted));
                    });
                    ui.add_space(4.0);
                    let force = if o.force == ForceKind::None { 0 } else { self.force };
                    let mv = (!self.metavariant.is_empty()).then(|| self.metavariant.clone());
                    let slots = critter::optional_power_slots(&store, &o.id, mv.as_deref(), force).filter(|(c, p)| *c > 0 && p.len() > 1);
                    form(ui, "critter_form", &mut |ui| {
                        widgets::form_label(ui, &lang.tr("Name"));
                        dialog::text_input(ui, &mut self.name, &o.name, 200.0);
                        ui.end_row();
                        if presets.len() > 1 {
                            widgets::form_label(ui, &lang.tr("Rules"));
                            crate::combo::Combo::from_id_salt("critter_preset").selected_text(settings.name()).width(200.0).show_ui(ui, |ui| {
                                for (i, p) in presets.iter().enumerate() {
                                    crate::combo::selectable_value(ui, &mut self.preset, i, p.name());
                                }
                            });
                            ui.end_row();
                        }
                        if !o.metavariants.is_empty() {
                            widgets::form_label(ui, &lang.tr("Metavariant"));
                            let shown = o.metavariants.iter().find(|(id, _)| *id == self.metavariant).map_or_else(|| lang.tr("None"), |(_, n)| n.clone());
                            crate::combo::Combo::from_id_salt("critter_variant").selected_text(shown).width(200.0).show_ui(ui, |ui| {
                                crate::combo::selectable_value(ui, &mut self.metavariant, String::new(), lang.tr("None"));
                                for (id, n) in &o.metavariants {
                                    crate::combo::selectable_value(ui, &mut self.metavariant, id.clone(), n);
                                }
                            });
                            ui.end_row();
                        }
                        let what = match o.force {
                            ForceKind::None => None,
                            ForceKind::Force { levels: true } => Some(lang.tr("Level")),
                            ForceKind::Force { levels: false } => Some(lang.tr("Force")),
                            ForceKind::Dice { dice } => Some(format!("{dice}D6")),
                        };
                        if let Some(what) = what {
                            widgets::form_label(ui, &what);
                            count(ui, "critter_force", &mut self.force, 1, o.force.max(), &what, lang);
                            ui.end_row();
                        }
                        if o.offers_possession() {
                            // How the summoner's tradition brings spirits in.
                            widgets::form_label(ui, &lang.tr("Arrives by"));
                            let ways = [lang.tr("Materialization"), lang.tr("Possession"), lang.tr("Inhabitation")];
                            let items: Vec<(&str, &str)> = ways.iter().map(|w| (w.as_str(), "")).collect();
                            let on = if !self.possession { 0 } else if self.method == "Possession" { 1 } else { 2 };
                            if widgets::segmented_width(ui, &items, widgets::CONTROL_H) <= ui.available_width() {
                                if let Some(n) = widgets::segmented(ui, &items, on, widgets::CONTROL_H) {
                                    self.arrives(n);
                                }
                            } else {
                                crate::combo::Combo::from_id_salt("critter_possession").selected_text(ways[on].clone()).width(200.0).show_ui(ui, |ui| {
                                    for (n, w) in ways.iter().enumerate() {
                                        if crate::combo::selectable_label(ui, n == on, w).clicked() {
                                            self.arrives(n);
                                        }
                                    }
                                });
                            }
                            ui.end_row();
                        }
                        self.picks.resize(slots.as_ref().map_or(0, |s| s.0), String::new());
                        for (i, pick) in self.picks.iter_mut().enumerate() {
                            widgets::form_label(ui, &if i == 0 { lang.tr("Optional power") } else { String::new() });
                            let cur = pick.clone();
                            crate::combo::Combo::from_id_salt(("critter_pick", i)).selected_text(if cur.is_empty() { lang.tr("Choose…") } else { cur.clone() }).width(200.0).show_ui(ui, |ui| {
                                for p in slots.iter().flat_map(|s| &s.1) {
                                    if crate::combo::selectable_label(ui, cur == *p, p).clicked() {
                                        *pick = p.clone();
                                    }
                                }
                            });
                            ui.end_row();
                        }
                    });
                    dialog::rule(ui);
                    let spec = self.spec(&settings, o);
                    let key = format!("{spec:?}");
                    if self.preview.as_ref().is_none_or(|(k, _)| *k != key) {
                        self.preview = Some((key, critter::create_with(&store, &settings, &spec).map(|ch| Preview::of(engine, &ch)).unwrap_or_default()));
                    }
                    if let Some((_, p)) = &self.preview {
                        p.ui(ui, lang);
                    }
                });
            });
            dialog::rule(ui);
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.horizontal(|ui| {
                if crate::theme::primary_button_enabled(ui, self.selected.is_some(), lang.tr("Create Critter")).clicked() {
                    if let Some(o) = options.iter().find(|o| Some(&o.id) == self.selected.as_ref()) {
                        match critter::create_with(&store, &settings, &self.spec(&settings, o)) {
                            Ok(mut ch) => {
                                if settings.campaign.is_some() {
                                    ch.settings_scope = self.scope.clone();
                                }
                                result = CritterResult::Created(Box::new(ch));
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    result = CritterResult::Cancel;
                }
            });
        });
        if !open {
            return CritterResult::Cancel;
        }
        result
    }
}

// ---------------------------------------------------------------------------
// PACKS kits
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacksMode {
    Add,
    Create,
}

#[derive(Default)]
pub struct PacksWindow {
    mode: Option<PacksMode>,
    /// `packs.xml` with custom kits, loaded when the window opens.
    doc: Option<Element>,
    category: String,
    selected: Option<(String, String)>,
    confirm_delete: bool,
    kit_name: String,
    parts: Option<KitParts>,
    message: Option<(String, bool)>,
}

impl PacksWindow {
    pub fn is_open(&self) -> bool {
        self.mode.is_some()
    }

    pub fn open(&mut self, mode: PacksMode) {
        self.mode = Some(mode);
        self.doc = None;
        self.message = None;
        self.confirm_delete = false;
    }

    /// Draw the window when open. Returns true if the character changed.
    #[allow(clippy::too_many_arguments)]
    pub fn window(&mut self, ctx: &egui::Context, ch: &mut Doc, store: &DataStore, settings: Option<&CharacterSettings>, sheet: &Sheet, lang: &Language, status: &mut Status) -> bool {
        let Some(mode) = self.mode else { return false };
        let dir = packs::packs_dir();
        if self.doc.is_none() {
            self.doc = Some(packs::load(store, dir.as_deref()));
        }
        let mut changed = false;
        let mut open = true;
        let title = if mode == PacksMode::Add { lang.tr("Select a PACKS Kit") } else { lang.tr("Create PACKS Kit") };
        dialog::window(ctx, "packs_kit", &title, &mut open, egui::vec2(760.0, 520.0), true, |ui| {
            if ch.created {
                ui.colored_label(crate::theme::warn(ui), lang.tr("PACKS kits can only be used while the character is in Create Mode."));
                return;
            }
            match mode {
                PacksMode::Add => changed |= self.add_ui(ui, ch, dir.as_deref(), lang, status),
                PacksMode::Create => self.create_ui(ui, ch, sheet, settings, dir.as_deref(), lang),
            }
            if let Some((m, err)) = &self.message {
                if *err {
                    ui.colored_label(ui.visuals().error_fg_color, m);
                } else {
                    ui.colored_label(crate::theme::accent(ui), m);
                }
            }
        });
        if !open {
            self.mode = None;
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn add_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, dir: Option<&std::path::Path>, lang: &Language, status: &mut Status) -> bool {
        let Some(doc) = self.doc.clone() else { return false };
        let kits = packs::kits(&doc);
        let cats: Vec<String> = packs::categories(&doc).into_iter().filter(|c| kits.iter().any(|(_, k)| k == c)).collect();
        if self.category.is_empty() || !cats.contains(&self.category) {
            self.category = cats.first().cloned().unwrap_or_default();
        }
        ui.horizontal(|ui| {
            widgets::form_label(ui, &lang.tr("Category"));
            crate::combo::Combo::from_id_salt("packs_cat").selected_text(self.category.clone()).width(240.0).show_ui(ui, |ui| {
                for c in &cats {
                    if crate::combo::selectable_label(ui, *c == self.category, c).clicked() {
                        self.category = c.clone();
                        self.selected = None;
                    }
                }
            });
        });
        dialog::rule(ui);
        let mut changed = false;
        use crate::workspace::{controls, icons, widgets};
        let picked = self.selected.as_ref().map(|(n, _)| n.clone());
        let mut pick = None;
        let height = (ui.available_height() - 24.0).max(200.0);
        let selected = self.selected.clone();
        controls::fold_picker(
            ui,
            "packs_fold",
            height,
            picked.as_deref(),
            220.0,
            |ui| {
                for (n, c) in kits.iter().filter(|(_, c)| *c == self.category) {
                    let sel = selected.as_ref().is_some_and(|(sn, sc)| sn == n && sc == c);
                    if widgets::nav_item(ui, sel, icons::PACKAGE, n, None).clicked() {
                        pick = Some((n.clone(), c.clone()));
                    }
                }
                pick.is_some()
            },
            |ui| {
            let Some((name, cat)) = selected.clone() else {
                widgets::empty_state(ui, icons::CURSOR_CLICK, &lang.tr("Nothing selected"), &lang.tr("Choose a kit on the left: its contents show here."));
                return;
            };
            let Some(kit) = packs::find_kit(&doc, &name, &cat) else { return };
            let sections: Vec<(String, Vec<String>)> = packs::contents(kit).into_iter().map(|(h, l)| (lang.tr(h), l)).collect();
            let body = (ui.available_height() - 40.0).max(80.0);
            egui::ScrollArea::vertical().id_salt("packs_contents").max_height(body).auto_shrink([false, true]).show(ui, |ui| controls::flow_sections(ui, &sections, 190.0));
            ui.horizontal(|ui| {
                if ui.add(crate::theme::primary_button(ui, lang.tr("Add Kit"))).clicked() {
                    if let Some(report) = ch.run(Command::ApplyKit { kit: kit.to_xml_string() }, status) {
                        changed = true;
                        let msg = lang.tr_fmt("Added {0}: {1} items", &[&name, &report.count.unwrap_or(0)]);
                        self.message = Some(match report.message {
                            None => (msg.clone(), false),
                            Some(skipped) => (format!("{msg}\n{skipped}"), true),
                        });
                        *status = Some((msg, false));
                    }
                }
                if cat == packs::CUSTOM {
                    if !self.confirm_delete {
                        if widgets::button(ui, Some(icons::TRASH), &lang.tr("Delete"), widgets::Look::Danger, 26.0).clicked() {
                            self.confirm_delete = true;
                        }
                    } else {
                        ui.colored_label(crate::theme::warn(ui), lang.tr_fmt("Are you sure you want to delete the custom PACKS Kit {0}?", &[&name]));
                        if widgets::button(ui, None, &lang.tr("Yes"), widgets::Look::Danger, 26.0).clicked() {
                            self.confirm_delete = false;
                            match dir.map(|d| packs::delete(d, &name)) {
                                Some(Ok(true)) => {
                                    self.selected = None;
                                    self.doc = None;
                                }
                                Some(Err(e)) => self.message = Some((e.to_string(), true)),
                                _ => self.message = Some((lang.tr("The kit is not in a custom PACKS file."), true)),
                            }
                        }
                        if dialog::button(ui, &lang.tr("No"), false).clicked() {
                            self.confirm_delete = false;
                        }
                    }
                }
            });
            },
        );
        if let Some(k) = pick {
            self.selected = Some(k);
            self.confirm_delete = false;
        }
        changed
    }

    fn create_ui(&mut self, ui: &mut egui::Ui, ch: &Character, sheet: &Sheet, settings: Option<&CharacterSettings>, dir: Option<&std::path::Path>, lang: &Language) {
        let parts = self.parts.get_or_insert_with(KitParts::default);
        ui.horizontal(|ui| {
            widgets::form_label(ui, &lang.tr("Kit Name"));
            dialog::text_input(ui, &mut self.kit_name, "", 260.0);
        });
        ui.add_space(8.0);
        ui.label(egui::RichText::new(lang.tr("What of this character goes into it")).size(12.0).color(crate::theme::ws(ui).muted));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let boxes: [(&mut bool, &str); 12] = [
                (&mut parts.attributes, "Attributes"),
                (&mut parts.qualities, "Qualities"),
                (&mut parts.starting_nuyen, "Starting Nuyen"),
                (&mut parts.martial_arts, "Martial Arts"),
                (&mut parts.spells, "Spells"),
                (&mut parts.complex_forms, "Complex Forms"),
                (&mut parts.cyberware, "Cyberware/Bioware"),
                (&mut parts.lifestyles, "Lifestyles"),
                (&mut parts.armor, "Armor"),
                (&mut parts.weapons, "Weapons"),
                (&mut parts.gear, "Gear"),
                (&mut parts.vehicles, "Vehicles"),
            ];
            for (on, label) in boxes {
                if widgets::toggle_pill(ui, *on, &lang.tr(label)).clicked() {
                    *on ^= true;
                }
            }
        });
        dialog::rule(ui);
        if crate::theme::primary_button_enabled(ui, !self.kit_name.trim().is_empty(), lang.tr("Create PACKS Kit")).on_disabled_hover_text(lang.tr("Give the kit a name first")).clicked() {
            let Some(dir) = dir else {
                self.message = Some((lang.tr("No PACKS folder."), true));
                return;
            };
            let kit = packs::from_character(ch, sheet, settings, self.kit_name.trim(), *parts);
            let merged = self.doc.clone().unwrap_or_else(|| Element::new("chummer"));
            self.message = Some(match packs::save(dir, KIT_FILE, &kit, &merged) {
                Ok(p) => {
                    self.doc = None;
                    (format!("{} {}", lang.tr_fmt("PACKS Kit \"{0}\" created.", &[&self.kit_name.trim()]), crate::app_io::shown_name(&p)), false)
                }
                Err(e) => (lang.tr(&e.to_string()), true),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Custom spells
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct SpellDesigner {
    pub open: bool,
    design: Option<SpellDesign>,
    message: Option<String>,
}

impl SpellDesigner {
    /// Draw the designer when open. Returns true if a spell was added.
    #[allow(clippy::too_many_arguments)]
    pub fn window(&mut self, ctx: &egui::Context, ch: &mut Doc, engine: &Engine, store: &DataStore, lang: &Language, status: &mut Status) -> bool {
        if !self.open {
            return false;
        }
        let categories = store.doc("spells.xml").map(|d| data::categories(&d)).unwrap_or_default();
        let d = self.design.get_or_insert_with(SpellDesign::default);
        let mut add = false;
        let mut open = true;
        crate::workspace::dialog::window(ctx, "create_spell", &lang.tr("Create Spell"), &mut open, egui::vec2(560.0, 0.0), false, |ui| {
            let row = |ui: &mut egui::Ui, label: &str, add: &mut dyn FnMut(&mut egui::Ui)| {
                ui.horizontal(|ui| {
                    widgets::form_label(ui, &lang.tr(label));
                    ui.vertical(|ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                            add(ui);
                        });
                    });
                });
            };
            ui.spacing_mut().item_spacing.y = 8.0;
            row(ui, "Name", &mut |ui| {
                dialog::text_input(ui, &mut d.name, "", 260.0);
            });
            row(ui, "Category", &mut |ui| {
                let names: Vec<String> = categories.iter().map(|c| lang.tr(c)).collect();
                let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
                let at = categories.iter().position(|c| *c == d.category).unwrap_or(usize::MAX);
                // (As wide as the dialog at most: a picker for more, or longer names.)
                if widgets::segmented_width(ui, &items, widgets::CONTROL_H) <= ui.available_width() {
                    if let Some(i) = widgets::segmented(ui, &items, at, widgets::CONTROL_H).filter(|i| *i != at) {
                        custom_spell::set_category(d, &categories[i]);
                    }
                } else {
                    let mut cat = d.category.clone();
                    crate::combo::Combo::from_id_salt("spell_cat").selected_text(lang.tr(&cat)).show_ui(ui, |ui| {
                        for c in &categories {
                            crate::combo::selectable_value(ui, &mut cat, c.clone(), lang.tr(c));
                        }
                    });
                    if cat != d.category {
                        custom_spell::set_category(d, &cat);
                    }
                }
            });
            row(ui, "Type", &mut |ui| {
                let r = ui.add_enabled_ui(!d.kind_locked, |ui| choice(ui, &mut d.kind, custom_spell::TYPES, lang)).response;
                if d.kind_locked {
                    r.on_hover_text(lang.tr("Indirect combat spells are always physical"));
                }
            });
            row(ui, "Range", &mut |ui| {
                choice(ui, &mut d.range, custom_spell::RANGES, lang);
                if custom_spell::area_allowed(d) && widgets::toggle_pill(ui, d.area, &lang.tr("Area")).clicked() {
                    d.area ^= true;
                }
            });
            row(ui, "Duration", &mut |ui| choice(ui, &mut d.duration, custom_spell::DURATIONS, lang));
            let table = custom_spell::modifier_table(&d.category);
            let multiplied = custom_spell::effects_slot(&d.category);
            let named = |i: usize| {
                let (label, dv) = table[i];
                if dv == 0 { lang.tr(label) } else { format!("{} ({dv:+})", lang.tr(label)) }
            };
            for (what, options, one) in custom_spell::questions(&d.category) {
                row(ui, what, &mut |ui| {
                    if *one {
                        let names: Vec<String> = options.iter().map(|i| named(*i)).collect();
                        let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
                        let at = options.iter().position(|i| d.mods[*i]).unwrap_or(usize::MAX);
                        if let Some(k) = ui.push_id(what, |ui| widgets::segmented(ui, &items, at, widgets::CONTROL_H)).inner {
                            custom_spell::choose(d, options[k]);
                        }
                        return;
                    }
                    for &i in *options {
                        let on = d.mods[i];
                        if d.disabled[i] {
                            // (In its own scope it does not wrap by itself.)
                            widgets::wrap_for(ui, widgets::toggle_pill_width(ui, on, &named(i)));
                            ui.add_enabled_ui(false, |ui| widgets::toggle_pill(ui, on, &named(i)));
                        } else if widgets::toggle_pill(ui, on, &named(i)).clicked() {
                            custom_spell::set_modifier(d, i, !on);
                        }
                        if Some(i) == multiplied && d.mods[i] {
                            count(ui, "spell_effects", &mut d.effects, 1, 20, &lang.tr(table[i].0), lang);
                        }
                    }
                });
            }
            row(ui, "Targets", &mut |ui| {
                let names = [lang.tr("Any"), format!("{} (-1)", lang.tr("Restricted")), format!("{} (-2)", lang.tr("Very restricted"))];
                let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
                let at = if d.very_restricted { 2 } else { usize::from(d.restricted) };
                if let Some(i) = widgets::segmented(ui, &items, at, widgets::CONTROL_H) {
                    (d.restricted, d.very_restricted) = (i == 1, i == 2);
                }
                if d.restricted || d.very_restricted {
                    let w = ui.available_width().clamp(120.0, 200.0);
                    dialog::text_input(ui, &mut d.restriction, &lang.tr("Which targets"), w);
                } else {
                    d.restriction.clear();
                }
            });
            row(ui, "Learned as", &mut |ui| {
                if widgets::toggle_pill(ui, d.limited, &lang.tr("Limited")).clicked() {
                    d.limited ^= true;
                }
            });
            dialog::rule(ui);
            let ws = crate::theme::ws(ui);
            ui.horizontal(|ui| {
                widgets::form_label(ui, &lang.tr("Drain"));
                ui.label(widgets::mono(custom_spell::drain(d).replace('/', "÷"), 15.0, ws.accent));
                ui.label(egui::RichText::new(custom_spell::descriptors(d)).size(12.0).color(ws.muted));
            });
            if let Some(m) = &self.message {
                ui.colored_label(ui.visuals().error_fg_color, m);
            }
            ui.horizontal(|ui| {
                let label = if ch.created { lang.tr_fmt("Create Spell ({0} karma)", &[&chummer_core::career::spell_karma_cost(engine, ch, "Spells")]) } else { lang.tr("Create Spell") };
                let problems = custom_spell::problems(d);
                let r = crate::theme::primary_button_enabled(ui, problems.is_empty(), label);
                add = r.clicked();
                // What is missing, first things first.
                r.on_disabled_hover_text(problems.iter().map(|p| lang.tr(p)).collect::<Vec<_>>().join("\n"));
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    self.open = false;
                }
            });
        });
        if !open {
            self.open = false;
        }
        if !add {
            return false;
        }
        let d = self.design.clone().unwrap_or_default();
        match ch.apply(Command::AddCustomSpell { design: d.clone() }) {
            Ok(_) => {
                *status = Some((lang.tr_fmt("Created {0}", &[&d.name]), false));
                self.design = None;
                self.message = None;
                self.open = false;
                true
            }
            Err(e) => {
                self.message = Some(lang.tr(&e.reason));
                false
            }
        }
    }
}

/// A whole-number stepper for a form value in `min..=max`.
fn count(ui: &mut egui::Ui, id: &str, v: &mut i32, min: i32, max: i32, what: &str, lang: &Language) -> egui::Response {
    // Form state, not saved data: keep it in range as the drag value did.
    let max = max.max(min);
    *v = (*v).clamp(min, max);
    widgets::num_stepper(ui, ("gm_ui", id), v, min, max, &lang.tr_fmt("Lower {0}", &[&what]), &lang.tr_fmt("Raise {0}", &[&what]))
}

/// One of a few values.
fn choice(ui: &mut egui::Ui, value: &mut String, options: &[(&str, &str)], lang: &Language) {
    let names: Vec<String> = options.iter().map(|(_, l)| lang.tr(l)).collect();
    let items: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "")).collect();
    let at = options.iter().position(|(v, _)| v == value).unwrap_or(usize::MAX);
    if let Some(i) = widgets::segmented(ui, &items, at, widgets::CONTROL_H) {
        *value = options[i].0.to_owned();
    }
}
