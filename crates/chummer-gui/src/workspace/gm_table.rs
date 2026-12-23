//! The campaign's front page: the party at a glance, with the pools a GM
//! rolls behind the screen, the GM's award, and what changed last.

use std::rc::Rc;

use chummer_core::campaign::MemberId;
use chummer_core::chat_command::Ready;
use chummer_core::lang::Language;
use chummer_core::roll_targets::{self, How, RollTarget};
use eframe::egui::{self, RichText};

use super::workspace::{day_and_time, Env};
use super::{command, doc_ref, drawer::GmPage, Action, GmScreen, RosterGroup};
use crate::theme::{self, WsPalette};
use crate::workspace::icons;
use crate::workspace::widgets::{self, Look};

/// The pools of the party's table: the key, and the caption over them.
const POOLS: [(&str, &str); 7] = [
    ("skill:Perception", "Perception"),
    ("test:judge", "Judge"),
    ("test:defense", "Defense"),
    ("test:soak", "Soak"),
    ("test:composure", "Composure"),
    ("test:surprise", "Surprise"),
    ("test:memory", "Memory"),
];
/// The columns before them: who, damage, Edge.
const LEAD: usize = 3;
const POOL_W: f32 = 76.0;
const ROW_H: f32 = 44.0;
/// The damage column without its bars.
const TRACK_TEXT: f32 = 58.0;
/// How many of the last changes show.
const LATEST: usize = 8;

/// A player character in the party's table.
struct Hero {
    id: MemberId,
    name: String,
    player: String,
    error: Option<String>,
    physical: Option<(i32, i32)>,
    stun: Option<(i32, i32)>,
    edge: (i32, i32),
    /// In Career Mode (it takes awards).
    career: bool,
    /// As in [`POOLS`]; none while the character is not loaded.
    pools: Vec<RollTarget>,
}

impl GmScreen {
    fn heroes(&self, env: &Env) -> Vec<Hero> {
        let rows = self.roster_rows(env.views).into_iter().find(|(g, _)| *g == RosterGroup::Players).map(|(_, r)| r).unwrap_or_default();
        rows.into_iter()
            .map(|r| {
                let targets: Option<Rc<Vec<RollTarget>>> = self.targets_of(r.id, &r.name, env.views);
                Hero {
                    id: r.id,
                    career: doc_ref(&self.live, env.views, r.id).is_some_and(|d| d.created),
                    player: r.who,
                    error: r.error,
                    physical: r.physical,
                    stun: r.stun,
                    edge: self.edge_left(r.id, env.views),
                    pools: targets.map(|t| POOLS.iter().map(|(key, label)| roll_targets::find_any(&t, key, label)).collect()).unwrap_or_default(),
                    name: r.name,
                }
            })
            .collect()
    }

    /// The page of the Table tab.
    pub(super) fn ws_table(&mut self, ui: &mut egui::Ui, env: &mut Env) -> Option<Action> {
        let ws = theme::ws(ui);
        let lang = env.lang;
        let heroes = self.heroes(env);
        let mut action = None;
        if heroes.is_empty() {
            widgets::empty_state(ui, icons::USERS_THREE, &lang.tr("No player characters yet"), &lang.tr("Add characters with the + on the right and say who plays them, or invite the players on the Players page."));
            ui.add_space(8.0);
            if widgets::button(ui, Some(icons::USER_PLUS), &lang.tr("Players"), Look::Secondary, widgets::CONTROL_H).clicked() {
                self.page = GmPage::Players;
            }
        } else {
            let mut rolls: Vec<(usize, usize)> = Vec::new();
            widgets::heading(ui, &lang.tr("The party"), &lang.tr("Click a number to roll it where only you see it; a caption rolls it for everyone."), 13.0, |_| {});
            party(ui, &ws, lang, &heroes, &mut rolls, &mut action);
            for (h, p) in rolls {
                self.roll_hidden(&heroes[h], p, env);
            }
        }
        ui.add_space(20.0);
        // The award beside the last changes; one under the other when narrow.
        let gap = 24.0;
        let wide = ui.available_width() > 760.0;
        let w = if wide { widgets::even_widths(ui.available_width(), 2, gap) } else { vec![ui.available_width(); 2] };
        let layout = if wide { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
        ui.with_layout(layout, |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            if !heroes.is_empty() {
                ui.allocate_ui_with_layout(egui::vec2(w[0], 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(w[0]);
                    self.ws_award(ui, &heroes, env);
                    ui.add_space(if wide { 0.0 } else { 20.0 });
                });
            }
            ui.allocate_ui_with_layout(egui::vec2(w[1], 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(w[1]);
                self.ws_latest(ui, lang);
            });
        });
        action
    }

    /// Roll pool `p` for a hero, for the GM's eyes only.
    fn roll_hidden(&mut self, h: &Hero, p: usize, env: &mut Env) {
        let Some(t) = h.pools.get(p) else { return };
        let ready = Ready { label: t.label.clone(), pool: t.pool.max(0) as u32, limit: t.limit.map(|l| l.max(0) as u32), ..Default::default() };
        let order = command::Order { who: Some(h.name.clone()), key: t.key.clone(), ready };
        self.roll_order("GM", &order, true, Vec::new(), env.views);
    }

    /// Karma or nuyen for the party, or for some of it.
    fn ws_award(&mut self, ui: &mut egui::Ui, heroes: &[Hero], env: &mut Env) {
        let lang = env.lang;
        widgets::heading(ui, &lang.tr("Award"), &lang.tr("goes into each character's Karma & Nuyen"), 13.0, |_| {});
        ui.spacing_mut().item_spacing.y = 8.0;
        let can: Vec<&Hero> = heroes.iter().filter(|h| h.career).collect();
        if can.is_empty() {
            ui.label(RichText::new(lang.tr("Awards are for characters in Career Mode.")).size(12.0).color(theme::ws(ui).muted));
            return;
        }
        // Everyone, but those clicked away.
        let left = &mut self.award_not;
        left.retain(|id| can.iter().any(|h| h.id == *id));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for h in &can {
                let on = !left.contains(&h.id);
                if widgets::toggle_pill(ui, on, &h.name).clicked() {
                    if on {
                        left.push(h.id);
                    } else {
                        left.retain(|x| *x != h.id);
                    }
                }
            }
        });
        let to: Vec<MemberId> = can.iter().map(|h| h.id).filter(|id| !left.contains(id)).collect();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let names = lang.tr_all(["Karma", "Nuyen"]);
            if let Some(i) = widgets::segmented(ui, &[(names[0].as_str(), ""), (names[1].as_str(), "")], usize::from(!self.award.karma), widgets::CONTROL_H) {
                // (Five karma are not five nuyen.)
                if self.award.karma != (i == 0) {
                    self.award.karma = i == 0;
                    self.award.amount = if i == 0 { 5.0 } else { 5000.0 };
                }
            }
            let (step, max) = if self.award.karma { (1.0, 1000.0) } else { (100.0, 10_000_000.0) };
            widgets::qty_stepper(ui, "gm_award_amount", &mut self.award.amount, 0.0, max, step, 0, &lang.tr("Less"), &lang.tr("More"));
        });
        let w = ui.available_width();
        widgets::text_field(ui, &mut self.award.note, &lang.tr("Reason"), w);
        let mut give = None;
        ui.add_enabled_ui(self.award.amount > 0.0 && !to.is_empty(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let label = match to.as_slice() {
                    [one] => lang.tr_fmt("Give to {0}", &[&can.iter().find(|h| h.id == *one).map_or("", |h| h.name.as_str())]),
                    all => lang.tr_fmt("Give to {0} characters", &[&all.len()]),
                };
                if widgets::button(ui, Some(icons::GIFT), &label, Look::Primary, widgets::CONTROL_H).clicked() {
                    give = Some(true);
                }
                if widgets::button(ui, None, &lang.tr("Take"), Look::Secondary, widgets::CONTROL_H).clicked() {
                    give = Some(false);
                }
            });
        });
        if let Some(gain) = give {
            self.award_members(&to, gain, env.views, env.status);
        }
    }

    /// The last changes to the characters; all of them are on Activity.
    fn ws_latest(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let mut rows = self.feed_rows();
        rows.sort_by_key(|r| std::cmp::Reverse(r.at));
        let mut all = false;
        widgets::heading(ui, &lang.tr("Latest changes"), "", 13.0, |ui| {
            all = !rows.is_empty() && widgets::button(ui, Some(icons::ARROW_RIGHT), &lang.tr("All activity"), Look::Ghost, 22.0).clicked();
        });
        if all {
            self.page = GmPage::Activity;
        }
        if rows.is_empty() {
            ui.label(RichText::new(lang.tr("Changes to the campaign's characters show here.")).size(12.0).color(ws.muted));
            return;
        }
        widgets::table_frame(&ws).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (k, r) in rows.iter().take(LATEST).enumerate() {
                if k > 0 {
                    widgets::hline(ui, ws.divider);
                }
                let (day, clock) = day_and_time(r.at);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.add_space(10.0);
                    widgets::cell(ui, 40.0, 28.0, |ui| ui.label(widgets::mono(clock, 11.5, ws.muted)).on_hover_text(if day.is_empty() { lang.tr("Today") } else { day }));
                    let who = if r.who.is_empty() { "GM" } else { r.who.as_str() };
                    widgets::cell(ui, 100.0, 28.0, |ui| ui.add(egui::Label::new(RichText::new(who).font(widgets::bold(12.5)).color(ws.text)).truncate()));
                    let w = ui.available_width() - 10.0;
                    widgets::cell(ui, w, 28.0, |ui| ui.add(egui::Label::new(RichText::new(&r.text).size(12.5).color(if r.refused { ws.error } else { ws.text })).truncate()));
                });
            }
        });
    }
}

/// The party's table. `rolls` takes (hero, pool) for each number clicked.
fn party(ui: &mut egui::Ui, ws: &WsPalette, lang: &Language, heroes: &[Hero], rolls: &mut Vec<(usize, usize)>, action: &mut Option<Action>) {
    widgets::table_frame(ws).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut spec = vec![0.0, 118.0, 46.0];
        spec.extend([POOL_W; POOLS.len()]);
        // When there is no room the last pools go first,
        // then the bars (their numbers stay), then Edge.
        let give: Vec<(usize, f32)> = (0..POOLS.len()).rev().map(|i| (LEAD + i, 0.0)).chain([(1, TRACK_TEXT), (2, 0.0)]).collect();
        let widths = widgets::table_columns_room(ui, &spec, 110.0, &give);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = widgets::COL_GAP;
            ui.add_space(widgets::COL_GAP);
            for (caption, w) in ["Character", "Damage", "Edge"].iter().zip(&widths) {
                widgets::cell(ui, *w, 28.0, |ui| ui.label(widgets::overline(&lang.tr(caption), ws)));
            }
            for (p, (_, caption)) in POOLS.iter().enumerate().filter(|(p, _)| widths[LEAD + p] > 0.0) {
                widgets::cell(ui, widths[LEAD + p], 28.0, |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let name = lang.tr(caption);
                        let r = ui.add(egui::Label::new(widgets::overline(&name, ws)).sense(egui::Sense::click()));
                        if r.hovered() {
                            ui.painter().hline(r.rect.x_range(), r.rect.bottom() + 1.0, egui::Stroke::new(1.0_f32, ws.primary));
                        }
                        if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(lang.tr_fmt("Roll {0} for everyone; only you see it", &[&name])).clicked() {
                            rolls.extend((0..heroes.len()).filter(|h| !heroes[*h].pools.is_empty()).map(|h| (h, p)));
                        }
                    });
                });
            }
        });
        for (n, h) in heroes.iter().enumerate() {
            widgets::hline(ui, ws.divider);
            let open = widgets::table_row(ui, h.id, false, ROW_H, |ui| {
                widgets::cell(ui, widths[0], ROW_H, |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_space(6.0);
                        ui.add(egui::Label::new(RichText::new(&h.name).font(widgets::bold(13.0)).color(ws.text)).truncate());
                        ui.add(egui::Label::new(RichText::new(h.error.as_ref().unwrap_or(&h.player)).size(11.5).color(if h.error.is_some() { ws.error } else { ws.muted })).truncate());
                    });
                });
                widgets::cell(ui, widths[1], ROW_H, |ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(widths[1], 30.0), egui::Sense::hover());
                    for (k, (track, ink)) in [(h.physical, ws.physical), (h.stun, ws.stun)].into_iter().enumerate() {
                        let Some((filled, boxes)) = track else { continue };
                        let y = rect.top() + 8.0 + 15.0 * k as f32;
                        let bar = if widths[1] > TRACK_TEXT { 66.0 } else { 6.0 };
                        track_bar(ui, ws, egui::Rect::from_min_size(egui::pos2(rect.left(), y - 3.0), egui::vec2(bar, 6.0)), filled, boxes, ink);
                        ui.painter().text(egui::pos2(rect.left() + bar + 8.0, y), egui::Align2::LEFT_CENTER, format!("{filled}/{boxes}"), egui::FontId::monospace(11.5), if filled > 0 { ws.text } else { ws.muted });
                    }
                });
                widgets::cell(ui, widths[2], ROW_H, |ui| {
                    if h.edge.1 > 0 {
                        ui.label(widgets::mono(format!("{}/{}", h.edge.0, h.edge.1), 12.5, if h.edge.0 == 0 { ws.muted } else { ws.text }));
                    }
                });
                for (p, t) in h.pools.iter().enumerate().filter(|(p, _)| widths[LEAD + p] > 0.0) {
                    widgets::cell(ui, widths[LEAD + p], ROW_H, |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let tip = lang.tr_fmt("Roll {0} for {1}; only you see it", &[&lang.tr(&t.label), &h.name]);
                            let tip = match t.limit.filter(|_| t.how == How::Pool) {
                                Some(l) => format!("{tip}\n{}", lang.tr_fmt("Limit {0}", &[&l])),
                                None => tip,
                            };
                            if widgets::button(ui, None, &t.pool.to_string(), Look::Secondary, 24.0).on_hover_text(tip).clicked() {
                                rolls.push((n, p));
                            }
                        });
                    });
                }
            });
            if open.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *action = Some(Action::Open(h.id));
            }
        }
    });
}

/// A condition track as a bar of its boxes.
fn track_bar(ui: &egui::Ui, ws: &WsPalette, rect: egui::Rect, filled: i32, boxes: i32, ink: egui::Color32) {
    ui.painter().rect_filled(rect, 3.0, ws.control.gamma_multiply(0.45));
    if filled > 0 && boxes > 0 {
        let w = rect.width() * (filled as f32 / boxes as f32).clamp(0.0, 1.0);
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(w.max(3.0), rect.height())), 3.0, ink);
    }
}
