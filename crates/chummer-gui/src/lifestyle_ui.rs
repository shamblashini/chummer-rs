//! Editing a lifestyle the character has (what `SelectLifestyle` and
//! `SelectLifestyleAdvanced` change when reopened): months, roommates,
//! percentage paid, bought area/comforts/security points, and lifestyle
//! qualities, with the monthly cost shown live.

use chummer_core::character::Character;
use chummer_core::command::Command;
use chummer_core::data::Record;
use chummer_core::format;
use chummer_core::items::lifestyle::{self, Options};
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

use crate::magic_ui::{Ctx, Pick, Picker};
use crate::doc::Doc;
use crate::pdf_ui::Status;
use crate::workspace::{icons, widgets};

const STYLES: &[&str] = &["Standard", "Advanced", "BoltHole", "Safehouse"];

#[derive(Default)]
pub struct LifestyleEditor {
    /// Guid of the lifestyle being edited.
    selected: Option<String>,
    /// Quality picker for (lifestyle guid).
    picker: Option<(String, Picker)>,
    free_quality: bool,
}

impl LifestyleEditor {
    /// Returns true if the character changed.
    pub fn ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, cx: &Ctx<'_>, status: &mut Status) -> bool {
        let lifestyles: Vec<Element> = ch.items("lifestyles", "lifestyle").into_iter().cloned().collect();
        if lifestyles.is_empty() {
            return false;
        }
        if !self.selected.as_ref().is_some_and(|g| lifestyles.iter().any(|l| &l.get("guid") == g)) {
            self.selected = Some(lifestyles[0].get("guid"));
        }
        let guid = self.selected.clone().unwrap_or_default();
        let Some(l) = lifestyles.iter().find(|l| l.get("guid") == guid) else { return false };
        let mut changed = false;
        {
            let ws = crate::theme::ws(ui);
            ui.horizontal(|ui| {
                ui.label(RichText::new(cx.lang.tr("Edit lifestyle")).font(crate::workspace::widgets::bold(13.0)).color(ws.text));
                if lifestyles.len() == 1 {
                    ui.label(RichText::new(l.get("name")).size(12.0).color(ws.muted));
                }
            });
            ui.add_space(2.0);
            if lifestyles.len() > 1 {
                crate::combo::Combo::from_id_salt("lifestyle_pick").selected_text(l.get("name")).width(260.0).show_ui(ui, |ui| {
                    for x in &lifestyles {
                        let g = x.get("guid");
                        if crate::combo::selectable_label(ui, g == guid, x.get("name")).clicked() {
                            self.selected = Some(g);
                        }
                    }
                });
            }
            changed |= self.options_ui(ui, ch, l, cx.lang, status);
            ui.add_space(6.0);
            changed |= self.qualities_ui(ui, ch, cx, l, status);
        }
        changed
    }

    fn options_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, l: &Element, lang: &Language, status: &mut Status) -> bool {
        let guid = l.get("guid");
        let before = Options::from_saved(l);
        let mut o = before.clone();
        let (max_area, max_comforts, max_security) = lifestyle::point_limits(l);
        let advanced = o.style != "Standard";
        let mut pay_month = false;
        egui::Grid::new(("lifestyle_opts", &guid)).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            let muted = crate::theme::ws(ui).muted;
            let label = |ui: &mut egui::Ui, t: String| ui.label(RichText::new(t).size(12.0).color(muted));
            label(ui, lang.tr("Name"));
            crate::workspace::widgets::text_field(ui, &mut o.name, "", 260.0);
            ui.end_row();
            label(ui, lang.tr("Base lifestyle"));
            ui.label(l.get("baselifestyle"));
            ui.end_row();
            label(ui, lang.tr("Type"));
            crate::combo::Combo::from_id_salt(("lifestyle_type", &guid)).selected_text(lang.tr(&o.style)).show_ui(ui, |ui| {
                for s in STYLES {
                    crate::combo::selectable_value(ui, &mut o.style, (*s).to_owned(), lang.tr(s));
                }
            });
            ui.end_row();
            let (unit, per) = match l.get("increment").as_str() {
                "Day" => (lang.tr("Days"), lang.tr("day")),
                "Week" => (lang.tr("Weeks"), lang.tr("week")),
                _ => (lang.tr("Months"), lang.tr("month")),
            };
            label(ui, unit.clone());
            ui.horizontal(|ui| {
                if ch.created {
                    // Career: more months are paid for one at a time.
                    let fewer = {
                        ui.label(crate::workspace::widgets::mono(o.months.to_string(), 12.5, crate::theme::ws(ui).text));
                        ui.add_enabled_ui(o.months > 1, |ui| crate::workspace::widgets::icon_button(ui, crate::workspace::icons::MINUS, 22.0)).inner
                    };
                    if fewer.on_hover_text(lang.tr("No refund")).clicked() && o.months > 1 {
                        o.months -= 1;
                    }
                    let cost = lifestyle::monthly_cost(ch, l);
                    let label = lang.tr_fmt("Pay one more ({0})", &[&format::nuyen(cost)]);
                    if ui.add_enabled_ui(ch.nuyen + 1e-9 >= cost, |ui| widgets::button(ui, Some(icons::PLUS), &label, widgets::Look::Secondary, 22.0)).inner.clicked() {
                        pay_month = true;
                    }
                } else {
                    count(ui, "months", &mut o.months, 1, 999, &unit, lang);
                }
            });
            ui.end_row();
            label(ui, lang.tr("Roommates"));
            ui.add_enabled_ui(!o.trust_fund, |ui| count(ui, "roommates", &mut o.roommates, 0, 20, &lang.tr("Roommates"), lang));
            ui.end_row();
            label(ui, lang.tr("Percentage paid"));
            ui.horizontal(|ui| {
                let what = lang.tr("Percentage paid");
                widgets::qty_stepper(ui, ("lifestyle", "percentage"), &mut o.percentage, 0.0, 100.0, 1.0, 2, &lang.tr_fmt("Lower {0}", &[&what]), &lang.tr_fmt("Raise {0}", &[&what]));
                ui.label("%");
            });
            ui.end_row();
            ui.label("");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                crate::workspace::widgets::check(ui, &mut o.split_cost_with_roommates, &lang.tr("Split cost with roommates"));
                crate::workspace::widgets::check(ui, &mut o.trust_fund, &lang.tr("Trust Fund"));
            });
            ui.end_row();
            for (label, v, max, base) in [
                (lang.tr("Comforts"), &mut o.comforts, max_comforts, l.get_i32("basecomforts").unwrap_or(0)),
                (lang.tr("Neighborhood"), &mut o.area, max_area, l.get_i32("basearea").unwrap_or(0)),
                (lang.tr("Security"), &mut o.security, max_security, l.get_i32("basesecurity").unwrap_or(0)),
            ] {
                ui.label(RichText::new(&label).size(12.0).color(muted));
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(advanced && max > 0, |ui| count(ui, &label, v, 0, max, &label, lang)).response.on_disabled_hover_text(if advanced { lang.tr("At the base lifestyle's limit") } else { lang.tr("Only advanced lifestyles buy points") });
                    ui.weak(lang.tr_fmt("base {0}, up to +{1}", &[&base, &max]));
                });
                ui.end_row();
            }
            if l.get_bool("allowbonuslp").unwrap_or(false) {
                ui.label(RichText::new(lang.tr("Bonus LP")).size(12.0).color(muted));
                ui.add_enabled_ui(advanced, |ui| count(ui, "bonus_lp", &mut o.bonus_lp, 0, 20, &lang.tr("Bonus LP"), lang));
                ui.end_row();
            }
            ui.label(RichText::new(lang.tr("Cost")).size(12.0).color(muted));
            let monthly = lifestyle::monthly_cost(ch, l);
            ui.strong(lang.tr_fmt("{0} per {1} · {2} total", &[&format::nuyen(monthly), &per, &format::nuyen(lifestyle::total_cost(ch, l))]));
            ui.end_row();
        });
        let mut changed = false;
        if pay_month {
            if let Some(r) = ch.run(Command::PayLifestyleMonth { guid: guid.clone() }, status) {
                o.months += 1;
                *status = r.message.map(|m| (m, false));
                changed = true;
            }
        }
        if !same(&o, &before) {
            changed |= ch.set(Command::UpdateLifestyle { guid: guid.clone(), options: o });
        }
        changed
    }

    fn qualities_ui(&mut self, ui: &mut egui::Ui, ch: &mut Doc, cx: &Ctx<'_>, l: &Element, status: &mut Status) -> bool {
        let guid = l.get("guid");
        let mut changed = false;
        let lang = cx.lang;
        let quals: Vec<Element> = l.child("lifestylequalities").map(|q| q.children_named("lifestylequality").cloned().collect()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.strong(format!("{} ({})", lang.tr("Lifestyle qualities"), quals.len()));
            // Free is a part of the button, for the next quality only.
            let mut parts = [widgets::InbuiltSwitch { on: &mut self.free_quality, glyph: icons::GIFT, tip: lang.tr("Free: the next quality costs nothing"), usable: true }];
            if widgets::split_button(ui, icons::PLUS, &lang.tr("Add Quality…"), true, &mut parts, 24.0).clicked() {
                self.picker = Some((guid.clone(), Picker::new(lang.tr("Add lifestyle quality"), "lifestyles.xml", "qualities", "quality", cx.books())));
            }
        });
        if !quals.is_empty() {
            egui::Grid::new(("lifestyle_quals", &guid)).striped(true).num_columns(5).spacing([14.0, 3.0]).show(ui, |ui| {
                for h in lang.tr_all(["Quality", "Category", "LP", "Cost", ""]) {
                    ui.strong(h);
                }
                ui.end_row();
                for q in &quals {
                    let extra = q.get("extra");
                    ui.label(if extra.is_empty() { q.get("name") } else { format!("{} ({extra})", q.get("name")) });
                    ui.label(q.get("category"));
                    ui.label(q.get("lp"));
                    let builtin = q.get("lifestylequalitysource") == "BuiltIn";
                    let free = builtin || q.get_bool("free").unwrap_or(false);
                    let mult = q.get_f64("multiplier").unwrap_or(0.0);
                    let cost = if free {
                        lang.tr("free")
                    } else if mult != 0.0 {
                        format!("{mult:+}%")
                    } else {
                        q.get("cost")
                    };
                    ui.label(cost);
                    if builtin {
                        ui.weak(lang.tr("built in"));
                    } else if widgets::icon_button(ui, icons::TRASH, 22.0).on_hover_text(lang.tr("Remove")).clicked() {
                        changed |= ch.set(Command::RemoveLifestyleQuality { lifestyle: guid.clone(), quality: q.get("guid") });
                    }
                    ui.end_row();
                }
            });
        }
        if let Some((lguid, picker)) = self.picker.as_mut() {
            let store = cx.store;
            let chr: &Character = ch;
            let base = l.get("baselifestyle");
            let choices = |r: Record<'_>| lifestyle::quality_choices(chr, store, r);
            let note = |r: Record<'_>| {
                let mut parts = Vec::new();
                if !r.get("lp").is_empty() {
                    parts.push(format!("{} LP", r.get("lp")));
                }
                if !r.get("multiplier").is_empty() {
                    parts.push(format!("{}%", r.get("multiplier")));
                } else if !r.get("cost").is_empty() {
                    parts.push(format!("{}¥", r.get("cost")));
                }
                if r.get("allowed").split(',').any(|a| a == base) {
                    parts.push(lang.tr("free here"));
                }
                parts.join(" · ")
            };
            match picker.show(ui.ctx(), store, lang, None, &choices, &note) {
                Pick::None => {}
                Pick::Cancel => self.picker = None,
                Pick::Done(name, answer) => {
                    let cmd = Command::AddLifestyleQuality { lifestyle: lguid.clone(), quality: name.clone(), answer, free: self.free_quality };
                    if ch.run(cmd, status).is_some() {
                        *status = Some((format!("Added {name}"), false));
                        changed = true;
                    }
                    self.free_quality = false;
                    self.picker = None;
                }
            }
        }
        changed
    }
}

/// Options compare (no `PartialEq` on the core type).
fn same(a: &Options, b: &Options) -> bool {
    a.name == b.name
        && a.months == b.months
        && a.roommates == b.roommates
        && a.percentage == b.percentage
        && a.area == b.area
        && a.comforts == b.comforts
        && a.security == b.security
        && a.bonus_lp == b.bonus_lp
        && a.trust_fund == b.trust_fund
        && a.split_cost_with_roommates == b.split_cost_with_roommates
        && a.style == b.style
}


/// A whole number: a stepper.
fn count(ui: &mut egui::Ui, id: &str, v: &mut i32, min: i32, max: i32, what: &str, lang: &Language) -> egui::Response {
    crate::workspace::widgets::num_stepper(ui, ("lifestyle", id), v, min, max, &lang.tr_fmt("Lower {0}", &[&what]), &lang.tr_fmt("Raise {0}", &[&what]))
}
