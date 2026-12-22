//! Choosing the metatype, priorities, talent and talent skills: the body
//! of the New Character wizard and of "Change Priority Selection" /
//! "Change Metatype" for a character in creation (Chummer's
//! `SelectMetatypePriority` and `SelectMetatypeKarma`, which the menu item
//! opens again on the existing character).

use chummer_core::chargen::rebuild::{talent_allowed, Choice};
use chummer_core::chargen::{self, HeritageOption, Priorities, TalentOption, CATEGORIES, LETTERS};
use chummer_core::engine::Engine;
use chummer_core::lang::Language;
use chummer_core::settings::CharacterSettings;
use eframe::egui;

use crate::workspace::dialog;

/// The choices being made.
#[derive(Debug, Clone)]
pub struct ChoicePicker {
    /// Heritage, Talent, Attributes, Skills, Resources.
    pub priorities: [char; 5],
    pub metatype: String,
    pub metavariant: String,
    pub talent: String,
    pub talent_skills: Vec<String>,
}

impl Default for ChoicePicker {
    fn default() -> Self {
        ChoicePicker { priorities: ['D', 'E', 'A', 'B', 'C'], metatype: "Human".into(), metavariant: String::new(), talent: "Mundane".into(), talent_skills: Vec::new() }
    }
}

impl ChoicePicker {
    /// Starting from a character's current choice.
    pub fn from_choice(c: &Choice) -> ChoicePicker {
        ChoicePicker {
            priorities: c.priorities.map_or(ChoicePicker::default().priorities, |p| p.0),
            metatype: c.metatype.clone(),
            metavariant: c.metavariant.clone().unwrap_or_default(),
            talent: if c.talent.is_empty() { "Mundane".into() } else { c.talent.clone() },
            talent_skills: c.talent_skills.clone(),
        }
    }

    /// The choice as the command takes it.
    pub fn choice(&self, karma_build: bool) -> Choice {
        Choice {
            metatype: self.metatype.clone(),
            metavariant: Some(self.metavariant.clone()).filter(|v| !v.is_empty()),
            priorities: (!karma_build).then_some(Priorities(self.priorities)),
            talent: if karma_build { String::new() } else { self.talent.clone() },
            talent_skills: if karma_build { Vec::new() } else { self.talent_skills.clone() },
        }
    }

    /// Whether the choice can be taken: valid letters and every talent
    /// skill picked.
    pub fn ready(&self, settings: &CharacterSettings) -> bool {
        let karma_build = karma_build(settings);
        (karma_build || Priorities(self.priorities).validate(settings).is_ok()) && self.talent_skills.iter().all(|s| !s.is_empty())
    }

    /// The priorities grid (priority builds), then the metatype list and
    /// the talent with its skills side by side.
    pub fn ui(&mut self, ui: &mut egui::Ui, engine: &Engine, settings: &CharacterSettings, lang: &Language) {
        let karma_build = karma_build(settings);
        if !karma_build {
            dialog::heading(ui, &lang.tr("Priorities"));
            // Beside the grid, when there is room: the priorities as a
            // pentagon (a decoration that shows the balance; it eases
            // when rows swap).
            if ui.available_width() >= 850.0 {
                let size = 205.0;
                let w = ui.available_width() - size - 16.0;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_max_width(w);
                        priority_grid(ui, "wizard", &mut self.priorities, engine, settings, lang, true);
                    });
                    ui.vertical(|ui| {
                        ui.add_space(24.0);
                        let rows: Vec<(String, char)> = RADAR_ROWS.iter().map(|(i, l)| (lang.tr(l), self.priorities[*i])).collect();
                        let _ = crate::workspace::radar::show(ui, "wizard_priorities", &crate::workspace::radar::priority_axes(&rows), size, true);
                    });
                });
            } else {
                priority_grid(ui, "wizard", &mut self.priorities, engine, settings, lang, true);
            }
        }
        let prios = Priorities(self.priorities);
        if !karma_build {
            // (Sum-to-Ten's sum is under the grid already.)
            match prios.validate(settings) {
                Err(e) if settings.build_method() != "SumtoTen" => {
                    dialog::warning(ui, e);
                }
                _ => {}
            }
        } else {
            dialog::note(ui, lang.tr("Everything is bought with karma. Magic and resonance come from qualities (Magician, Adept, Technomancer, ...) added after creation starts."));
        }
        dialog::rule(ui);

        ui.columns(2, |cols| {
            // Metatype
            let ui = &mut cols[0];
            dialog::heading(ui, &lang.tr("Metatype"));
            let heritage: Vec<HeritageOption> = if karma_build { chargen::karma_metatypes(&engine.store) } else { chargen::heritage_options(&engine.store, settings, prios.get("Heritage")) };
            if !heritage.iter().any(|h| h.metatype == self.metatype) {
                if let Some(h) = heritage.first() {
                    self.metatype = h.metatype.clone();
                    self.metavariant.clear();
                }
            }
            dialog::list_frame(ui).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("wiz_meta").max_height(220.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    for h in &heritage {
                        let extra = if karma_build {
                            lang.tr_fmt("{0} karma", &[&h.karma])
                        } else if h.karma > 0 {
                            format!("{}, {}", lang.tr_fmt("{0} special", &[&h.special]), lang.tr_fmt("{0} karma", &[&h.karma]))
                        } else {
                            lang.tr_fmt("{0} special", &[&h.special])
                        };
                        if dialog::list_row(ui, self.metatype == h.metatype, &h.metatype, &extra, false).clicked() {
                            self.metatype = h.metatype.clone();
                            self.metavariant.clear();
                        }
                    }
                });
            });
            if let Some(h) = heritage.iter().find(|h| h.metatype == self.metatype) {
                if !h.metavariants.is_empty() {
                    ui.add_space(4.0);
                    crate::combo::Combo::from_id_salt("wiz_variant")
                        .selected_text(if self.metavariant.is_empty() { lang.tr("No metavariant") } else { self.metavariant.clone() })
                        .show_ui(ui, |ui| {
                            crate::combo::selectable_value(ui, &mut self.metavariant, String::new(), lang.tr("No metavariant"));
                            for (n, sp, k) in &h.metavariants {
                                crate::combo::selectable_value(ui, &mut self.metavariant, n.clone(), format!("{n} ({}, {})", lang.tr_fmt("{0} special", &[sp]), lang.tr_fmt("{0} karma", &[k])));
                            }
                        });
                }
            }

            // Talent
            let ui = &mut cols[1];
            if karma_build {
                self.talent = "Mundane".into();
                self.talent_skills.clear();
                return;
            }
            dialog::heading(ui, &lang.tr("Magic or Resonance"));
            let talents: Vec<TalentOption> = chargen::talent_options(&engine.store, settings, prios.get("Talent"));
            let allowed: Vec<&TalentOption> = talents.iter().filter(|t| talent_allowed(t, &self.metatype)).collect();
            if !allowed.iter().any(|t| t.value == self.talent) {
                // Mundane when offered, else a talent that needs no
                // skill choices, so the choice works straight away.
                let pick = allowed.iter().find(|t| t.value == "Mundane").or_else(|| allowed.iter().find(|t| t.skill_qty() <= 0)).or(allowed.first());
                if let Some(t) = pick {
                    self.talent = t.value.clone();
                    self.talent_skills.clear();
                }
            }
            dialog::list_frame(ui).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for t in &allowed {
                    if dialog::list_row(ui, self.talent == t.value, &t.display, "", false).clicked() && self.talent != t.value {
                        self.talent = t.value.clone();
                        self.talent_skills.clear();
                    }
                }
            });
            if let Some(t) = allowed.iter().find(|t| t.value == self.talent) {
                let qty = t.skill_qty().max(0) as usize;
                if qty > 0 {
                    ui.add_space(6.0);
                    dialog::label(ui, &if t.grouped() { lang.tr_fmt("Choose {0} skill groups at rating {1}", &[&qty, &t.skill_val()]) } else { lang.tr_fmt("Choose {0} skills at rating {1}", &[&qty, &t.skill_val()]) });
                    let options = chargen::talent_skill_options(&engine.store, t);
                    self.talent_skills.resize(qty, String::new());
                    for i in 0..qty {
                        let cur = self.talent_skills[i].clone();
                        crate::combo::Combo::from_id_salt(("tskill", i)).selected_text(if cur.is_empty() { lang.tr("Choose…") } else { cur.clone() }).width(220.0).show_ui(ui, |ui| {
                            for o in &options {
                                let taken = self.talent_skills.iter().enumerate().any(|(j, s)| j != i && s == o);
                                if !taken && crate::combo::selectable_label(ui, cur == *o, o).clicked() {
                                    self.talent_skills[i] = o.clone();
                                }
                            }
                        });
                    }
                } else {
                    self.talent_skills.clear();
                }
            }
        });
    }
}

/// Karma and Life Module builds buy the metatype with karma.
pub fn karma_build(settings: &CharacterSettings) -> bool {
    matches!(settings.build_method().as_str(), "Karma" | "LifeModule")
}

/// The label of the menu item / button that opens [`ChangeDialog`]:
/// Chummer's "Change Priority Selection" for priority builds, "Change
/// Metatype" for karma builds.
pub fn change_label(lang: &Language, buildmethod: &str) -> String {
    if chummer_core::character::uses_priority_tables(buildmethod) {
        lang.tr("Change Priority Selection…")
    } else {
        lang.tr("Change Metatype…")
    }
}

/// What the priorities of a category give at a letter, in a few words.
fn describe(engine: &Engine, settings: &CharacterSettings, lang: &Language, cat: &str, letter: char) -> String {
    let Some(n) = chargen::priority_node(&engine.store, settings, cat, letter) else { return String::new() };
    match cat {
        "Attributes" => lang.tr_fmt("{0} attribute points", &[&n.get("attributes")]),
        "Skills" => lang.tr_fmt("{0} skill points, {1} group points", &[&n.get("skills"), &n.get("skillgroups")]),
        "Resources" => chummer_core::format::nuyen(n.get_f64("resources").unwrap_or(0.0)),
        "Heritage" => {
            let names: Vec<String> = n.child("metatypes").map(|m| m.children_named("metatype").map(|x| x.get("name")).take(5).collect()).unwrap_or_default();
            names.join(", ")
        }
        _ => {
            let names: Vec<String> = n.child("talents").map(|m| m.children_named("talent").map(|x| x.get("value")).collect()).unwrap_or_default();
            names.join(", ")
        }
    }
}

/// "Change Priority Selection" / "Change Metatype" for a character in
/// creation: the picker, started from the character's choice (or a
/// proposed one, like two swapped priorities), and OK / Cancel.
pub struct ChangeDialog {
    picker: ChoicePicker,
    /// Why the last OK (or the swap that opened the dialog) was refused.
    pub error: Option<String>,
}

/// What [`ChangeDialog::show`] returned this frame.
pub enum ChangeOutcome {
    None,
    Cancel,
    Apply(Choice),
}

impl ChangeDialog {
    pub fn new(start: &Choice, error: Option<String>) -> ChangeDialog {
        ChangeDialog { picker: ChoicePicker::from_choice(start), error }
    }

    pub fn show(&mut self, ctx: &egui::Context, engine: &Engine, settings: &CharacterSettings, buildmethod: &str, lang: &Language) -> ChangeOutcome {
        let mut open = true;
        let mut out = ChangeOutcome::None;
        let title = change_label(lang, buildmethod).trim_end_matches('…').to_owned();
        let karma = karma_build(settings);
        dialog::window(ctx, "change_metatype", &title, &mut open, egui::vec2(900.0, 0.0), true, |ui| {
            // As tall as the choices; OK and Cancel stay in view when they
            // scroll.
            let body_max = (dialog::max_window_size(ctx).y - 30.0 - 100.0).max(200.0);
            egui::ScrollArea::vertical().id_salt("change_body").max_height(body_max).auto_shrink([false, true]).show(ui, |ui| {
                dialog::note(ui, lang.tr("Points, karma and items already spent stay; attributes are cut to the new maximums. Undo takes the change back."));
                ui.add_space(4.0);
                self.picker.ui(ui, engine, settings, lang);
            });
            if let Some(e) = &self.error {
                ui.add_space(4.0);
                dialog::warning(ui, e.clone());
            }
            dialog::buttons(ui, |ui| {
                let ok = ui.add_enabled_ui(self.picker.ready(settings), |ui| dialog::button(ui, &lang.tr("Change"), true)).inner;
                if ok.clicked() {
                    out = ChangeOutcome::Apply(self.picker.choice(karma));
                }
                if dialog::button(ui, &lang.tr("Cancel"), false).clicked() {
                    out = ChangeOutcome::Cancel;
                }
            });
        });
        if !open {
            return ChangeOutcome::Cancel;
        }
        out
    }
}

/// The priority radar's axes: (`chargen::CATEGORIES` index, label).
pub(crate) const RADAR_ROWS: [(usize, &str); 5] = [(0, "Metatype"), (2, "Attributes"), (1, "Magic"), (3, "Skills"), (4, "Resources")];

/// The rows of the priority grid, in the order people read them:
/// (`chargen::CATEGORIES` index, label).
pub(crate) const GRID_ROWS: [(usize, &str); 5] = [(0, "Metatype"), (2, "Attributes"), (1, "Magic or Resonance"), (3, "Skills"), (4, "Resources")];

/// A list for a grid cell: up to three whole, else the first two and
/// "+N more" (the whole list is the cell's hover).
fn short_list(items: &[String]) -> String {
    match items.len() {
        0..=3 => items.join(", "),
        n => format!("{}, {}", items[..2].join(", "), format!("+{}", n - 2)),
    }
}

/// What a letter gives a category, for a grid cell: (the line shown,
/// the whole on hover).
fn cell_text(engine: &Engine, settings: &CharacterSettings, lang: &Language, cat: &str, letter: char) -> (String, String) {
    match cat {
        "Heritage" => {
            // The core five first (the data lists A.I.s and others among
            // them).
            let mut h = chargen::heritage_options(&engine.store, settings, letter);
            const CORE: [&str; 5] = ["Human", "Elf", "Dwarf", "Ork", "Troll"];
            h.sort_by_key(|o| CORE.iter().position(|c| *c == o.metatype).unwrap_or(CORE.len()));
            let all: Vec<String> = h.iter().map(|o| format!("{}\u{a0}{}", o.metatype, o.special)).collect();
            let line = short_list(&all);
            (line, format!("{}\n{}", lang.tr("Metatypes, with their special attribute points:"), all.join("\n")))
        }
        "Talent" => {
            let t = chargen::talent_options(&engine.store, settings, letter);
            let names: Vec<String> = t.iter().map(|o| lang.tr(&o.value)).collect();
            let full: Vec<String> = t.iter().map(|o| o.display.clone()).collect();
            (short_list(&names), full.join("\n"))
        }
        _ => {
            let d = describe(engine, settings, lang, cat, letter);
            // The row's name says what the points are for.
            let n = chargen::priority_node(&engine.store, settings, cat, letter);
            let line = match (cat, n) {
                ("Skills", Some(n)) => format!("{}\n{}", lang.tr_fmt("{0} points", &[&n.get("skills")]), lang.tr_fmt("{0} for groups", &[&n.get("skillgroups")])),
                ("Attributes", Some(n)) => lang.tr_fmt("{0} points", &[&n.get("attributes")]),
                _ => d.clone(),
            };
            (line, d)
        }
    }
}

/// The priorities as a 5 × 5 grid: a row per category (Metatype,
/// Attributes, Magic or Resonance, Skills, Resources), a column per
/// letter, each cell what that letter gives under the preset. A click (or
/// the arrows and Enter) gives a row its letter; where each letter is
/// used once, the row that had it takes the old one, and its mark slides
/// over to show the swap. Sum-to-Ten lets letters repeat and shows the
/// running sum against the preset's total. Returns true when the
/// priorities changed.
#[allow(clippy::too_many_arguments)]
pub fn priority_grid(ui: &mut egui::Ui, id: impl std::hash::Hash, priorities: &mut [char; 5], engine: &Engine, settings: &CharacterSettings, lang: &Language, editable: bool) -> bool {
    use crate::workspace::{icons, widgets};
    use egui::{RichText, Sense};
    let ws = crate::theme::ws(ui);
    let id = ui.id().with(("priority_grid", id));
    let sum_to_ten = settings.build_method() == "SumtoTen";
    let array: Vec<char> = settings.text("priorityarray", "ABCDE").chars().collect();
    let mut changed = false;
    // Head: the letters, and for Sum-to-Ten the sum so far.
    // Narrow (a side-by-side page, a small window): each row's name
    // above its cells, which then have the whole width.
    // (What is in view: a row above may have widened the page.)
    let room = ui.available_width().min(ui.clip_rect().right() - ui.cursor().left());
    let narrow = room < 640.0;
    let label_w = if narrow { 0.0 } else { 150.0 };
    let gap = 4.0;
    let grid_w = (room - if narrow { 0.0 } else { label_w + gap }).clamp(5.0 * 56.0, 5.0 * 230.0);
    let cells = widgets::even_widths(grid_w, 5, gap);
    let left_of = |i: usize| cells[..i.min(5)].iter().sum::<f32>() + gap * i as f32;
    // A cell's text: in the middle of it, "…" when it is longer.
    let pad = if narrow { 5.0 } else { 8.0 };
    let put = |ui: &egui::Ui, rect: egui::Rect, line: String, color: egui::Color32, check_w: f32| {
        let text_rect = rect.shrink2(egui::vec2(pad, 4.0)).with_max_x(rect.right() - check_w);
        let font = egui::FontId::proportional(11.5);
        let line_h = ui.painter().layout_no_wrap("X".into(), font.clone(), color).size().y.max(1.0);
        let mut job = egui::text::LayoutJob::simple(line, font, color, text_rect.width());
        job.wrap.max_rows = ((text_rect.height() / line_h).floor() as usize).max(1);
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(egui::pos2(text_rect.left(), rect.center().y - galley.size().y / 2.0), galley, color);
    };
    let row_h = if narrow { 56.0 } else { 42.0 };
    // Room on the right of the text for the check.
    let check_w = if narrow { 12.0 } else { 20.0 };
    ui.horizontal(|ui| {
        if !narrow {
            ui.add_space(label_w + gap);
        }
        for (k, l) in LETTERS.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(egui::vec2(cells[k], 18.0), Sense::hover());
            let note = if sum_to_ten { format!("{l} ({})", Priorities::sum_to_ten_value(*l)) } else { l.to_string() };
            let offered = sum_to_ten || array.contains(l);
            ui.painter().text(egui::pos2(r.left() + pad, r.center().y), egui::Align2::LEFT_CENTER, note, widgets::bold(12.5), if offered { ws.text } else { ws.muted.gamma_multiply(0.6) });
            if k < 4 {
                ui.add_space(gap - ui.spacing().item_spacing.x);
            }
        }
    });
    // Keyboard: Tab reaches the cells; the arrows move
    // it to the next cell, Enter or Space gives the row that letter.
    let cell_id = |row: usize, col: usize| id.with(("cell", row, col));
    let mut assign: Option<(usize, char)> = None;
    let mut focus_to: Option<(usize, usize)> = None;
    for (row, (cat_i, label)) in GRID_ROWS.iter().enumerate() {
        let cat = CATEGORIES[*cat_i];
        let current = priorities[*cat_i];
        if narrow {
            ui.add_space(2.0);
            ui.label(RichText::new(lang.tr(label)).size(12.0).color(ws.text));
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if !narrow {
                let (lr, _) = ui.allocate_exact_size(egui::vec2(label_w, row_h), Sense::hover());
                ui.painter().text(egui::pos2(lr.left(), lr.center().y), egui::Align2::LEFT_CENTER, lang.tr(label), egui::FontId::proportional(13.0), ws.text);
            }
            let mut first_cell = egui::Rect::NOTHING;
            for (col, l) in LETTERS.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(cells[col], row_h), Sense::hover());
                let resp = ui.interact(rect, cell_id(row, col), if editable { Sense::click() } else { Sense::hover() });
                let focused = resp.has_focus();
                if focused {
                    ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false }));
                    ui.input(|i| {
                        let (mut r, mut c) = (row, col);
                        if i.key_pressed(egui::Key::ArrowDown) {
                            r = (r + 1).min(4);
                        }
                        if i.key_pressed(egui::Key::ArrowUp) {
                            r = r.saturating_sub(1);
                        }
                        if i.key_pressed(egui::Key::ArrowRight) {
                            c = (c + 1).min(4);
                        }
                        if i.key_pressed(egui::Key::ArrowLeft) {
                            c = c.saturating_sub(1);
                        }
                        if (r, c) != (row, col) {
                            focus_to = Some((r, c));
                        }
                    });
                }
                if col == 0 {
                    first_cell = rect;
                }
                let (line, full) = cell_text(engine, settings, lang, cat, *l);
                let on = current == *l;
                // A letter the preset's priorities do not have (Street
                // Scum's BCDEE has no A): shown, not taken.
                let offered = sum_to_ten || array.contains(l);
                let hovered = resp.hovered() && editable && offered;
                ui.painter().rect(rect, egui::CornerRadius::same(6), if hovered && !on { ws.hover } else if offered { ws.raised } else { ws.well }, egui::Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
                // (The chosen cell's fill is drawn after the row, where its
                // mark slides to.)
                // (The row's own cell: written over the mark, below.)
                if !on {
                    put(ui, rect, line, if offered { ws.muted } else { ws.muted.gamma_multiply(0.5) }, check_w);
                }
                if focused {
                    ui.painter().rect_stroke(rect.expand(1.0), egui::CornerRadius::same(7), egui::Stroke::new(2.0_f32, ws.primary), egui::StrokeKind::Outside);
                }
                let resp = if offered {
                    resp.on_hover_text(format!("{} {l}: {}", lang.tr(label), full))
                } else {
                    resp.on_hover_text(lang.tr_fmt("This preset's priorities are {0}: no {1}.", &[&array.iter().collect::<String>(), l]))
                };
                // (A focused cell is clicked by Enter and Space too. A
                // mouse click leaves the keys alone: Ctrl+Z undoes it.)
                if resp.clicked() && offered {
                    assign = Some((*cat_i, *l));
                }
            }
            // The mark of the row's letter: it slides to a new column.
            let target = LETTERS.iter().position(|x| *x == current).unwrap_or(0) as f32;
            let x = ui.ctx().animate_value_with_time(id.with(("mark", row)), target, 0.22);
            let (at, part) = (x.floor() as usize, x.fract());
            let left = left_of(at) + (left_of(at + 1) - left_of(at)) * part;
            let mark = egui::Rect::from_min_size(egui::pos2(first_cell.left() + left, first_cell.top()), egui::vec2(cells[at.min(4)], first_cell.height()));
            ui.painter().rect(mark, egui::CornerRadius::same(6), ws.selection.gamma_multiply(0.55), egui::Stroke::new(1.5_f32, ws.primary), egui::StrokeKind::Inside);
            if (x - target).abs() < 0.01 {
                // At rest: the cell's text again over the mark.
                let (line, _) = cell_text(engine, settings, lang, cat, current);
                // (Room on the right for the check.)
                put(ui, mark, line, ws.text, check_w);
                ui.painter().text(mark.right_top() + egui::vec2(if narrow { -3.0 } else { -8.0 }, 6.0), egui::Align2::RIGHT_TOP, icons::CHECK, egui::FontId::proportional(if narrow { 10.0 } else { 11.0 }), ws.accent);
            } else {
                ui.ctx().request_repaint();
            }
        });
    }
    if let Some((r, c)) = focus_to {
        ui.memory_mut(|m| m.request_focus(cell_id(r, c)));
    }
    if let Some((cat_i, l)) = assign.filter(|_| editable) {
        let old = priorities[cat_i];
        if old != l {
            if !sum_to_ten {
                // Each letter as often as the preset's array has it: the
                // row that holds one too many takes the old letter.
                let want = array.iter().filter(|x| **x == l).count();
                let have = priorities.iter().filter(|x| **x == l).count();
                if have >= want.max(1) {
                    if let Some(j) = (0..5).find(|j| *j != cat_i && priorities[*j] == l) {
                        priorities[j] = old;
                    }
                }
            }
            priorities[cat_i] = l;
            changed = true;
        }
    }
    // Sum-to-Ten: the sum against the preset's total.
    if sum_to_ten {
        let p = Priorities(*priorities);
        let want = settings.int("sumtoten", 10);
        let color = if p.sum() == want { ws.stun } else { ws.warning };
        ui.add_space(4.0);
        ui.label(RichText::new(lang.tr_fmt("Priority values add up to {0} of {1}", &[&p.sum(), &want])).size(12.0).color(color));
    }
    changed
}
