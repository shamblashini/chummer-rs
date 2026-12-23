//! Editing a lifestyle the character has (what `SelectLifestyle` and
//! `SelectLifestyleAdvanced` change when reopened): months, roommates,
//! percentage paid, bought area/comforts/security points, with the
//! monthly cost shown live. Blocks of the item details
//! (`workspace/inspector.rs`). Its qualities are rows under it, bought
//! from the catalog.

use chummer_core::command::Command;
use chummer_core::format;
use chummer_core::items::lifestyle::{self, Options};
use chummer_core::lang::Language;
use chummer_core::xml::Element;
use eframe::egui::{self, RichText};

use crate::doc::Doc;
use crate::pdf_ui::Status;
use crate::workspace::icons;
use crate::workspace::widgets::{self, Block, Tile};

const STYLES: &[&str] = &["Standard", "Advanced", "BoltHole", "Safehouse"];

/// A block of a lifestyle's details.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Style,
    Months,
    Roommates,
    Paid,
    /// Comforts, Neighborhood or Security of an advanced lifestyle:
    /// points can be bought.
    Point(Point),
    /// The three where nothing can be bought.
    Points,
    BonusLp,
    Cost,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Point {
    Comforts,
    Area,
    Security,
}

impl Point {
    const ALL: [Point; 3] = [Point::Comforts, Point::Area, Point::Security];
    fn label(self) -> &'static str {
        match self {
            Point::Comforts => "Comforts",
            Point::Area => "Neighborhood",
            Point::Security => "Security",
        }
    }
    /// The base, and how many points can be bought.
    fn range(self, l: &Element) -> (i32, i32) {
        let (area, comforts, security) = lifestyle::point_limits(l);
        let base = |f: &str| l.get_i32(f).unwrap_or(0);
        match self {
            Point::Comforts => (base("basecomforts"), comforts),
            Point::Area => (base("basearea"), area),
            Point::Security => (base("basesecurity"), security),
        }
    }
    fn of(self, o: &mut Options) -> &mut i32 {
        match self {
            Point::Comforts => &mut o.comforts,
            Point::Area => &mut o.area,
            Point::Security => &mut o.security,
        }
    }
}

/// A lifestyle's options while its details are drawn: the blocks change
/// `now`; [`finish`] takes it.
pub struct Draft {
    l: Element,
    before: Options,
    now: Options,
    pay_month: bool,
}

impl Draft {
    pub fn new(l: &Element) -> Draft {
        let before = Options::from_saved(l);
        Draft { l: l.clone(), now: before.clone(), before, pay_month: false }
    }
}

/// "Months" and "month" (or weeks, days), as the lifestyle is paid for.
fn units(l: &Element, lang: &Language) -> (String, String) {
    let (many, one) = lifestyle::units_of(Some(l));
    (lang.tr(many), lang.tr(one))
}

fn pay_label(ch: &Doc, l: &Element, lang: &Language) -> String {
    lang.tr_fmt("Pay one more ({0})", &[&format::nuyen(lifestyle::monthly_cost(ch, l))])
}

fn cost_tiles(ch: &Doc, l: &Element, lang: &Language) -> Vec<Tile> {
    let (_, per) = units(l, lang);
    [(lang.tr_fmt("Per {0}", &[&per]), lifestyle::monthly_cost(ch, l)), (lang.tr("In all"), lifestyle::total_cost(ch, l))].into_iter().map(|(head, v)| Tile { head, body: format::nuyen(v), value: true, ..Default::default() }).collect()
}

fn point_tiles(l: &Element, o: &Options, lang: &Language) -> Vec<Tile> {
    let why = if o.style == "Standard" { lang.tr("Only advanced lifestyles buy points") } else { lang.tr("At the base lifestyle's limit") };
    let mut bought = o.clone();
    Point::ALL
        .into_iter()
        .filter(|p| o.style == "Standard" || p.range(l).1 <= 0)
        .map(|p| Tile { head: lang.tr(p.label()), body: (p.range(l).0 + *p.of(&mut bought)).to_string(), value: true, tip: why.clone(), ..Default::default() })
        .collect()
}

/// Between a number and the check box beside it.
const BESIDE: f32 = 8.0;

/// The blocks of lifestyle `d` in its details, in at most `width`.
pub fn blocks(ui: &egui::Ui, ch: &Doc, d: &Draft, lang: &Language, width: f32) -> Vec<(Part, Block)> {
    let (l, o) = (&d.l, &d.now);
    let h = widgets::TILE_H;
    let step = |min: i32, max: i32, v: i32| widgets::stepper_width(ui, &min.to_string(), &max.to_string(), &v.to_string());
    // (Beside its number.)
    let check = |t: &str| BESIDE + widgets::check_box_width(ui, t);
    let note = |t: &str| widgets::text_width(ui, t, &widgets::font(widgets::Role::Caption));
    let block = |caption: String, size: egui::Vec2| Block { caption, size, ..Default::default() };
    let mut out = vec![(Part::Style, block(lang.tr("Type"), egui::vec2(120.0, h)))];
    let months = if ch.created {
        note(&o.months.to_string()) + if o.months > 1 { 40.0 } else { 12.0 } + widgets::button_width(ui, Some(icons::PLUS), &pay_label(ch, l, lang), 24.0)
    } else {
        step(1, 999, o.months)
    };
    out.push((Part::Months, block(units(l, lang).0, egui::vec2(months, h))));
    out.push((Part::Roommates, block(lang.tr("Roommates"), egui::vec2(step(0, 20, o.roommates) + check(&lang.tr("Split cost")), h))));
    let pct = widgets::stepper_width(ui, "0", "100", &o.percentage.to_string()) + 18.0;
    out.push((Part::Paid, block(lang.tr("Percentage paid"), egui::vec2(pct + check(&lang.tr("Trust Fund")), h))));
    let fixed = point_tiles(l, o, lang);
    if !fixed.is_empty() {
        out.push((Part::Points, block(lang.tr("Level"), widgets::tiles_size(ui, &fixed, width))));
    }
    if o.style != "Standard" {
        for p in Point::ALL {
            let (base, max) = p.range(l);
            if max > 0 {
                let v = *p.of(&mut o.clone());
                out.push((Part::Point(p), block(lang.tr(p.label()), egui::vec2(step(0, max, v).max(note(&point_note(lang, base, max))), h))));
            }
        }
    }
    if l.get_bool("allowbonuslp").unwrap_or(false) {
        out.push((Part::BonusLp, block(lang.tr("Bonus LP"), egui::vec2(step(0, 20, o.bonus_lp), h))));
    }
    out.push((Part::Cost, block(lang.tr("Cost"), widgets::tiles_size(ui, &cost_tiles(ch, l, lang), width))));
    out
}

fn point_note(lang: &Language, base: i32, max: i32) -> String {
    lang.tr_fmt("base {0}, up to +{1}", &[&base, &max])
}

/// Draw a block of [`blocks`]: its changes go into the draft.
pub fn part_ui(ui: &mut egui::Ui, part: Part, ch: &Doc, d: &mut Draft, lang: &Language) {
    let ws = crate::theme::ws(ui);
    let l = d.l.clone();
    let o = &mut d.now;
    let guid = l.get("guid");
    match part {
        Part::Style => {
            let now = lang.tr(&o.style);
            widgets::dropdown(ui, ("lifestyle_type", &guid), None, "", &now, None, "", egui::vec2(ui.max_rect().width(), 24.0), |ui| {
                for s in STYLES {
                    if widgets::menu_entry(ui, o.style == *s, None, &lang.tr(s), "", true) {
                        o.style = (*s).to_owned();
                    }
                }
            });
        }
        Part::Months if ch.created => {
            // Career: more months are paid for one at a time.
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.label(widgets::mono(o.months.to_string(), 12.5, ws.text));
                let can = ch.nuyen + 1e-9 >= lifestyle::monthly_cost(ch, &l);
                if ui.add_enabled_ui(can, |ui| widgets::button(ui, Some(icons::PLUS), &pay_label(ch, &l, lang), widgets::Look::Secondary, 24.0)).inner.clicked() {
                    d.pay_month = true;
                }
                // (Last, and only when there is one to take off.)
                if o.months > 1 && widgets::icon_button(ui, icons::MINUS, 24.0).on_hover_text(lang.tr("Take a month off (no refund)")).clicked() {
                    o.months -= 1;
                }
            });
        }
        Part::Months => {
            count(ui, "months", &mut o.months, 1, 999, &units(&l, lang).0, lang);
        }
        Part::Roommates => {
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                ui.spacing_mut().item_spacing.x = BESIDE;
                ui.add_enabled_ui(!o.trust_fund, |ui| count(ui, "roommates", &mut o.roommates, 0, 20, &lang.tr("Roommates"), lang));
                widgets::check(ui, &mut o.split_cost_with_roommates, &lang.tr("Split cost")).on_hover_text(lang.tr("Split cost with roommates"));
            });
        }
        Part::Paid => {
            ui.horizontal(|ui| {
                ui.set_height(24.0);
                let what = lang.tr("Percentage paid");
                widgets::qty_stepper(ui, ("lifestyle", "percentage"), &mut o.percentage, 0.0, 100.0, 1.0, 2, &lang.tr_fmt("Lower {0}", &[&what]), &lang.tr_fmt("Raise {0}", &[&what]));
                ui.label(RichText::new("%").size(12.5).color(ws.muted));
                ui.add_space(BESIDE - ui.spacing().item_spacing.x);
                widgets::check(ui, &mut o.trust_fund, &lang.tr("Trust Fund"));
            });
        }
        Part::Point(p) => {
            let (base, max) = p.range(&l);
            count(ui, p.label(), p.of(o), 0, max, &lang.tr(p.label()), lang);
            widgets::under_note(ui, &point_note(lang, base, max));
        }
        Part::Points => {
            widgets::tiles(ui, ("lifestyle_points", &guid), &point_tiles(&l, o, lang));
        }
        Part::BonusLp => {
            ui.add_enabled_ui(o.style != "Standard", |ui| count(ui, "bonus_lp", &mut o.bonus_lp, 0, 20, &lang.tr("Bonus LP"), lang));
        }
        Part::Cost => {
            widgets::tiles(ui, ("lifestyle_cost", &guid), &cost_tiles(ch, &l, lang));
        }
    }
}

/// Take what the blocks changed. Returns true if the character changed.
pub fn finish(ch: &mut Doc, d: Draft, status: &mut Status) -> bool {
    let Draft { l, before, now: mut o, pay_month } = d;
    let guid = l.get("guid");
    let mut changed = false;
    if pay_month {
        if let Some(r) = ch.run(Command::PayLifestyleMonth { guid: guid.clone() }, status) {
            o.months += 1;
            *status = r.message.map(|m| (m, false));
            changed = true;
        }
    }
    if !same(&o, &before) {
        changed |= ch.set(Command::UpdateLifestyle { guid, options: o });
    }
    changed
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
