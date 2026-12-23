//! The Workspace item pages' inventory: the section's items as a
//! [`table`](crate::workspace::table) with the page's columns (ware:
//! rating, grade, essence, capacity, wireless, availability, cost,
//! source; weapons: pool, damage, AP, accuracy, mode, RC, ammunition,
//! equipped, wireless, cost; …), group rows with subtotals, and the
//! row actions. Every edit is the same `Command` as in the inspector
//! (`ws_inspector`); removing asks first (the view's `confirm_remove`),
//! career mode sells.
//!
//! The rows are built once per revision of the character (and sort,
//! language and mode) and kept in a [`Memo`](crate::memo::Memo).
//!
//! A child module of `view` (declared there with `#[path]`).

use std::collections::HashSet;
use std::sync::Arc;

use chummer_core::command::Command;
use chummer_core::format;
use chummer_core::items::{edit, place};
use chummer_core::lang::Language;
use chummer_core::play::ammo;
use chummer_core::sections::Section as Sec;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use chummer_core::tree::{Entry, ItemNode, Label, Node};
use chummer_core::xml::Element;
use eframe::egui;

use super::ws_items::Page;
use super::{display_name, CharacterView};
use crate::pdf_ui::{self, Status};
use crate::workspace::icons;
use crate::workspace::table::{self, Action, Cell, Col, Edit, Event, Kind, Row, RowData, States, Tag, Tone};

/// The Drugs page's items (no tree section of their own).
pub const DRUGS: Sec = Sec { label: "Drugs", container: "drugs", item: "drug", columns: &[], child_containers: &[], data_file: "drugs.xml" };

/// What the rows are built for (besides the revision): container,
/// language, sort, career mode, grouping.
pub type RowsKey = (&'static str, String, Option<(String, bool)>, bool, u8);

/// The inventory's columns for a section's container.
pub fn columns(container: &str, career: bool, lang: &Language) -> Vec<Col> {
    let t = |s: &str| lang.tr(s);
    let actions = Col::actions(74.0);
    let rating = Col::new("rating", t("Rating")).px(64.0).center().mono().prio(70).fold();
    let avail = Col::new("avail", t("Avail")).px(42.0).num().prio(30);
    let cost = Col::new("cost", t("Cost")).px(80.0).num().prio(90).sum();
    let source = Col::new("source", t("Source")).px(56.0).prio(34);
    let wireless = Col::new("wireless", t("Wireless")).px(22.0).icon(icons::WIFI_HIGH).prio(20).unsorted();
    let equipped = Col::new("equipped", t("Equipped")).px(22.0).icon(icons::CHECK_SQUARE).prio(20).unsorted();
    let mut v = vec![Col::name(t("Name"))];
    match container {
        "cyberwares" => v.extend([
            rating,
            Col::new("grade", t("Grade")).px(48.0).prio(50).fold(),
            Col::new("ess", t("Ess")).px(46.0).num().prio(80).sum(),
            Col::new("cap", t("Cap")).px(50.0).num().prio(40),
            wireless,
            avail,
            cost,
            source,
        ]),
        // Cap: how full a bag is; Equipped: with you (loadouts).
        "gears" => v.extend([rating, Col::new("qty", t("Qty")).px(52.0).num().prio(60), Col::new("cap", t("Cap")).px(54.0).num().prio(38), equipped, wireless, avail, cost, source]),
        "armors" => v.extend([
            Col::new("armor", t("Armor")).px(44.0).num().prio(75),
            rating,
            Col::new("cap", t("Cap")).px(50.0).num().prio(40),
            equipped,
            wireless,
            avail,
            cost,
            source,
        ]),
        "weapons" => v.extend([
            Col::new("pool", t("Pool")).px(40.0).num().prio(85),
            Col::new("dv", t("DV")).px(52.0).num().prio(75),
            Col::new("ap", t("AP")).px(30.0).num().prio(65),
            Col::new("acc", t("Acc")).px(44.0).num().prio(60),
            Col::new("mode", t("Mode")).px(60.0).prio(35),
            Col::new("rc", t("RC")).px(28.0).num().prio(33),
            Col::new("ammo", t("Ammo")).px(if career { 110.0 } else { 60.0 }).mono().prio(31).unsorted(),
            equipped,
            wireless,
            // Creation's limit and legality decide it.
            avail,
            cost.px(64.0),
            Col::new("ranges", t("Ranges")).px(130.0).mono().prio(8).unsorted(),
            source,
        ]),
        "vehicles" => v.extend([
            // Mods, sensors and other gear in a vehicle have ratings.
            rating,
            Col::new("handling", t("Handling")).px(64.0).num().prio(60),
            Col::new("speed", t("Speed")).px(56.0).num().prio(55),
            Col::new("accel", t("Accel")).px(48.0).num().prio(50),
            Col::new("body", t("Body")).px(40.0).num().prio(45),
            Col::new("armor", t("Armor")).px(44.0).num().prio(47),
            Col::new("pilot", t("Pilot")).px(40.0).num().prio(42),
            Col::new("sensor", t("Sensor")).px(48.0).num().prio(40),
            Col::new("seats", t("Seats")).px(40.0).num().prio(36),
            Col::new("cap", t("Mod slots")).px(64.0).num().prio(38),
            avail,
            cost,
            source,
        ]),
        "lifestyles" => v.extend([
            Col::new("lifestyle", t("Lifestyle")).px(110.0).prio(60),
            Col::new("months", t("Months")).px(56.0).num().prio(70),
            Col::new("roommates", t("Roommates")).px(76.0).num().prio(30),
            cost,
            source,
        ]),
        "drugs" => v.extend([Col::new("grade", t("Grade")).px(90.0).prio(50), Col::new("qty", t("Qty")).px(52.0).num().prio(60), avail, cost, source]),
        _ => {}
    }
    v.push(actions);
    v
}

/// The icon of a kind of item.
pub fn kind_icon(tag: &str) -> &'static str {
    match tag {
        "cyberware" => icons::CPU,
        "bioware" => icons::DNA,
        "armor" => icons::T_SHIRT,
        "armormod" | "accessory" | "mod" => icons::WRENCH,
        "weapon" => icons::CROSSHAIR,
        "vehicle" => icons::CAR,
        "lifestyle" => icons::HOUSE_LINE,
        "lifestylequality" => icons::ARMCHAIR,
        "drug" => icons::PILL,
        "weaponmount" => icons::CROSSHAIR,
        _ => icons::PACKAGE,
    }
}

/// Whether career mode sells items of this kind (a lifestyle and its
/// qualities are paid by the month, and only stop).
pub fn sells(tag: &str) -> bool {
    !matches!(tag, "lifestyle" | "lifestylequality")
}

/// "Alphaware" → "Alpha" (the table's grade column).
pub fn grade_short(g: &str) -> String {
    match g {
        "" | "None" => String::new(),
        "Standard" => "Std".into(),
        g => g.strip_suffix("ware").filter(|s| !s.is_empty()).map(|s| s.trim_end_matches(' ').to_owned()).unwrap_or_else(|| g.to_owned()),
    }
}

/// A number from a cell text ("6,000¥", "+2", "−1").
fn num_of(text: &str) -> Option<f64> {
    let t: String = text.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '−' | '+')).map(|c| if c == '−' { '-' } else { c }).collect();
    t.parse().ok()
}

/// "+10", "−10".
fn num_signed(v: f64) -> String {
    let n = chummer_core::improvement::fmt_num(v.abs());
    if v < 0.0 { format!("−{n}") } else { format!("+{n}") }
}

/// "Move to …" menu entries: (location guid, label).
type Moves = Vec<(String, String)>;

/// What the row building needs from the view, borrowed once.
struct Ctx<'a> {
    v: &'a CharacterView,
    sec: &'a Sec,
    cols: &'a [Col],
    lang: &'a Language,
    marks: std::collections::HashMap<String, (String, bool)>,
    career: bool,
    /// What each piece of a top-level ware adds to its cost
    /// (`cyberware::cost_shares`): children are priced at the ware's
    /// grade and limb, so their own totals do not add up.
    shares: std::cell::RefCell<std::collections::HashMap<String, f64>>,
    /// The "Move to …" entries of a kind of top-level item, by element
    /// name: (location guid, label), "No location" first. The same for
    /// every row of the kind.
    moves: std::cell::RefCell<std::collections::HashMap<String, Arc<Moves>>>,
    /// The character with what was added for free at its list price
    /// (`edit::at_list_prices`), when anything was: what things are worth.
    list: Option<chummer_core::character::Character>,
    /// [`Ctx::shares`] at list prices.
    list_shares: std::cell::RefCell<std::collections::HashMap<String, f64>>,
}

impl CharacterView {
    /// The rows of a section's inventory, from the memo when nothing
    /// changed.
    pub(super) fn ws_inventory_rows(&self, sec: &Sec, cols: &[Col], lang: &Language, sort: Option<(String, bool)>, group: table::GroupBy) -> Arc<Vec<Row>> {
        let key: RowsKey = (sec.container, lang.code.clone(), sort.clone(), self.doc.created, group as u8);
        self.ws_gear.rows.get(self.doc.revision(), key, || {
            let _s = crate::trace::span("inventory rows");
            // Every row looks its item up by guid (cost, rating range,
            // included): from an index, not a search each (quadratic).
            chummer_core::items::edit::with_index(&self.doc, || {
            let cx = Ctx { v: self, sec, cols, lang, marks: self.item_marks(lang), career: self.doc.created, shares: Default::default(), moves: Default::default(), list: chummer_core::items::edit::at_list_prices(&self.doc, &self.store), list_shares: Default::default() };
            let rows = if sec.container == "drugs" {
                self.doc.items("drugs", "drug").iter().map(|d| cx.item(d, d.get("guid"), true, &[])).collect()
            } else {
                let tree = chummer_core::tree::section_tree(&self.doc.doc, sec);
                let rows = tree.iter().map(|n| cx.node(n)).collect::<Vec<Row>>();
                // Chummer's "Selected Gear" (what is in no location) is no
                // group of its own: its items at the top, above the
                // locations.
                let loose = format!("{}/Selected ", sec.container);
                rows.into_iter().flat_map(|r| if r.value.kind == table::Kind::Group && r.key.starts_with(&loose) { r.children } else { vec![r] }).collect()
            };
            let mut rows = table::regroup(rows, group, sec.container, &lang.tr("Other"), |n| items_note(lang, n));
            if let Some((k, asc)) = &sort {
                if let Some(i) = cols.iter().position(|c| c.key == k) {
                    table::sort_tree(&mut rows, i, *asc);
                }
            }
            Arc::new(rows)
            })
        })
    }
}

impl Ctx<'_> {
    fn node(&self, n: &ItemNode) -> Row {
        match &n.value {
            Entry::Group(label) => {
                let name = match label {
                    Label::Ui(s) => self.lang.tr(s),
                    Label::Text(s) => s.clone(),
                    Label::Grade(g) => format!("{} {g}", self.lang.tr("Grade")),
                };
                let items = n.children.iter().filter(|c| matches!(c.value, Entry::Item { .. })).count();
                let is_loc = n.key.contains("/loc/");
                let icon = if is_loc {
                    Some(icons::MAP_PIN)
                } else {
                    match label {
                        Label::Ui("Cyberware") | Label::Ui("Unequipped Modular Cyberware") => Some(icons::CPU),
                        Label::Ui("Bioware") | Label::Ui("Unequipped Modular Bioware") => Some(icons::DNA),
                        _ => None,
                    }
                };
                let top_group = !n.key.contains("/modcat/") && !n.key.ends_with("/weaponmounts") && n.key.starts_with(self.sec.container);
                let add_into = top_group.then(|| self.lang.tr_fmt("Add into {0}", &[&name]));
                let mut row = Node::new(
                    n.key.clone(),
                    RowData {
                        kind: Kind::Group,
                        name: name.clone(),
                        icon,
                        note: items_note(self.lang, items),
                        add_into,
                        cells: vec![Cell::default(); self.cols.len() - 1],
                        ..Default::default()
                    },
                );
                // A Rigger 5 mod category of a vehicle: its used/total in
                // the Mod slots column.
                if let (Some(cat), Some(ci)) = (n.key.rsplit_once("/modcat/").map(|(_, c)| c), self.cols.iter().position(|c| c.key == "cap")) {
                    let vehicle = n.children.iter().find_map(|c| match c.value {
                        Entry::Item { el, .. } => edit::parent(&self.v.doc, &el.get("guid")).filter(|p| p.name == "vehicle"),
                        _ => None,
                    });
                    if let Some(chummer_core::items::vehicle::Room::Categories(cats)) = vehicle.map(|v| chummer_core::items::vehicle::room(v, &self.v.doc.vehicle_rules())) {
                        if let Some(c) = cats.iter().find(|c| c.category.eq_ignore_ascii_case(cat)) {
                            row.value.cells[ci - 1] = Cell::num(format!("{}/{}", c.used, c.total), Some(f64::from(c.total - c.used))).tone(if c.used > c.total { Tone::Error } else { Tone::Normal });
                        }
                    }
                }
                row.children = n.children.iter().map(|c| self.node(c)).collect();
                if row.children.is_empty() && is_loc {
                    row.children.push(Node::new(
                        format!("{}/empty", n.key),
                        RowData { kind: Kind::Empty, name: self.lang.tr_fmt("Nothing in {0}", &[&name]), note: String::new(), add_into: Some(self.lang.tr("Buy…")), ..Default::default() },
                    ));
                }
                row
            }
            Entry::Item { el, top } => {
                if *top && el.name == "cyberware" {
                    self.shares.borrow_mut().extend(chummer_core::items::cyberware::cost_shares(&self.v.doc, &self.v.store, el));
                    if let Some(l) = self.list.as_ref().filter(|_| edit::holds_free(el)) {
                        if let Some(e) = edit::find(l, &el.get("guid")) {
                            self.list_shares.borrow_mut().extend(chummer_core::items::cyberware::cost_shares(l, &self.v.store, e));
                        }
                    }
                }
                let kids: Vec<Row> = n.children.iter().map(|c| self.node(c)).collect();
                self.item(el, n.key.clone(), *top, &kids).with_children(kids)
            }
        }
    }

    /// An item's row (its children are added by the caller).
    fn item(&self, el: &Element, key: String, top: bool, kids: &[Row]) -> Row {
        let v = self.v;
        let lang = self.lang;
        let ch = &v.doc;
        let guid = el.get("guid");
        let tag = edit::tag_of(el).to_owned();
        let included = !guid.is_empty() && edit::is_included(ch, &guid);
        let creating = !self.career;
        let rating = el.get_i32("rating").unwrap_or(0);
        let range = if guid.is_empty() { None } else { edit::rating_range(ch, &v.store, &guid) };
        let total = if guid.is_empty() { super::cell(el, "cost").parse::<f64>().unwrap_or(0.0) } else { edit::total_cost(ch, &v.store, &guid) };
        // Own cost: ware from its shares, else the total less what the
        // children's totals hold.
        let share = if el.name == "cyberware" { self.shares.borrow().get(&guid).copied() } else { None };
        let own = match share {
            Some(v) => v,
            None => (total - item_children(kids).iter().map(|k| row_total(k, self)).sum::<f64>()).max(0.0),
        };
        // At list prices: the item's own part when it was added for free,
        // and with what it holds when anything in it was.
        let free = edit::added_free(el);
        let list = self.list.as_ref().filter(|_| !guid.is_empty() && edit::holds_free(el));
        let worth = list.map(|l| edit::total_cost(l, &v.store, &guid));
        let own_list = match list.filter(|_| free) {
            Some(l) => self.list_shares.borrow().get(&guid).copied().or_else(|| (el.name != "cyberware").then(|| edit::own_cost(l, &v.store, &guid))),
            None => None,
        };
        let holds = !item_children(kids).is_empty();
        let weapon = (el.name == "weapon").then(|| v.weapon_stats(el, true));
        let vstats = (el.name == "vehicle").then(|| chummer_core::items::vehicle::stats_with(el, &v.sheet.vehicle_rules));
        // The active loadout leaves it at home.
        let at_home = top && chummer_core::items::loadout::state_of(ch, &guid) == Some(false);
        let mut cells = Vec::with_capacity(self.cols.len());
        for c in &self.cols[1..] {
            let cell = match c.key {
                "rating" => match range {
                    Some((min, max)) => {
                        let mut cell = Cell::num(rating.to_string(), Some(rating as f64));
                        if creating && !included && max > min {
                            cell = cell.edit(Edit::Rating { value: rating, min, max });
                        }
                        cell
                    }
                    None if rating > 0 => Cell::num(rating.to_string(), Some(rating as f64)),
                    // A commlink or deck: its Device Rating (not chosen).
                    None => match (el.name == "gear").then(|| chummer_core::items::gear::device_rating(el, rating)).flatten() {
                        Some(d) => Cell::num(d.to_string(), Some(d as f64)).tone(Tone::Muted).tip(lang.tr("Device rating")),
                        // Unrated (a vehicle, a weapon): left empty, not
                        // a column of dashes.
                        None => Cell::default(),
                    },
                },
                "grade" => {
                    let g = el.get("grade");
                    let s = grade_short(&g);
                    if s.is_empty() {
                        Cell::text("—").tone(Tone::Muted)
                    } else {
                        Cell::text(s).tone(if g == "Standard" { Tone::Muted } else { Tone::Accent }).tip(g)
                    }
                }
                // Ware inside ware counts only when it adds to its parent's
                // essence, and the parent's value already holds it.
                "ess" => match (el.name == "cyberware").then(|| edit::essence(ch, &v.store, &v.rules, &guid)).flatten() {
                    Some(e) if top => Cell::num(format::essence(e, v.rules.essence_decimals), Some(e)),
                    Some(e) if e.abs() > 1e-9 && el.get_bool("addtoparentess").unwrap_or(false) => Cell::text(format::essence(e, v.rules.essence_decimals)).tone(Tone::Muted).tip(lang.tr("Included in its parent's essence")),
                    _ => Cell::text("—").tone(Tone::Muted),
                },
                // A vehicle under Rigger 5: each category counts on its own
                // (its group row and the item panel say how full); the
                // vehicle's row says only when one is over, all on hover.
                "cap" if el.name == "vehicle" && !guid.is_empty() => match chummer_core::items::vehicle::room(el, &ch.vehicle_rules()) {
                    chummer_core::items::vehicle::Room::Slots { used, total } => Cell::num(format!("{used}/{total}"), Some(f64::from(total - used))).tone(if used > total { Tone::Error } else { Tone::Normal }),
                    chummer_core::items::vehicle::Room::Categories(cats) => {
                        let tip = std::iter::once(lang.tr("Mod slots by category:")).chain(cats.iter().map(|c| format!("{}: {}/{}", lang.tr(c.category), c.used, c.total))).collect::<Vec<_>>().join("\n");
                        let over: Vec<String> = cats.iter().filter(|c| c.used > c.total).map(|c| lang.tr(c.category)).collect();
                        if over.is_empty() {
                            Cell::text("—").tone(Tone::Muted).tip(tip)
                        } else {
                            Cell::text(lang.tr_fmt("{0} over", &[&over.join(", ")])).tone(Tone::Error).tip(tip)
                        }
                    }
                },
                "cap" => match edit::capacity(ch, &guid) {
                    // A bag or rig: how full, as a bar.
                    Some((used, total)) if el.name == "gear" && edit::holds_items(el) => {
                        let f = chummer_core::improvement::fmt_num;
                        Cell::num(format!("{}/{}", f(used), f(total)), Some(total - used)).edit(Edit::Fill { used, total }).tip(lang.tr_fmt("{0} of {1} items", &[&f(used), &f(total)]))
                    }
                    Some((used, total)) => {
                        let f = chummer_core::improvement::fmt_num;
                        Cell::num(format!("{}/{}", f(used), f(total)), Some(total - used)).tone(if used > total { Tone::Error } else { Tone::Normal })
                    }
                    // Holding items with no limit: how many.
                    None if el.name == "gear" && edit::holds_items(el) => {
                        let n = el.child("children").map_or(0, |c| c.children_named("gear").count());
                        Cell::num(n.to_string(), Some(n as f64)).tip(lang.tr_fmt("{0} items, no limit", &[&n]))
                    }
                    // A vehicle mod or mount: the slots it takes of its
                    // vehicle (as the vehicle counts them).
                    None if matches!(el.name.as_str(), "mod" | "weaponmount") && !el.get("slots").trim().is_empty() => {
                        let n = chummer_core::items::armor::rating_value(&el.get("slots"), rating);
                        Cell::num(format!("[{}]", chummer_core::improvement::fmt_num(n)), Some(n)).tone(Tone::Muted).tip(lang.tr("Mod slots it takes"))
                    }
                    None => {
                        let raw = el.get(if el.name == "armormod" { "armorcapacity" } else { "capacity" });
                        let raw = raw.trim();
                        if raw.starts_with('[') {
                            let n = edit::parse_capacity(raw, rating).1;
                            Cell::num(format!("[{}]", chummer_core::improvement::fmt_num(n)), Some(n)).tone(Tone::Muted)
                        } else if el.name == "gear" {
                            // Most gear holds nothing: no column of dashes.
                            Cell::default()
                        } else {
                            Cell::text("—").tone(Tone::Muted)
                        }
                    }
                },
                "wireless" => match el.child("wirelesson").filter(|_| has_wireless(el, top)) {
                    Some(_) => {
                        let on = el.get_bool("wirelesson").unwrap_or(false);
                        let tip = if on { lang.tr("Wireless on (click to turn off)") } else { lang.tr("Wireless off (click to turn on)") };
                        Cell::default().edit(Edit::Toggle { on, on_icon: icons::WIFI_HIGH, off_icon: icons::WIFI_SLASH, tip })
                    }
                    None => Cell::default(),
                },
                "equipped" => {
                    if edit::can_equip(el) {
                        let on = el.get_bool("equipped").unwrap_or(true);
                        // Left out by the loadout carried: at home.
                        if !on && at_home {
                            let place = place::place_of(ch, &guid).map(|p| p.label().to_owned());
                            let tip = match place {
                                Some(p) => lang.tr_fmt("At home: {0} (click to take it along)", &[&p]),
                                None => lang.tr("At home (click to take it along)"),
                            };
                            Cell::default().edit(Edit::Toggle { on, on_icon: icons::CHECK_SQUARE, off_icon: icons::HOUSE, tip })
                        } else {
                        let tip = if on { lang.tr("Equipped (click to unequip)") } else { lang.tr("Not equipped (click to equip)") };
                        Cell::default().edit(Edit::Toggle { on, on_icon: icons::CHECK_SQUARE, off_icon: icons::SQUARE, tip })
                        }
                    } else {
                        Cell::default()
                    }
                }
                "avail" => {
                    let a = if guid.is_empty() { super::cell(el, "avail") } else { edit::availability(ch, &v.store, &guid) };
                    let forbidden = a.ends_with('F');
                    let n = num_of(a.trim_end_matches(['R', 'F']));
                    if a.trim().is_empty() {
                        Cell::text("—").tone(Tone::Muted)
                    } else {
                        Cell::num(a, n).tone(if forbidden { Tone::Warn } else if top { Tone::Normal } else { Tone::Muted })
                    }
                }
                // Part of what its lifestyle costs, which the lifestyle's
                // row has whole: said, not summed.
                "cost" if tag == "lifestylequality" => {
                    use chummer_core::items::lifestyle::{quality_cost, units_of, QualityCost};
                    let per = lang.tr(units_of(edit::parent(ch, &guid)).1);
                    let (text, tip) = match edit::parent(ch, &guid).map_or(QualityCost::Free, |l| quality_cost(l, el)) {
                        _ if included => (lang.tr("incl."), lang.tr("Comes with the lifestyle")),
                        QualityCost::Free => (lang.tr("free"), lang.tr("Adds nothing to the lifestyle's cost")),
                        QualityCost::Nuyen(0.0) => ("—".into(), String::new()),
                        QualityCost::Nuyen(v) => (format::nuyen(v), lang.tr_fmt("Per {0}, counted in the lifestyle's cost", &[&per])),
                        QualityCost::Percent(p) => (format!("{}%", num_signed(p)), lang.tr("Counted in the lifestyle's cost")),
                    };
                    let cell = Cell::num(text, Some(0.0)).tone(Tone::Muted);
                    if tip.is_empty() { cell } else { cell.tip(tip) }
                }
                "cost" => {
                    let mut tips = Vec::new();
                    let cell = if free && !included {
                        if let Some(p) = own_list {
                            tips.push(lang.tr_fmt("Added for free. Its list price is {0}.", &[&format::nuyen(p)]));
                        } else {
                            tips.push(lang.tr("Added for free."));
                        }
                        Cell::num(lang.tr("free"), Some(0.0)).tone(Tone::Muted)
                    } else if included || (own == 0.0 && !top) {
                        Cell::num(lang.tr("incl."), Some(0.0)).tone(Tone::Muted)
                    } else {
                        Cell::num(format::nuyen(own), Some(own)).tone(if top { Tone::Normal } else { Tone::Muted })
                    };
                    if holds && tag != "lifestyle" {
                        tips.push(lang.tr_fmt("With what it holds: {0}", &[&format::nuyen(total)]));
                    }
                    if let Some(w) = worth.filter(|w| (w - total).abs() > 0.5) {
                        tips.push(lang.tr_fmt("At list price: {0}", &[&format::nuyen(w)]));
                    }
                    if tips.is_empty() { cell } else { cell.tip(tips.join("\n")) }
                }
                "source" => match SourceRef::of(el) {
                    Some(r) => Cell::text(format!("{} {}", r.book, r.page)).tone(Tone::Muted).edit(table::Edit::Book { src: r, find: crate::knowledge_ui::Find::item(el) }),
                    None => Cell::default(),
                },
                "qty" => {
                    let q = el.get_f64("qty").unwrap_or(1.0);
                    let mut cell = Cell::num(format!("×{}", chummer_core::improvement::fmt_num(q)), Some(q));
                    if creating && !included && matches!(el.name.as_str(), "gear" | "drug") {
                        let step = el.get_f64("costfor").filter(|c| *c > 0.0).unwrap_or(1.0);
                        cell = cell.edit(Edit::Qty { value: q, step });
                    }
                    cell
                }
                "armor" if el.name == "vehicle" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.armor.to_string(), Some(s.armor as f64))),
                "armor" => {
                    // Armor: with its mods (a helmet's +3), as the sheet
                    // counts it; a mod: what it adds.
                    let a = if el.name == "armor" { chummer_core::items::armor::display_value(el) } else { el.get("armor") };
                    Cell::num(a.clone(), num_of(&a)).tone(if top { Tone::Normal } else { Tone::Muted })
                }
                "pool" => match &weapon {
                    Some(s) => {
                        let cell = Cell::num(if s.spec.is_some() { format!("{}*", s.dice_pool) } else { s.dice_pool.to_string() }, Some(s.dice_pool as f64)).tone(Tone::Accent);
                        match &s.spec {
                            Some(spec) => cell.tip(lang.tr_fmt("With the specialization {0}", &[spec])),
                            None => cell,
                        }
                    }
                    None => Cell::default(),
                },
                "dv" => weapon.as_ref().map_or_else(Cell::default, |s| Cell::num(s.damage.clone(), num_of(&s.damage))),
                "ap" => weapon.as_ref().map_or_else(Cell::default, |s| Cell::num(s.ap.replace('-', "−"), num_of(&s.ap))),
                "acc" => weapon.as_ref().map_or_else(Cell::default, |s| Cell::num(s.accuracy.to_string(), Some(s.accuracy as f64))),
                "mode" => {
                    let m = el.get("mode");
                    let melee = el.get("type").eq_ignore_ascii_case("Melee");
                    Cell::text(if weapon.is_none() || m.trim() == "0" && !melee {
                        String::new()
                    } else if melee && (m.trim().is_empty() || m.trim() == "0") {
                        lang.tr("Melee")
                    } else {
                        m
                    })
                }
                "rc" => match &weapon {
                    Some(s) => Cell::num(s.rc.clone(), num_of(&s.rc)),
                    None => {
                        let rc = el.get("rc");
                        Cell::num(rc.clone(), num_of(&rc)).tone(Tone::Muted)
                    }
                },
                "ammo" => {
                    if weapon.is_some() && ammo::uses_ammo(el) {
                        if self.career {
                            let cur = ammo::remaining(el);
                            let max = ammo::capacity(ch, el).max(cur);
                            let label = ammo::loaded(ch, el).map(|g| g.get("name").trim_start_matches("Ammo: ").to_owned()).unwrap_or_default();
                            Cell::num(format!("{cur}/{max}"), Some(cur as f64)).edit(Edit::Meter { cur, max, label })
                        } else {
                            Cell::text(el.get("ammo"))
                        }
                    } else {
                        Cell::default()
                    }
                }
                "handling" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.handling_text.clone(), num_of(&s.handling_text))),
                "speed" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.speed_text.clone(), num_of(&s.speed_text))),
                "accel" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.accel_text.clone(), num_of(&s.accel_text))),
                "body" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.body.to_string(), Some(s.body as f64))),
                "pilot" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.pilot.to_string(), Some(s.pilot as f64))),
                "sensor" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.sensor.to_string(), Some(s.sensor as f64))),
                "ranges" => match &weapon {
                    Some(st) => {
                        let r = &st.ranges;
                        Cell::text([&r.short, &r.medium, &r.long, &r.extreme].into_iter().map(String::as_str).filter(|b| !b.is_empty()).collect::<Vec<_>>().join(" / ")).tone(Tone::Muted)
                    }
                    None => Cell::default(),
                },
                "seats" => vstats.as_ref().map_or_else(Cell::default, |s| Cell::num(s.seats.to_string(), Some(s.seats as f64))),
                "lifestyle" => Cell::text(el.get("baselifestyle")),
                "months" => {
                    let m = el.get("months");
                    Cell::num(m.clone(), num_of(&m))
                }
                "roommates" => {
                    let m = el.get("roommates");
                    Cell::num(m.clone(), num_of(&m))
                }
                _ => Cell::default(),
            };
            cells.push(cell);
        }
        // Vehicles' slots read "used/total" in the Cap column.
        let mut tags = Vec::new();
        if el.name == "cyberware" {
            let side = el.get("location");
            if !side.is_empty() {
                tags.push(Tag::text(side, Tone::Muted));
            }
        }
        let extra = el.get("extra");
        if !extra.is_empty() && !matches!(el.name.as_str(), "lifestyle") {
            tags.push(Tag::text(extra, Tone::Muted));
        }
        if el.name == "drug" {
            tags.clear();
        }
        let mut docked_in: Option<String> = None;
        // A rigger's: where a drone rides, whether it is out; how many
        // of a vehicle's racks hold one.
        if el.name == "vehicle" && top && !guid.is_empty() {
            use chummer_core::items::dock;
            // Short chips (they shrink to their icon before the name is
            // cut); which vehicle is in the row's hover.
            if let Some((_, vname, rack)) = dock::dock_of(ch, &guid) {
                tags.push(Tag::chip(if rack.is_some() { lang.tr("Racked") } else { lang.tr("Aboard") }, Tone::Teal, Some(icons::TRUCK)));
                docked_in = Some(if rack.is_some() { lang.tr_fmt("Racked in {0}", &[&vname]) } else { lang.tr_fmt("Aboard {0}", &[&vname]) });
            }
            if el.get_bool("deployed").unwrap_or(false) {
                tags.push(Tag::chip(lang.tr("Out"), Tone::Accent, Some(icons::ARROW_SQUARE_OUT)));
            }
            let racks = dock::racks(ch, &guid);
            if !racks.is_empty() {
                let n = racks.iter().filter(|r| r.drone.is_some()).count();
                tags.push(Tag::text(lang.tr_fmt("Racked {0}/{1}", &[&n, &racks.len()]), Tone::Muted));
            }
        }
        // A lifestyle quality: the lifestyle points it takes (or gives).
        if tag == "lifestylequality" {
            if let Some(lp) = el.get_i32("lp").filter(|lp| *lp != 0) {
                tags.push(Tag::text(format!("{} {}", lp.to_string().replace('-', "−"), lang.tr("LP")), Tone::Muted));
            }
        }
        // An accessory: the mount it takes and what it adds.
        if el.name == "accessory" {
            let mount: Vec<String> = [el.get("mount"), el.get("extramount")].into_iter().filter(|m| !m.is_empty() && m != "None").collect();
            if !mount.is_empty() {
                // What came with the weapon keeps its mount: a lock.
                let mut t = Tag::text(mount.iter().map(|m| lang.tr(m)).collect::<Vec<_>>().join(" + "), Tone::Muted);
                if included {
                    t.icon = Some(icons::LOCK_SIMPLE);
                }
                tags.push(t);
            }
            for (f, label) in [("rc", "RC"), ("accuracy", "Acc")] {
                // The RC column already shows an accessory's.
                if f == "rc" && self.cols.iter().any(|c| c.key == "rc") {
                    continue;
                }
                let v = el.get(f);
                if num_of(&v).is_some_and(|n| n != 0.0) {
                    let v = if v.starts_with(['+', '-']) { v } else { format!("+{v}") };
                    tags.push(Tag::text(format!("{} {v}", lang.tr(label)), Tone::Muted));
                }
            }
        }
        // A weapon where the table has no weapon columns (in a vehicle):
        // its DV, AP and modes beside its name.
        if let (Some(w), false) = (&weapon, self.sec.container == "weapons") {
            let mut parts = vec![format!("{} {}", lang.tr("DV"), w.damage)];
            if !w.ap.trim().is_empty() && w.ap.trim() != "-" {
                parts.push(format!("{} {}", lang.tr("AP"), w.ap.replace('-', "−")));
            }
            let mode = el.get("mode");
            if !mode.is_empty() && mode != "0" {
                parts.push(mode);
            }
            tags.push(Tag::text(parts.join(", "), Tone::Muted));
        }
        let n_kids = item_children(kids).len();
        let kids_label = if n_kids == 0 {
            String::new()
        } else if el.name == "gear" {
            lang.tr_fmt("{0} items", &[&n_kids])
        } else if el.name == "lifestyle" {
            lang.tr_fmt("{0} qualities", &[&n_kids])
        } else {
            lang.tr_fmt("{0} mods", &[&n_kids])
        };
        let selectable = edit::is_item(el);
        let mut actions = Vec::new();
        // No Edit or Details: a click on the row shows it in the details
        // dock under the table. Every action is in the row's ⋯ menu only
        // (no hover buttons repeating it).
        let _ = selectable;
        // "Move to …" entries: the locations (top-level items), out of
        // the item it is in (nested items).
        let mut moves: Vec<(String, String)> = if !guid.is_empty() && edit::has_location(ch, &guid) {
            // Not where it is now.
            let here = el.get("location");
            let all = self.moves.borrow_mut().entry(el.name.clone()).or_insert_with(|| Arc::new(std::iter::once((String::new(), lang.tr("No location"))).chain(edit::locations(ch, &guid)).map(|(g, n)| (g, lang.tr_fmt("Move to {0}", &[&n]))).collect())).clone();
            all.iter().filter(|(g, _)| !g.eq_ignore_ascii_case(&here)).map(|(g, label)| (format!("move:{g}"), label.clone())).collect()
        } else {
            Vec::new()
        };
        if !top && !guid.is_empty() && !included && place::check(ch, &v.store, place::Candidate::Owned(&guid), &place::Dest::Top, false).is_ok() {
            let from = edit::parent(ch, &guid).map(|p| display_name(self.sec, p, lang)).unwrap_or_default();
            moves.push(("out".into(), lang.tr_fmt("Move out of {0}", &[&from])));
        }
        // An accessory: the other free mounts it fits on its weapon.
        if el.name == "accessory" && !guid.is_empty() {
            for m in chummer_core::items::weapon::remount_options(ch, &v.store, &guid) {
                let label = lang.tr_fmt("Move to the {0} mount", &[&lang.tr(&m)]);
                moves.push((format!("mount:{m}"), label));
            }
        }
        // A drone that rides along: out and back (away from a battle
        // map, where the rigger console deploys it), or left at home.
        if el.name == "vehicle" && top && !guid.is_empty() && chummer_core::items::dock::dock_of(ch, &guid).is_some() {
            if el.get_bool("deployed").unwrap_or(false) {
                moves.push(("drone:recover".into(), lang.tr("Recover")));
            } else {
                moves.push(("drone:launch".into(), lang.tr("Launch")));
            }
            moves.push(("drone:home".into(), lang.tr("Leave at home")));
        }
        // Gear: holding items is a rare choice, in the menu with a dialog;
        // an empty container may stop.
        if el.name == "gear" && !guid.is_empty() && !included {
            if !edit::holds_items(el) && !edit::is_gear_container(ch, &v.store, &guid) {
                moves.push(("holds:on".into(), lang.tr("Holds items…")));
            } else if edit::holds_items(el) && !holds {
                moves.push(("holds:off".into(), lang.tr("Stop holding items")));
            }
        }
        if !self.career && !moves.is_empty() {
            // Only moves: "Move…"; with other rare choices: "More".
            let only_moves = moves.iter().all(|(id, _)| id.starts_with("move:") || id == "out");
            let (icon, label) = if only_moves { (icons::ARROWS_OUT_CARDINAL, lang.tr("Move…")) } else { (icons::DOTS_THREE, lang.tr("More")) };
            actions.push(Action::new("more", icon, label).menu(moves.clone()).menu_only());
        }
        if !included && !guid.is_empty() {
            if self.career && sells(&tag) && el.name != "drug" {
                // Sell: in the ⋯ menu only; the dialog picks how much.
                let _ = total;
                actions.push(Action::new("sell", icons::COINS, lang.tr("Sell…")).menu_only());
                let mut more = moves;
                more.push(("delete".into(), lang.tr("Remove without refund")));
                actions.push(Action::new("more", icons::DOTS_THREE, lang.tr("More")).menu(more));
            } else {
                actions.push(Action::new("remove", icons::TRASH, lang.tr("Remove…")).menu_only());
            }
        }
        if !guid.is_empty() {
            actions.push(Action::new("data", icons::LIST_MAGNIFYING_GLASS, lang.tr("All data…")).menu_only());
        }
        let hint = if top { chummer_core::hidden::hint(el) } else { None };
        if !guid.is_empty() && !matches!(tag.as_str(), "lifestyle" | "lifestylequality") && hint.is_none() {
            actions.push(Action::new("pin", icons::PUSH_PIN, lang.tr("Pin to board…")).menu_only());
        }
        // The GM's: hidden from the player or not, and back to the stash.
        if top && v.gm_sees() {
            let mut own = Vec::new();
            if hint.is_some() {
                own.push(Action::new("reveal", icons::EYE, lang.tr("Reveal to the player")).menu_only());
                own.push(Action::new("hint", icons::TEXT_AA, lang.tr("What the player sees…")).menu_only());
            } else if chummer_core::hidden::can_hide(ch, self.sec.container, &guid).is_ok() {
                own.push(Action::new("hide", icons::EYE_SLASH, lang.tr("Hide from the player")).menu_only());
            }
            if chummer_core::items::bundle::can_move(ch, &guid) {
                own.push(Action::new("stash", icons::ARROW_U_UP_LEFT, lang.tr("Take back to the stash")).menu_only());
            }
            if let Some(a) = own.first_mut() {
                a.apart = true;
            }
            actions.extend(own);
        }
        let rename = edit::custom_name_field(&tag).filter(|_| !guid.is_empty()).map(|f| {
            let c = el.get(f);
            if c.is_empty() { display_name(self.sec, el, lang) } else { c }
        });
        let icon = if el.name == "cyberware" {
            Some(if chummer_core::items::cyberware::is_bioware(el) { icons::DNA } else { icons::CPU })
        } else {
            Some(kind_icon(&el.name))
        };
        let name = match el.name.as_str() {
            "drug" => el.get("name"),
            _ => display_name(self.sec, el, lang),
        };
        let category = match el.name.as_str() {
            "cyberware" | "gear" | "armor" | "weapon" | "vehicle" | "drug" | "lifestyle" => lang.data_name(self.sec.data_file, "", &el.get(if el.name == "lifestyle" { "baselifestyle" } else { "category" })),
            _ => el.get("category"),
        };
        let mut hover = el.get("notes");
        if included {
            hover = [lang.tr("Included with its parent item."), hover].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        }
        if let Some(d) = docked_in {
            hover = [d, hover].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
        }
        if let Some(h) = &hint {
            let sees = if h.is_empty() { lang.tr("The player doesn't know of it") } else { lang.tr_fmt("The player doesn't know of it; they see: {0}", &[h]) };
            hover = [sees, hover].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
            tags.insert(0, Tag { text: lang.tr("Hidden"), tone: Tone::Accent, chip: false, icon: Some(icons::EYE_SLASH) });
        }
        // At home: said in a muted tag with a house (not a warning).
        if at_home {
            tags.push(Tag { text: lang.tr("At home"), tone: Tone::Muted, chip: false, icon: Some(icons::HOUSE) });
        }
        Node::new(
            key,
            RowData {
                kind: Kind::Item,
                name,
                icon,
                tags,
                cells,
                hover,
                issue: self.marks.get(&guid).cloned(),
                selectable,
                actions,
                rename,
                kids_label,
                quiet: at_home,
                category,
                ..Default::default()
            },
        )
    }

    fn col(&self, key: &str) -> Option<usize> {
        self.cols.iter().position(|c| c.key == key)
    }
}

/// Whether the wireless toggle shows: the item has a wireless bonus, or
/// is a Matrix device of its own (a top-level item with a device rating).
pub(crate) fn has_wireless(el: &Element, top: bool) -> bool {
    ["wirelessbonus", "wirelesspairbonus", "wirelessweaponbonus"].iter().any(|c| el.child(c).is_some_and(|b| !b.children.is_empty() || !b.text().trim().is_empty()))
        || (top && el.get("devicerating").trim().parse::<i32>().is_ok_and(|d| d > 0))
}

/// The item rows directly below a node's children (through groups: a
/// vehicle's mod categories and locations).
fn item_children(kids: &[Row]) -> Vec<&Row> {
    let mut out = Vec::new();
    for k in kids {
        match k.value.kind {
            Kind::Item => out.push(k),
            Kind::Group => out.extend(item_children(&k.children)),
            _ => {}
        }
    }
    out
}

/// An item row's own cost plus everything below it.
fn row_total(row: &Row, cx: &Ctx<'_>) -> f64 {
    let Some(i) = cx.col("cost") else { return 0.0 };
    let own = row.value.cells.get(i - 1).and_then(|c| c.num).unwrap_or(0.0);
    own + item_children(&row.children).iter().map(|k| row_total(k, cx)).sum::<f64>()
}

trait WithChildren {
    fn with_children(self, kids: Vec<Row>) -> Row;
}

impl WithChildren for Row {
    fn with_children(mut self, kids: Vec<Row>) -> Row {
        self.children = kids;
        self
    }
}

/// What the page does after the table's events.
#[derive(Default)]
pub struct Outcome {
    pub changed: bool,
    /// Open the catalog for kind `.0`, into item / location `.1`.
    pub buy: Option<(String, Option<String>)>,
    /// A catalog row (its key) dropped on a place.
    pub drop_buy: Option<(String, place::Dest)>,
}

/// Where a drop on row `key` puts an item: inside the item (keys of
/// item rows are guids), in a location (`{container}/loc/{guid}`), or at
/// the top level (the page's own top groups). Other rows are no target.
pub fn drop_dest(key: &str, container: &str) -> Option<place::Dest> {
    let key = key.strip_suffix("/empty").unwrap_or(key);
    if let Some(rest) = key.strip_prefix(container).and_then(|r| r.strip_prefix('/')) {
        if let Some(g) = rest.strip_prefix("loc/") {
            return (!g.contains('/')).then(|| place::Dest::Location(g.to_owned()));
        }
        if rest.starts_with("cat/") || rest.contains('/') {
            return None;
        }
        return Some(place::Dest::Top);
    }
    (!key.contains('/') && !key.is_empty()).then(|| place::Dest::Item(key.to_owned()))
}

impl CharacterView {
    /// Run the inventory table's events through the commands the
    /// inspector uses.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ws_inventory_events(&mut self, events: Vec<Event>, page: Page, sec: &Sec, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> Outcome {
        let mut out = Outcome::default();
        for e in events {
            match e {
                Event::Select(k) => {
                    if edit::find(&self.doc, &k).is_some() {
                        if self.item_editor.as_ref().is_some_and(|(g, _)| *g == k) {
                            // A click on the selected row lets it go (and
                            // the catalog adds at the top level again).
                            self.item_editor = None;
                            self.ws_catalog_leave_into();
                        } else {
                            self.ws_select_item(page, &k);
                        }
                    }
                }
                // Double click or Enter: the details dock already shows the
                // selected item; select it if it is not.
                Event::Open(k) => {
                    if edit::find(&self.doc, &k).is_some() && self.item_editor.as_ref().is_none_or(|(g, _)| *g != k) {
                        self.ws_select_item(page, &k);
                    }
                }
                Event::SetRating(k, r) => out.changed |= self.doc.run(Command::SetItemRating { guid: k, rating: r }, status).is_some(),
                Event::SetQty(k, q) => out.changed |= self.doc.set(Command::SetItemQuantity { guid: k, qty: q }),
                Event::Toggle(k, col, on) => {
                    out.changed |= match col {
                        "equipped" => self.doc.set(Command::SetItemEquipped { guid: k, on }),
                        _ => self.doc.set(Command::SetItemWireless { guid: k, on }),
                    }
                }
                Event::Space(k) => {
                    if let Some(el) = edit::find(&self.doc, &k) {
                        if el.child("wirelesson").is_some() {
                            let on = !el.get_bool("wirelesson").unwrap_or(false);
                            out.changed |= self.doc.set(Command::SetItemWireless { guid: k, on });
                        } else if edit::can_equip(el) {
                            let on = !el.get_bool("equipped").unwrap_or(true);
                            out.changed |= self.doc.set(Command::SetItemEquipped { guid: k, on });
                        }
                    }
                }
                Event::Step(k, d) => {
                    if self.doc.created || edit::is_included(&self.doc, &k) {
                        continue;
                    }
                    if let Some((min, max)) = edit::rating_range(&self.doc, &self.store, &k) {
                        let r = edit::find(&self.doc, &k).and_then(|e| e.get_i32("rating")).unwrap_or(min);
                        let n = (r + d).clamp(min, max);
                        if n != r {
                            out.changed |= self.doc.run(Command::SetItemRating { guid: k, rating: n }, status).is_some();
                        }
                    }
                }
                Event::Rename(k, name) => {
                    let Some(el) = edit::find(&self.doc, &k) else { continue };
                    let Some(field) = edit::custom_name_field(edit::tag_of(el)) else { continue };
                    let name = if field != "name" && name == display_name(sec, el, lang) { String::new() } else { name };
                    if !(field == "name" && name.is_empty()) {
                        out.changed |= self.doc.set(Command::SetItemText { guid: k, field: field.to_owned(), value: name });
                    }
                }
                Event::Delete(k) => self.ws_ask_remove(sec, &k, lang),
                Event::Action(k, id, choice) => match (id, choice) {
                    // Drugs go at once, as before (no refund).
                    ("remove", _) if sec.container == "drugs" => out.changed |= self.doc.set(Command::RemoveItem { container: "drugs".into(), guid: k }),
                    ("remove", _) => self.ws_ask_remove(sec, &k, lang),
                    ("more", Some(c)) if c.starts_with("move:") => {
                        let loc = c.trim_start_matches("move:").to_owned();
                        let to = if loc.is_empty() { place::Dest::Top } else { place::Dest::Location(loc) };
                        out.changed |= self.doc.run(Command::MoveItem { item: k, to }, status).is_some();
                    }
                    ("more", Some(c)) if c == "drone:launch" || c == "drone:recover" => out.changed |= self.doc.run(Command::SetDroneDeployed { drone: k, out: c == "drone:launch" }, status).is_some(),
                    ("more", Some(c)) if c == "drone:home" => out.changed |= self.doc.run(Command::DockDrone { drone: k, dock: None }, status).is_some(),
                    ("more", Some(c)) if c == "holds:on" => {
                        let name = edit::find(&self.doc, &k).map(|e| display_name(sec, e, lang)).unwrap_or_default();
                        self.holds_ask = Some((k, name, 0));
                    }
                    ("more", Some(c)) if c == "holds:off" => out.changed |= self.doc.run(Command::SetHoldsItems { guid: k, on: false, capacity: None }, status).is_some(),
                    ("more", Some(c)) if c.starts_with("mount:") => {
                        let mount = c.trim_start_matches("mount:").to_owned();
                        out.changed |= self.doc.run(Command::SetAccessoryMount { accessory: k, mount }, status).is_some();
                    }
                    ("more", Some(c)) if c == "out" => out.changed |= self.doc.run(Command::MoveItem { item: k, to: place::Dest::Top }, status).is_some(),
                    ("sell", _) => {
                        let name = edit::find(&self.doc, &k).map(|e| display_name(sec, e, lang)).unwrap_or_default();
                        self.sell_ask = Some(super::SellAsk { guid: k, name, percent: 50.0 });
                    }
                    ("data", _) => self.data_ask = Some(k),
                    ("hide" | "reveal", _) => {
                        let hidden = (id == "hide").then(String::new);
                        out.changed |= self.doc.run(Command::SetHidden { container: sec.container.to_owned(), guid: k, hidden }, status).is_some();
                    }
                    ("hint", _) => {
                        if let Some(e) = edit::find(&self.doc, &k) {
                            let text = chummer_core::hidden::hint(e).unwrap_or_default();
                            self.hint_ask = Some((sec.container.to_owned(), k, display_name(sec, e, lang), text));
                        }
                    }
                    ("stash", _) => {
                        if let Some(e) = edit::find(&self.doc, &k) {
                            self.stash_request = Some(crate::gm_screen::stash::DragStash { name: display_name(sec, e, lang), guid: k });
                        }
                    }
                    ("pin", _) => {
                        if let Some(e) = edit::find(&self.doc, &k) {
                            self.pin_request = Some(pin_card(sec, e, lang));
                        }
                    }
                    ("more", Some(c)) if c == "delete" => {
                        let name = edit::find(&self.doc, &k).map(|e| display_name(sec, e, lang)).unwrap_or_default();
                        self.confirm_remove = Some((String::new(), k, name));
                    }
                    _ => {}
                },
                Event::AddInto(_) if sec.container == "drugs" => self.drug_builder.open = true,
                Event::AddInto(k) => {
                    let kinds = super::ws_items::page_kinds(sec.container);
                    let k = k.strip_suffix("/empty").unwrap_or(&k).to_owned();
                    let tag = if k.ends_with("/Bioware") || k.ends_with("Modular Bioware") { "bioware" } else { kinds.first().copied().unwrap_or("gear") };
                    let loc = k.split_once("/loc/").map(|(_, g)| g.to_owned());
                    out.buy = Some((tag.to_owned(), loc));
                }
                Event::Undo(k) => out.changed |= self.ws_undo_added(sec, &k, status),
                Event::Source(r) => pdf_ui::open(pdfs, &r, status),
                Event::Reorder(from, next_to, below) => {
                    // Before `next_to`, or before the sibling after it.
                    let before = if below { edit::find(&self.doc, &next_to).and_then(|_| next_sibling(&self.doc, &next_to)) } else { Some(next_to) };
                    if let Some(r) = self.doc.run(Command::ReorderItem { item: from.key, before }, status) {
                        *status = r.message.map(|m| (m, false));
                        out.changed = true;
                    }
                }
                Event::Drop(from, onto) if sec.container == "vehicles" && from.table == table_id(page) && edit::find(&self.doc, &from.key).is_some_and(|e| e.name == "vehicle" && chummer_core::items::vehicle::is_drone(e)) && self.doc.items("vehicles", "vehicle").iter().any(|e| e.get_eq_ignore_case("guid", &onto)) => {
                    if let Some(rack) = chummer_core::items::dock::first_free_rack(&self.doc, &onto, &from.key) {
                        out.changed |= self.doc.run(Command::DockDrone { drone: from.key, dock: Some(rack) }, status).is_some();
                    }
                }
                Event::Drop(from, onto) => {
                    let Some(to) = drop_dest(&onto, sec.container) else { continue };
                    if from.table == table_id(page) {
                        if let Some(r) = self.doc.run(Command::MoveItem { item: from.key, to }, status) {
                            *status = r.message.map(|m| (m, false));
                            out.changed = true;
                        }
                    } else {
                        out.drop_buy = Some((from.key, to));
                    }
                }
            }
        }
        out
    }

    /// The item asked to be pinned to a board, taken.
    pub(crate) fn take_pin_request(&mut self) -> Option<crate::gm_screen::boards::PinCard> {
        self.pin_request.take()
    }

    /// The item the inspector shows (tests).
    #[cfg(test)]
    pub(crate) fn item_editor_guid(&self) -> Option<String> {
        self.item_editor.as_ref().map(|(g, _)| g.clone())
    }

    /// Select an item, shown in the details dock, its row in view (going
    /// to it from elsewhere).
    pub(crate) fn ws_open_details(&mut self, guid: &str) {
        self.item_editor = Some((guid.to_owned(), crate::item_editor::ItemEditor));
        self.ws_gear.scroll_to = Some(guid.to_owned());
    }

    /// Select an owned item: it shows in the details dock; the catalog keeps
    /// its search but drops its selection, and adds into the item when
    /// it can hold the catalog's kind.
    pub(crate) fn ws_select_item(&mut self, page: Page, guid: &str) {
        self.item_editor = Some((guid.to_owned(), crate::item_editor::ItemEditor));
        self.ws_catalog_target(page, guid);
    }

    /// Ask before removing (the view's confirmation dialog): top-level
    /// items with `RemoveItem`, nested ones with `DeleteItem`.
    fn ws_ask_remove(&mut self, sec: &Sec, guid: &str, lang: &Language) {
        let Some(el) = edit::find(&self.doc, guid) else { return };
        if edit::is_included(&self.doc, guid) {
            return;
        }
        let top = self.doc.doc.child(sec.container).is_some_and(|c| c.children_named(sec.item).any(|e| e.get("guid") == guid));
        let container = if top { sec.container.to_owned() } else { String::new() };
        self.confirm_remove = Some((container, guid.to_owned(), display_name(sec, el, lang)));
    }

    /// The inline Undo of an item added this visit: the normal undo when
    /// its add is still the latest change, else a Remove of that item.
    pub(super) fn ws_undo_added(&mut self, sec: &Sec, guid: &str, status: &mut Status) -> bool {
        if self.ws_added_is_latest(guid) {
            self.doc.undo();
            return true;
        }
        let top = self.doc.doc.child(sec.container).is_some_and(|c| c.children_named(sec.item).any(|e| e.get("guid") == guid));
        let cmd = if top { Command::RemoveItem { container: sec.container.to_owned(), guid: guid.to_owned() } } else { Command::DeleteItem { guid: guid.to_owned() } };
        self.doc.run(cmd, status).is_some()
    }

    /// Whether the add of `guid` is still the character's latest change
    /// (so Undo takes it back exactly).
    pub(crate) fn ws_added_is_latest(&self, guid: &str) -> bool {
        let Some(s) = self.doc.session() else { return false };
        s.can_undo() && self.ws_gear.visit.as_ref().is_some_and(|v| v.adds.iter().rev().find(|a| a.guid == guid).is_some_and(|a| a.log_len == s.log().len()))
    }

    /// The item added last this visit, while it is still there.
    pub(crate) fn ws_last_added(&self) -> Option<&str> {
        let v = self.ws_gear.visit.as_ref()?;
        v.adds.iter().rev().map(|a| a.guid.as_str()).find(|g| edit::find(&self.doc, g).is_some())
    }

    /// The states the inventory shows; `added` are the items added this
    /// visit.
    pub(super) fn ws_inventory_states<'a>(&'a self, lang: &Language, added: &'a HashSet<String>) -> States<'a> {
        let selected = self.item_editor.as_ref().map(|(g, _)| g.as_str());
        let target = self.ws_gear.catalog.as_ref().and_then(|c| c.target());
        let just = self.ws_last_added().filter(|g| added.contains(*g)).map(|g| {
            let (tip, can) = if self.doc.is_online() {
                (lang.tr(crate::doc::ONLINE_UNDO), false)
            } else if self.ws_added_is_latest(g) {
                (lang.tr("Undo this purchase (Ctrl+Z)"), true)
            } else {
                (lang.tr("Remove it (other changes came after it, so this is not an undo)"), true)
            };
            (g, tip, can)
        });
        let drops = self.ws_gear.drops.as_ref().map(|(_, d)| d);
        States { selected, target, added: Some(added), just_added: just, scroll_to: self.ws_gear.scroll_to.as_deref(), scroll_align: None, drops, reorder: self.ws_gear.reorder.as_ref() }
    }
}

/// A refusal in the user's language: the [`place::Misfit`] sentence
/// with the item's and the place's names.
pub fn misfit_text(lang: &Language, m: &place::Misfit, item: &str, place: &str) -> String {
    let (t, extra) = m.template();
    let mut args: Vec<&dyn std::fmt::Display> = vec![&item, &place];
    for e in &extra {
        args.push(e);
    }
    lang.tr_fmt(t, &args)
}

impl CharacterView {
    /// The name of a drop's place, for the hints.
    fn ws_place_name(&self, sec: &Sec, to: &place::Dest, lang: &Language) -> String {
        match to {
            place::Dest::Item(g) => edit::find(&self.doc, g).map(|e| display_name(sec, e, lang)).unwrap_or_default(),
            place::Dest::Top => lang.tr("the top level"),
            to => place::place_name(&self.doc, to),
        }
    }

    /// The drop targets of the row being dragged (an inventory row or a
    /// catalog record) among `rows`: what a drop does, or why it cannot.
    /// Kept while the drag and the character stay the same.
    pub(super) fn ws_inventory_drops(&mut self, ctx: &egui::Context, page: Page, sec: &Sec, rows: &[Row], lang: &Language) {
        let Some(p) = table::dragging(ctx) else {
            self.ws_gear.drops = None;
            self.ws_gear.reorder = None;
            return;
        };
        let owned = p.table == table_id(page);
        // Its siblings in the list, while the list shows its own order.
        self.ws_gear.reorder = if owned && table::sort_of(ctx, table_id(page)).is_none() {
            fn siblings(rows: &[Row], key: &str) -> Option<std::collections::HashSet<String>> {
                if rows.iter().any(|r| r.key == key) {
                    return Some(rows.iter().filter(|r| r.key != key && r.value.kind == Kind::Item).map(|r| r.key.clone()).collect());
                }
                // Through groups (a location, a category) of the same list.
                let groups: Vec<&Row> = rows.iter().filter(|r| r.value.kind == Kind::Group).collect();
                if groups.iter().any(|g| g.children.iter().any(|r| r.key == key)) {
                    return Some(groups.iter().flat_map(|g| g.children.iter()).filter(|r| r.key != key && r.value.kind == Kind::Item).map(|r| r.key.clone()).collect());
                }
                rows.iter().find_map(|r| siblings(&r.children, key))
            }
            siblings(rows, &p.key)
        } else {
            None
        };
        let record = if owned { None } else { self.ws_catalog_record_at(&p.key) };
        if !owned && record.is_none() {
            self.ws_gear.drops = None;
            return;
        }
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (p.table, &p.key, self.doc.revision(), record.as_ref().map(|r| r.2)).hash(&mut h);
            h.finish()
        };
        if self.ws_gear.drops.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let enforce = self.settings.as_ref().is_none_or(|s| s.flag("enforcecapacity"));
        let here = if owned { place::current(&self.doc, &p.key) } else { None };
        let mut keys = Vec::new();
        fn walk(rows: &[Row], out: &mut Vec<String>) {
            for r in rows {
                out.push(r.key.clone());
                walk(&r.children, out);
            }
        }
        walk(rows, &mut keys);
        let mut map = std::collections::HashMap::new();
        for k in keys {
            let Some(to) = drop_dest(&k, sec.container) else { continue };
            if here.as_ref() == Some(&to) || (owned && k == p.key) {
                continue;
            }
            let cand = match &record {
                Some((tag, rec, rating, _)) => place::Candidate::Record { tag: tag.as_str(), rec, rating: *rating },
                None => place::Candidate::Owned(&p.key),
            };
            let place_name = self.ws_place_name(sec, &to, lang);
            // A drone onto a vehicle: in its first free rack it fits.
            if let (true, place::Dest::Item(v)) = (owned && sec.container == "vehicles", &to) {
                let is_drone = edit::find(&self.doc, &p.key).is_some_and(|e| e.name == "vehicle" && chummer_core::items::vehicle::is_drone(e));
                let top_vehicle = self.doc.items("vehicles", "vehicle").iter().any(|e| e.get_eq_ignore_case("guid", v));
                if is_drone && top_vehicle {
                    let r = match chummer_core::items::dock::first_free_rack(&self.doc, v, &p.key) {
                        Some(_) => Ok(lang.tr_fmt("Rack in {0}", &[&place_name])),
                        None => Err(lang.tr_fmt("{0} has no free rack {1} fits", &[&place_name, &p.label])),
                    };
                    map.insert(k, r);
                    continue;
                }
            }
            let r = match place::check_in(&self.doc, &self.store, cand, &to, enforce, Some(&self.doc.vehicle_rules())) {
                Ok(()) => Ok(match (&to, owned) {
                    (place::Dest::Item(_), true) => lang.tr_fmt("Move into {0}", &[&place_name]),
                    (place::Dest::Item(_), false) => lang.tr_fmt("Add into {0}", &[&place_name]),
                    (place::Dest::Top, true) => lang.tr("Move to the top level"),
                    (place::Dest::Top, false) => lang.tr("Add at the top level"),
                    (_, true) => lang.tr_fmt("Move to {0}", &[&place_name]),
                    (_, false) => lang.tr_fmt("Add to {0}", &[&place_name]),
                }),
                Err(m) => Err(misfit_text(lang, &m, &p.label, &place_name)),
            };
            map.insert(k, r);
        }
        self.ws_gear.drops = Some((key, map));
    }
}

/// "empty", "1 item", "4 items".
pub fn items_note(lang: &Language, n: usize) -> String {
    match n {
        0 => lang.tr("empty"),
        1 => lang.tr("1 item"),
        n => lang.tr_fmt("{0} items", &[&n]),
    }
}

/// The page's item count for the footer: "12 items".
pub fn count_line(lang: &Language, rows: &[Row]) -> String {
    items_note(lang, table::item_count(rows))
}

/// The inventory table's id for a page.
pub fn table_salt(page: Page) -> (&'static str, u8, usize) {
    ("ws_inventory", page.0 as u8, page.1)
}

/// The table id egui memory uses for a page's inventory.
pub fn table_id(page: Page) -> egui::Id {
    table::table_id(table_salt(page))
}

/// An item as a card to pin to a board: its name, category, rating,
/// availability, cost and page; its notes.
fn pin_card(sec: &Sec, e: &Element, lang: &Language) -> crate::gm_screen::boards::PinCard {
    let mut stats = Vec::new();
    let cat = e.get("category");
    if !cat.is_empty() {
        stats.push(lang.data_name(sec.data_file, "", &cat));
    }
    if let Some(r) = e.get_i32("rating").filter(|r| *r > 0) {
        stats.push(lang.tr_fmt("Rating {0}", &[&r]));
    }
    let avail = e.get("avail");
    if !avail.is_empty() && avail != "0" {
        stats.push(lang.tr_fmt("Avail {0}", &[&avail]));
    }
    if let Some(c) = e.get_f64("cost").filter(|c| *c > 0.0) {
        stats.push(chummer_core::format::nuyen(c));
    }
    if let Some(r) = chummer_core::sources::SourceRef::of(e) {
        stats.push(r.to_string());
    }
    crate::gm_screen::boards::PinCard { title: display_name(sec, e, lang), stats, text: e.get("notes"), link: format!("item:{}", e.get("guid")) }
}

/// The item after `guid` in the list that holds it (`None`: it is last).
fn next_sibling(ch: &chummer_core::character::Character, guid: &str) -> Option<String> {
    fn find(e: &Element, guid: &str) -> Option<Option<String>> {
        let items: Vec<&Element> = e.elements().filter(|c| edit::is_item(c)).collect();
        if let Some(i) = items.iter().position(|c| c.get_eq_ignore_case("guid", guid)) {
            return Some(items.get(i + 1).map(|c| c.get("guid")));
        }
        e.elements().find_map(|c| find(c, guid))
    }
    find(&ch.doc, guid).flatten()
}

#[cfg(test)]
mod tests {
    use super::drop_dest;
    use chummer_core::items::place::Dest;

    #[test]
    fn drop_targets_from_row_keys() {
        assert_eq!(drop_dest("6a4d1c2e-0000-4000-8000-000000000001", "gears"), Some(Dest::Item("6a4d1c2e-0000-4000-8000-000000000001".into())));
        assert_eq!(drop_dest("gears/loc/abc", "gears"), Some(Dest::Location("abc".into())));
        assert_eq!(drop_dest("gears/loc/abc/empty", "gears"), Some(Dest::Location("abc".into())), "an empty location's card");
        assert_eq!(drop_dest("gears/Selected Gear", "gears"), Some(Dest::Top));
        assert_eq!(drop_dest("cyberwares/Bioware", "cyberwares"), Some(Dest::Top));
        assert_eq!(drop_dest("gears/cat/Commlinks", "gears"), None, "category groups are no place");
        assert_eq!(drop_dest("v-guid/loc/x", "vehicles"), None, "a vehicle's own locations are not handled");
        assert_eq!(drop_dest("v-guid/modcat/Body", "vehicles"), None);
    }
}
