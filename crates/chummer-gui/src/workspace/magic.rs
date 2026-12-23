//! The magic, resonance, critter, A.I. and martial arts pages: summary
//! cards (tradition and drain, power points, stream and fading,
//! initiation), the editors of `magic_ui` in cards, and each section's
//! items as a Workspace table.

use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::sections::{self, Section as Sec};
use chummer_core::sources::SourcebookLibrary;
use chummer_core::{career, data};
use eframe::egui::{self, RichText};

use super::k;
use crate::pdf_ui::Status;
use crate::theme;
use crate::view::{CareerAction, CharacterView, Tab};
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// A line of a summary card: label, value, accent.
type Line = (String, String, bool);

impl CharacterView {
    pub(super) fn ws_magic(&mut self, ui: &mut egui::Ui, tab: Tab, engine: &Engine, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        let mut changed = false;
        changed |= self.ws_magic_summary(ui, tab, engine, lang, status);
        if matches!(tab, Tab::Magician | Tab::Adept) {
            changed |= self.ws_editor_card(ui, engine, lang, pdfs, status, None);
        }
        let secs: Vec<Sec> = match tab {
            Tab::MartialArts => vec![sections::MARTIAL_ARTS],
            // Spirits sit with spells; a technomancer's sprites with complex forms.
            Tab::Magician => vec![sections::SPELLS, sections::SPIRITS],
            Tab::Adept => vec![sections::POWERS],
            Tab::Technomancer if self.visible(Tab::Magician) => vec![sections::COMPLEX_FORMS],
            Tab::Technomancer => vec![sections::COMPLEX_FORMS, sections::SPIRITS],
            Tab::Critter => vec![sections::CRITTER_POWERS],
            Tab::Initiation => vec![sections::METAMAGICS],
            Tab::AdvancedPrograms => vec![sections::AI_PROGRAMS],
            _ => Vec::new(),
        };
        for sec in secs {
            ui.add_space(4.0);
            let count = self.doc.items(sec.container, sec.item).len();
            let mut design = false;
            let mut note = count.to_string();
            if sec.container == "spells" {
                note = format!("{note} ({})", crate::magic_ui::spells_note(&self.doc, &self.sheet, engine, lang));
            }
            widgets::heading(ui, &lang.tr(sec.label), &note, 13.0, |ui| {
                // Right to left: the last button drawn is the first.
                if sec.container == "spells" {
                    design = widgets::button(ui, Some(icons::SPARKLE), &lang.tr("Create Spell…"), Look::Ghost, 24.0).clicked();
                }
                // Spirits and sprites: the summon card below, not a list.
                if sec.container != "spirits" {
                    self.ws_add_buttons(ui, lang, sec.container);
                }
            });
            if design {
                self.spell_designer.open = true;
            }
            if sec.container == "spirits" {
                changed |= self.ws_summon_card(ui, tab == Tab::Technomancer, lang, status);
            }
            changed |= self.ws_editor_card(ui, engine, lang, pdfs, status, Some(sec.container));
            // `ai_ui` lists the programs with their requirements itself.
            if sec.container != "aiprograms" {
                changed |= self.ws_item_table(ui, &sec, lang, pdfs, status);
            }
        }
        changed
    }

    /// The `magic_ui` editor for a section (spell picker and quickening,
    /// power points, spirit services, metamagic grades, techniques), or
    /// with `None` the mentor and foci, in a card when it draws anything.
    fn ws_editor_card(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language, _pdfs: &SourcebookLibrary, status: &mut Status, container: Option<&str>) -> bool {
        if container.is_some_and(|c| !matches!(c, "spells" | "powers" | "spirits" | "metamagics" | "martialarts" | "aiprograms")) {
            return false;
        }
        // The programs are a table with its own frame.
        if container == Some("aiprograms") {
            return crate::ai_ui::tab(ui, &mut self.doc, engine, lang, status);
        }
        let ws = theme::ws(ui);
        let mut changed = false;
        // The card only shows when the editor drew something.
        let mut card = widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(12, 8)).begin(ui);
        {
            let ui = &mut card.content_ui;
            ui.set_min_width(ui.available_width());
            let cx = crate::magic_ui::Ctx { store: &self.store, engine, sheet: &self.sheet, settings: self.settings.as_ref(), lang };
            changed |= match container {
                None => self.magic_editor.shared_ui(ui, &mut self.doc, &cx, status),
                Some(c) => self.magic_editor.ui(ui, &mut self.doc, &cx, c, status),
            };
        }
        if card.content_ui.min_rect().height() > 1.0 {
            card.end(ui);
        }
        changed
    }

    /// The cards at the top of a magic page.
    fn ws_magic_summary(&mut self, ui: &mut egui::Ui, tab: Tab, engine: &Engine, lang: &Language, status: &mut Status) -> bool {
        let mut changed = false;
        let m = chummer_core::items::magic::magic_summary_with(&self.doc, &self.sheet, Some(&self.store));
        let row = |l: String, v: String, accent: bool| (l, v, accent);
        let mut cards: Vec<(String, Vec<Line>)> = Vec::new();
        match tab {
            Tab::Magician => {
                if self.doc.mag_enabled() && self.doc.is_magician() {
                    changed |= self.ws_tradition(ui, lang, status);
                }
                if !m.tradition.is_empty() {
                    cards.push((lang.tr("Drain"), vec![row(m.drain_expression.replace(['{', '}'], ""), format!("{}d6", m.drain_pool), true)]));
                }
                if self.doc.mag_enabled() {
                    cards.push((
                        lang.tr("Astral"),
                        vec![row(lang.tr("Initiative"), format!("{} + {}d6", m.astral_initiative, m.astral_initiative_dice), true), row(lang.tr("Astral limit"), m.astral_limit.to_string(), false)],
                    ));
                }
            }
            Tab::Technomancer if !m.stream.is_empty() => {
                cards.push((lang.tr("Stream"), vec![row(lang.tr("Stream"), m.stream.clone(), false), row(m.fading_expression.replace(['{', '}'], ""), format!("{}d6", m.fading_pool), true)]));
            }
            Tab::Adept => {
                if let Some((total, used)) = m.power_points {
                    let left = total - used;
                    cards.push((lang.tr("Power Points"), vec![row(lang.tr("Used"), format!("{used} / {total}"), false), row(lang.tr("Left"), format!("{left}"), left > 0.0)]));
                }
            }
            Tab::Initiation => {
                changed |= self.ws_initiation(ui, engine, lang);
            }
            _ => {}
        }
        if !cards.is_empty() {
            // As wide as fit side by side.
            let gap = 8.0;
            let widths: Vec<f32> = widgets::even_widths(ui.available_width(), cards.len(), gap).into_iter().map(|w| w.min(220.0)).collect();
            widgets::mini_cards(ui, &cards, gap, &widths);
        }
        changed
    }

    /// The tradition picker.
    fn ws_tradition(&mut self, ui: &mut egui::Ui, lang: &Language, status: &mut Status) -> bool {
        let current = self.doc.doc.child("tradition").map(|t| t.get("name")).unwrap_or_default();
        let mut pick: Option<String> = None;
        ui.horizontal(|ui| {
            widgets::form_label(ui, &lang.tr("Tradition"));
            crate::combo::Combo::from_id_salt("ws_tradition").selected_text(if current.is_empty() { lang.tr("Choose…") } else { current.clone() }).width(ui.available_width().min(240.0)).show_ui(ui, |ui| {
                if let Ok(doc) = self.store.doc("traditions.xml") {
                    for r in data::records(&doc, "traditions", "tradition") {
                        if crate::combo::selectable_label(ui, current == r.name(), r.name()).clicked() {
                            pick = Some(r.name());
                        }
                    }
                }
            });
        });
        match pick {
            Some(p) => self.doc.run(Command::SetTradition { name: p }, status).is_some(),
            None => false,
        }
    }

    /// Initiate or submersion grade and, in career, the next grade with
    /// its options and karma cost.
    fn ws_initiation(&mut self, ui: &mut egui::Ui, engine: &Engine, lang: &Language) -> bool {
        let ws = theme::ws(ui);
        let techno = self.doc.res_enabled() && !self.doc.mag_enabled();
        let grade = self.doc.doc.get_i32(if techno { "submersiongrade" } else { "initiategrade" }).unwrap_or(0);
        let mut take_back = false;
        widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(if techno { lang.tr("Submersion Grade") } else { lang.tr("Initiate Grade") }).font(widgets::bold(13.0)).color(ws.text));
                ui.label(widgets::mono(grade.to_string(), 17.0, ws.accent));
                // In creation with the house rule "Allow initiation in
                // creation" (its karma counts in the creation budget).
                let allowed = self.doc.created || self.settings.as_ref().is_some_and(|s| s.flag("allowinitiationincreatemode"));
                let karma = if self.doc.created { self.doc.karma } else { self.budget.as_ref().map_or(0, |b| b.karma_left()) };
                if allowed && (self.doc.mag_enabled() || self.doc.res_enabled()) {
                    ui.add_space(8.0);
                    let opts = &mut self.initiation;
                    let less = lang.tr("Lowers the karma cost of the next grade");
                    // Schooling is paid for (initiates, in career).
                    let (school, school_tip) = if techno || !self.doc.created {
                        (lang.tr("Schooling"), less.clone())
                    } else {
                        let price = chummer_core::format::nuyen(career::SCHOOLING_NUYEN);
                        (format!("{} ({price})", lang.tr("Schooling")), format!("{less}. {}", lang.tr_fmt("Costs {0}", &[&price])))
                    };
                    for (on, label, tip) in [(&mut opts.group, lang.tr("Group"), &less), (&mut opts.ordeal, lang.tr("Ordeal"), &less), (&mut opts.schooling, school, &school_tip)] {
                        if widgets::toggle_pill(ui, *on, &label).on_hover_text(tip).clicked() {
                            *on ^= true;
                        }
                    }
                    let cost = career::initiation_karma_cost(engine, &self.doc, self.initiation);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = format!("{} ({})", if techno { lang.tr("Submerge") } else { lang.tr("Initiate") }, k(cost));
                        let tip = lang.tr_fmt("Grade {0} for {1} karma", &[&(grade + 1), &cost]);
                        if widgets::cost_button(ui, &label, karma >= cost, &tip, &lang.tr("Not enough karma")).clicked() {
                            self.action = Some(CareerAction::Initiate(self.initiation));
                            // Group, ordeal and schooling were for this grade.
                            self.initiation = Default::default();
                        }
                        // At creation a grade taken can be taken back, from
                        // the same place (its karma returns to the build).
                        if !self.doc.created && grade > 0 {
                            let tip = lang.tr_fmt("Take back grade {0}; its karma returns to the build", &[&grade]);
                            if widgets::button(ui, Some(icons::ARROW_COUNTER_CLOCKWISE), &lang.tr_fmt("Take back grade {0}", &[&grade]), widgets::Look::Ghost, 24.0).on_hover_text(tip).clicked() {
                                take_back = true;
                            }
                        }
                    });
                }
            });
        });
        take_back && self.doc.set(Command::RemoveInitiationGrade)
    }
}

/// The summon card's choices, kept per character (egui memory).
#[derive(Clone)]
struct Summon {
    kind: usize,
    force: i32,
    services: i32,
    bound: bool,
}

impl CharacterView {
    /// The types a magician summons (the tradition's five) or a
    /// technomancer compiles (the stream's sprites, else the core five).
    fn ws_summon_kinds(&self, sprite: bool) -> Vec<(String, String)> {
        if sprite {
            let stream = self.doc.field("stream");
            let from_stream: Vec<String> = self
                .store
                .doc("streams.xml")
                .ok()
                .and_then(|d| d.child("traditions").and_then(|t| t.children_named("tradition").find(|t| t.get("name") == stream)).and_then(|t| t.child("spirits")).map(|sp| sp.children_named("spirit").map(chummer_core::xml::Element::text).collect()))
                .unwrap_or_default();
            let names: Vec<String> = if from_stream.is_empty() { ["Courier Sprite", "Crack Sprite", "Data Sprite", "Fault Sprite", "Machine Sprite"].iter().map(|s| (*s).to_owned()).collect() } else { from_stream };
            let mut out: Vec<(String, String)> = names.into_iter().map(|n| (String::new(), n)).collect();
            // Sprites an echo or a quality adds (`addsprite`), saying from what.
            for (from, n) in self.ws_unlocks("AddSprite") {
                if !out.iter().any(|(_, x)| *x == n) {
                    out.push((from, n));
                }
            }
            return out;
        }
        let holder = match self.doc.doc.child("tradition") {
            Some(t) if t.elements().next().is_some() => t,
            _ => &self.doc.doc,
        };
        let mut out: Vec<(String, String)> = chummer_core::items::magic::summary::SPIRIT_SLOTS
            .iter()
            .map(|(label, k)| ((*label).to_owned(), holder.get(k)))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        // Spirits a mentor or a quality adds (`addspirit`), saying from what.
        for (from, n) in self.ws_unlocks("AddSpirit") {
            if !out.iter().any(|(_, x)| *x == n) {
                out.push((from, n));
            }
        }
        // An aspected conjurer may summon only these (`limitspiritcategory`).
        let only: Vec<String> = self.ws_unlocks("LimitSpiritCategory").into_iter().map(|(_, n)| n).collect();
        if !only.is_empty() {
            out.retain(|(_, n)| only.contains(n));
        }
        out
    }

    /// What gives the character an improvement of `kind` (one each), with
    /// its name.
    pub(crate) fn ws_unlock_sources(&self, kind: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for i in self.doc.improvements.of_kind(kind).filter(|i| i.enabled) {
            let from = chummer_core::items::edit::improvement_source(&self.doc, i);
            if !out.iter().any(|(f, _)| *f == from) {
                out.push((from, i.improved_name.clone()));
            }
        }
        out
    }

    /// The improvements of `kind` the character has: (what gives it, the
    /// name it improves), e.g. a spirit an item lets it summon.
    pub(crate) fn ws_unlocks(&self, kind: &str) -> Vec<(String, String)> {
        self.doc
            .improvements
            .of_kind(kind)
            .filter(|i| i.enabled && !i.improved_name.is_empty())
            .map(|i| {
                let from = chummer_core::items::edit::improvement_source(&self.doc, i);
                (from, i.improved_name.clone())
            })
            .collect()
    }

    /// Summon a spirit / compile a sprite: its type (the tradition's five
    /// or the sprites), its Force, the services owed (pips to click) and
    /// whether it is bound (registered), then one `AddItem`. Always where
    /// the spirits are listed: the one place they come from.
    fn ws_summon_card(&mut self, ui: &mut egui::Ui, sprite: bool, lang: &Language, status: &mut Status) -> bool {
        let ws = theme::ws(ui);
        let kinds = self.ws_summon_kinds(sprite);
        let id = egui::Id::new(("ws_summon", self.ws_id(), sprite));
        let attr = if sprite { "RES" } else { "MAG" };
        let most = (self.sheet.attr(attr) * 2).max(1);
        let mut st: Summon = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(Summon { kind: 0, force: self.sheet.attr(attr).max(1), services: 1, bound: true });
        st.kind = st.kind.min(kinds.len().saturating_sub(1));
        st.force = st.force.clamp(1, most);
        let mut add = false;
        widgets::card_frame(&ws).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            if kinds.is_empty() {
                ui.label(RichText::new(lang.tr("Choose a tradition first: its five spirits are the ones you summon.")).size(12.0).color(ws.muted));
                return;
            }
            // The type: a chip per spirit, its spell type above it.
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (k, (label, name)) in kinds.iter().enumerate() {
                    let text = if label.is_empty() { lang.tr(name) } else { format!("{} ({})", lang.tr(name), lang.tr(label)) };
                    if widgets::toggle_pill(ui, st.kind == k, &text).clicked() {
                        st.kind = k;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.label(RichText::new(lang.tr("Force")).size(12.0).color(ws.muted));
                widgets::stepper(ui, id.with("force"), &mut st.force, 1, most, &lang.tr("Lower Force"), &lang.tr("Raise Force"));
                ui.add_space(8.0);
                ui.label(RichText::new(if sprite { lang.tr("Tasks") } else { lang.tr("Services") }).size(12.0).color(ws.muted));
                // Pips to click: as many as it owes (a click on the last
                // filled one takes it back).
                let max = 10;
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(max as f32 * 18.0, 18.0), egui::Sense::click());
                let t = ui.ctx().animate_value_with_time(id.with("pips"), st.services as f32, 0.15);
                for i in 0..max {
                    let c = egui::Rect::from_min_size(egui::pos2(rect.left() + i as f32 * 18.0, rect.top()), egui::vec2(14.0, 14.0)).translate(egui::vec2(0.0, 2.0));
                    let hover = resp.hover_pos().is_some_and(|p| p.x >= c.left() - 2.0 && p.x < c.right() + 2.0);
                    let fill = (t - i as f32).clamp(0.0, 1.0);
                    ui.painter().circle_stroke(c.center(), 6.5, egui::Stroke::new(1.0_f32, if hover { ws.primary } else { ws.control }));
                    if fill > 0.0 {
                        ui.painter().circle_filled(c.center(), 5.0 * fill, ws.accent);
                    }
                }
                if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked()) {
                    let n = (((p.x - rect.left()) / 18.0).floor() as i32 + 1).clamp(1, max);
                    st.services = if n == st.services { n - 1 } else { n };
                }
                ui.label(RichText::new(st.services.to_string()).size(12.0).color(ws.text));
            });
            // An unlock that changes what can be done here, said here.
            if sprite {
                for (from, _) in self.ws_unlock_sources("AllowSpriteFettering") {
                    widgets::tag(ui, &lang.tr_fmt("Fettering allowed — {0}", &[&from]), ws.accent, ws.accent.gamma_multiply(0.6)).on_hover_text(lang.tr("Registered sprites can be fettered (their row's Fettered)"));
                }
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let bound_label = if sprite { lang.tr("Registered") } else { lang.tr("Bound") };
                if widgets::toggle_pill(ui, st.bound, &bound_label).on_hover_text(if sprite { lang.tr("Registered: it stays, owing its tasks") } else { lang.tr("Bound: it stays, owing its services (Binding)") }).clicked() {
                    st.bound = !st.bound;
                }
                let verb = if sprite { lang.tr("Compile") } else { lang.tr("Summon") };
                let name = kinds.get(st.kind).map(|(_, n)| lang.tr(n)).unwrap_or_default();
                add = widgets::button(ui, Some(icons::SPARKLE), &format!("{verb} {name} {}", st.force), Look::Primary, 26.0).clicked();
            });
        });
        let mut changed = false;
        if add {
            if let Some((_, name)) = kinds.get(st.kind) {
                let purchase = chummer_core::items::Purchase { rating: st.force, qty: st.services as f64, cost_multiplier: 1.0, answer: (!st.bound).then(|| chummer_core::items::magic::spirit::UNBOUND.to_owned()), ..Default::default() };
                let cmd = chummer_core::command::Command::AddItem { tag: "spirit".into(), record: chummer_core::command::RecordRef { id: String::new(), name: name.clone() }, purchase };
                match self.doc.apply(cmd) {
                    Ok(r) => {
                        *status = Some((r.description, false));
                        changed = true;
                    }
                    Err(e) => *status = Some((e.reason, true)),
                }
            }
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, st));
        changed
    }
}
