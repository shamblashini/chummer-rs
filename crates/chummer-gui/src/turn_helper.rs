//! "What can I do?": the book's actions in a drawer that slides in from
//! the right: searchable, by cost (Free, Simple, Complex, Interrupt) and
//! where they belong (combat, magic, the Matrix …), only those the
//! character can take unless "Show all" is on. A row unfolds its rule
//! (a house rule first); an action the app can work out the pool of has
//! a Roll button.
//!
//! One component: At the table opens it from Initiative, the battle
//! map's action ring from "More actions…" (combat only).

use std::sync::OnceLock;

use chummer_core::calc::Sheet;
use chummer_core::character::Character;
use chummer_core::knowledge;
use chummer_core::lang::Language;
use chummer_core::play::actions::{self, BookAction, Context, Cost};
use eframe::egui::{self, RichText};

use crate::workspace::widgets::{self, Look};
use crate::workspace::{dialog, icons};

/// The book's actions, read once.
fn book() -> &'static [BookAction] {
    static ALL: OnceLock<Vec<BookAction>> = OnceLock::new();
    ALL.get_or_init(|| chummer_core::data::shared_store().map(actions::all).unwrap_or_default())
}

/// A roll asked for from the drawer: its label and pool.
pub struct Ask {
    pub label: String,
    pub pool: u32,
}

#[derive(Default)]
pub struct TurnHelper {
    open: bool,
    search: String,
    /// Every action, not only the character's.
    show_all: bool,
    context: Option<Context>,
    /// The row unfolded (its action's record id).
    unfolded: Option<String>,
}

const WIDTH: f32 = 430.0;

impl TurnHelper {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Open it (`context`: shown first, e.g. combat on the battle map).
    pub fn show(&mut self, context: Option<Context>) {
        self.open = true;
        self.context = context;
        self.search.clear();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// The drawer, over the window's right side while it is open (it
    /// slides in and out). `score`: the Initiative Score now, if a pass
    /// is running (Interrupts it cannot pay are dimmed).
    pub fn ui(&mut self, ctx: &egui::Context, lang: &Language, ch: &Character, sheet: &Sheet, score: Option<i32>) -> Option<Ask> {
        let id = egui::Id::new("turn_helper");
        let t = ctx.animate_bool_with_time_and_easing(id, self.open, 0.2, egui::emath::easing::cubic_out);
        if t <= 0.0 {
            return None;
        }
        let ws = crate::theme::current(ctx).ws;
        let screen = ctx.content_rect();
        let top = screen.top() + 44.0;
        let x = screen.right() - WIDTH * t;
        let mut ask = None;
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
        egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, top)).show(ctx, |ui| {
            egui::Frame::new().fill(ws.raised).stroke(egui::Stroke::new(1.0_f32, ws.control)).corner_radius(egui::CornerRadius { nw: 10, sw: 10, ne: 0, se: 0 }).shadow(ui.visuals().window_shadow).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                ui.set_width(WIDTH - 28.0);
                ui.set_height(screen.height() - 44.0 - 28.0);
                ask = self.body(ui, lang, ch, sheet, score);
            });
        });
        ask
    }

    fn body(&mut self, ui: &mut egui::Ui, lang: &Language, ch: &Character, sheet: &Sheet, score: Option<i32>) -> Option<Ask> {
        let ws = crate::theme::ws(ui);
        let mut ask = None;
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} {}", icons::LIST_CHECKS, lang.tr("What can I do?"))).font(widgets::bold(16.0)).color(ws.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::icon_button(ui, icons::X, 16.0).on_hover_text(lang.tr("Close (Esc)")).clicked() {
                    self.open = false;
                }
            });
        });
        ui.label(RichText::new(lang.tr("In a pass: one Free Action, and two Simple Actions or one Complex Action. Interrupts cost Initiative.")).size(11.5).color(ws.muted));
        ui.add_space(6.0);
        dialog::search(ui, &mut self.search, &lang.tr("Search actions"), ui.available_width());
        ui.add_space(4.0);
        let can = actions::can(ch);
        let learned = actions::techniques(ch);
        let show_all = self.show_all;
        let mine = |a: &&BookAction| show_all || a.open_to(can, &learned);
        // The places, those with an action for the character.
        let places: Vec<Context> = Context::ALL.into_iter().filter(|c| book().iter().filter(mine).any(|a| a.context == *c)).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            if widgets::all_pill(ui, &lang.tr("All"), self.context.is_none()).clicked() {
                self.context = None;
            }
            for c in &places {
                let on = self.context == Some(*c);
                if widgets::toggle_pill(ui, on, &lang.tr(c.label())).clicked() {
                    self.context = if on { None } else { Some(*c) };
                }
            }
            ui.add_space(6.0);
            if widgets::toggle_pill(ui, self.show_all, &lang.tr("Show all")).on_hover_text(lang.tr("Also the actions this character cannot take (no magic, no deck, a technique not learned …)")).clicked() {
                self.show_all = !self.show_all;
            }
        });
        ui.add_space(4.0);
        let needle = self.search.trim().to_lowercase();
        let shown: Vec<&BookAction> = book()
            .iter()
            .filter(mine)
            .filter(|a| self.context.is_none_or(|c| a.context == c))
            .filter(|a| needle.is_empty() || a.name.to_lowercase().contains(&needle) || a.summary.to_lowercase().contains(&needle))
            .collect();
        egui::ScrollArea::vertical().id_salt("turn_helper_list").auto_shrink([false; 2]).show(ui, |ui| {
            if shown.is_empty() {
                widgets::empty_state(ui, icons::MAGNIFYING_GLASS, &lang.tr("No matches"), &lang.tr("Try another word, or Show all."));
            }
            for cost in Cost::ALL {
                let rows: Vec<&&BookAction> = shown.iter().filter(|a| a.cost == cost).collect();
                if rows.is_empty() {
                    continue;
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(widgets::overline(&lang.tr(&format!("{} actions", cost.label())), &ws));
                    ui.label(RichText::new(rows.len().to_string()).size(11.0).color(ws.muted));
                });
                for a in rows {
                    if let Some(x) = self.row(ui, lang, a, sheet, score) {
                        ask = Some(x);
                    }
                }
            }
        });
        ask
    }

    /// An action: its name, cost and one-line summary; Roll when the pool
    /// is known; a click unfolds its rule.
    fn row(&mut self, ui: &mut egui::Ui, lang: &Language, a: &BookAction, sheet: &Sheet, score: Option<i32>) -> Option<Ask> {
        let ws = crate::theme::ws(ui);
        let open = self.unfolded.as_deref() == Some(a.id.as_str());
        let short = a.initiative.zip(score).is_some_and(|(cost, s)| cost > s);
        let pool = a.pool(sheet);
        let mut ask = None;
        let mut toggle = false;
        let frame = egui::Frame::new().corner_radius(egui::CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(8, 5)).fill(if open { ws.well } else { egui::Color32::TRANSPARENT });
        let r = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let caret = if open { icons::CARET_DOWN } else { icons::CARET_RIGHT };
                ui.label(RichText::new(caret).size(11.0).color(ws.muted));
                let name = if a.variants > 1 { format!("{} ({})", a.name, a.variants) } else { a.name.clone() };
                let n = ui.add(egui::Label::new(RichText::new(name).font(widgets::bold(13.0)).color(if short { ws.muted } else { ws.text })).sense(egui::Sense::click()));
                toggle |= n.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
                if let Some(c) = a.initiative {
                    let tip = if a.cost == Cost::Interrupt { lang.tr("Taken out of turn, at the cost of Initiative") } else { lang.tr_fmt("A {0} Action that also costs Initiative", &[&lang.tr(a.cost.label())]) };
                    widgets::small_chip(ui, &lang.tr_fmt("−{0} Initiative", &[&c]), if short { ws.error } else { ws.warning }).on_hover_text(tip);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(p) = pool {
                        if widgets::button(ui, Some(icons::DICE_FIVE), &lang.tr_fmt("Roll {0}", &[&p]), Look::Secondary, 22.0).on_hover_text(a.test.split(" v. ").next().unwrap_or_default()).clicked() {
                            ask = Some(Ask { label: a.name.clone(), pool: p.max(0) as u32 });
                        }
                    }
                });
            });
            if !a.summary.is_empty() {
                // Two lines, then cut.
                let mut job = egui::text::LayoutJob::single_section(a.summary.clone(), egui::TextFormat { font_id: egui::FontId::proportional(11.5), color: ws.muted, ..Default::default() });
                job.wrap = egui::text::TextWrapping { max_width: ui.available_width(), max_rows: 2, break_anywhere: false, overflow_character: Some('…') };
                let s = ui.add(egui::Label::new(job).sense(egui::Sense::click()));
                toggle |= s.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
            }
        });
        // (The name and the summary unfold it; Roll stays a button.)
        let hover = r.response.hovered() || ui.rect_contains_pointer(r.response.rect);
        if hover && !open {
            ui.painter().rect_stroke(r.response.rect, egui::CornerRadius::same(6), egui::Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        }
        if short && hover {
            r.response.on_hover_text(lang.tr("Not enough Initiative left for it this turn"));
        }
        if toggle && ask.is_none() {
            self.unfolded = if open { None } else { Some(a.id.clone()) };
        }
        if open {
            egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 8, top: 0, bottom: 8 }).show(ui, |ui| {
                let key = knowledge::record_key("actions.xml", &a.id);
                match crate::knowledge_ui::get(&key) {
                    Some(f) => crate::rules_help::rule_body(ui, lang, &f, 12.0),
                    None => {
                        let at = a.source.as_ref().map(ToString::to_string).unwrap_or_default();
                        ui.label(RichText::new(lang.tr_fmt("{0}. Import your PDFs in the Knowledge base to read it here.", &[&at])).size(11.5).color(ws.muted));
                    }
                }
                if !a.test.is_empty() {
                    ui.label(RichText::new(format!("{}: {}", lang.tr("Test"), a.test)).size(11.0).color(ws.muted));
                }
            });
        }
        ask
    }
}
