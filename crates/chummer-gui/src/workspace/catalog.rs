//! The Workspace's inline catalog: "Add …" on an item page opens the
//! game data inside the page instead of Classic's selection dialog
//! (`select`). The results with a search field, a kind switch and
//! sorting; the filters (what fits the build, legality, the rating the
//! table shows, grade, category, books) behind the Filters button, and the selected record's purchase card
//! right under its row: its choices (rating, grade, quantity, a bonus
//! selection such as an autosoft's model, a mount's options), how it is
//! paid (free, ignoring availability) and a preview: the purchase is
//! applied to a copy of the character and the copy's sheet compared with
//! the character's (essence, nuyen, initiative, attributes, armor,
//! limits, dice pools). "Add" runs the same `Command::AddItem` as the
//! dialog (career mode pays for it there). A small comparison keeps up to
//! three records side by side.
//!
//! A child module of `view` (declared there with `#[path]`).

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use chummer_core::bonus::Choice;
use chummer_core::calc::{self, Sheet};
use chummer_core::character::Character;
use chummer_core::chargen;
use chummer_core::command::{self, Command, Envelope, RecordRef};
use chummer_core::data::{self, Record};
use chummer_core::engine::Engine;
use chummer_core::expr::{self, Availability, Legality};
use chummer_core::format;
use chummer_core::items::{self, edit, place, Kind, Purchase};
use chummer_core::lang::Language;
use chummer_core::requirements::{self, Check};
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use chummer_core::xml::Element;
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Sense};

use super::ws_items::{page_kinds, Page};
use super::ws_inventory::kind_icon;
use super::{kind_noun, CharacterView};
use crate::pdf_ui::{self, Status};
use crate::theme;
use crate::workspace::{icons, pool_diff};
use crate::workspace::table::{self, Cell, Col, Event, Kind as RowKind, RowData, States, Tag, Tone};
use crate::workspace::widgets::{self, Look};

/// Records kept for comparison.
const COMPARE_MAX: usize = 3;

/// One kind of record in the catalog (cyberware and bioware share the
/// Cyberware page).
struct Slot {
    kind: Kind,
    doc: Arc<Element>,
    on: bool,
    /// Cyberware and bioware grades.
    grades: Vec<Grade>,
    /// Some of its records have a rating (the table's R column).
    rated: bool,
}

#[derive(Debug, Clone)]
struct Grade {
    name: String,
    ess: f64,
    cost: f64,
    avail: i32,
}

/// One result row, with its values at the rating the table shows.
#[derive(Debug, Clone)]
struct Row {
    slot: usize,
    index: usize,
    name: String,
    /// Category (and kind, when several are shown).
    sub: String,
    /// The lowest rating, the one the row's values are at.
    rating: i32,
    /// The highest (0: not rated).
    rating_max: i32,
    /// A commlink's or deck's Device Rating (it has no Rating to choose).
    device: Option<i32>,
    ess: Option<f64>,
    avail: Option<Availability>,
    cost: Option<f64>,
    /// The kind's own columns (damage, armor, handling…).
    extra: Vec<String>,
    source: Option<SourceRef>,
    /// Values worked out for the character: (which of `extra`, the
    /// data's formula, for the hover).
    formulas: Vec<(usize, String)>,
    /// Its entry in the knowledge base (the source link).
    find: crate::knowledge_ui::Find,
    /// Why it cannot be added now.
    why: Vec<String>,
    /// Availability above the creation limit.
    over: bool,
    /// Search rank: 0 name starts with the text, 1 contains it, 2 other.
    rank: u8,
    /// "Installed R2 · Alphaware" when the character has it.
    owned: Option<String>,
    /// Goes into the target container (always, without one).
    fits: bool,
    /// A custom item made here (listed first).
    mine: bool,
}

/// What the catalog hides. One place for every filter: the rows' key
/// hashes all of it. Fits and Affordable are switches on the search;
/// the rest are behind Filters, and show as chips.
#[derive(Debug, Clone, Default, Hash, PartialEq, Eq)]
struct Filters {
    /// Categories shown; empty = all.
    categories: BTreeSet<String>,
    /// Books shown (codes); empty = all.
    books: BTreeSet<String>,
    /// Legal, restricted, forbidden shown; none chosen = all, stored as
    /// all three on.
    legality: [bool; 3],
    /// What this character can take now: availability within the
    /// limit, Essence enough (ware), requirements met.
    fits: bool,
    /// Costs no more than the nuyen there is.
    affordable: bool,
    /// Vehicles: the least each stat must be (field -> minimum).
    at_least: BTreeMap<&'static str, i32>,
}

/// One active filter, to turn off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Off {
    Legality,
    Books,
    /// The n-th chosen category.
    Category(usize),
    AtLeast(&'static str),
}

/// What the filters' words need from the character.
struct FilterCx<'a> {
    vehicles: bool,
    /// The data file the categories' names come from.
    file: &'a str,
}

const LEGALITY: [&str; 3] = ["Legal", "Restricted", "Forbidden"];

impl Filters {
    /// Nothing hidden.
    fn none() -> Filters {
        Filters { legality: [true; 3], ..Filters::default() }
    }

    /// The chips: what hides something now, in words, except the two
    /// switches (they show their own state). One chip per category.
    fn active(&self, cx: &FilterCx<'_>, lang: &Language) -> Vec<(String, Off)> {
        let mut out = Vec::new();
        for (i, k) in self.categories.iter().enumerate() {
            out.push((if k.is_empty() { lang.tr("Other") } else { lang.data_name(cx.file, "", k) }, Off::Category(i)));
        }
        if self.legality != [true; 3] {
            let shown: Vec<String> = LEGALITY.iter().zip(self.legality).filter(|(_, on)| *on).map(|(l, _)| lang.tr(l)).collect();
            out.push((shown.join(" + "), Off::Legality));
        }
        if cx.vehicles {
            for (f, label) in VEHICLE_STATS {
                if let Some(m) = self.at_least.get(f) {
                    out.push((format!("{} ≥ {m}", lang.tr(label)), Off::AtLeast(f)));
                }
            }
        }
        match self.books.len() {
            0 => {}
            1 => out.push((self.books.iter().next().expect("one").clone(), Off::Books)),
            n => out.push((lang.tr_fmt("{0} books", &[&n]), Off::Books)),
        }
        out
    }

    /// How many of the filters behind the Filters button are set.
    fn behind_button(&self, vehicles: bool) -> usize {
        usize::from(!self.categories.is_empty()) + usize::from(self.legality != [true; 3]) + usize::from(!self.books.is_empty()) + if vehicles { self.at_least.len() } else { 0 }
    }

    /// Clear what is behind the Filters button.
    fn clear_behind_button(&mut self) {
        self.categories.clear();
        self.legality = [true; 3];
        self.books.clear();
        self.at_least.clear();
    }

    /// Turn off what a chip shows.
    fn turn_off(&mut self, off: Off) {
        match off {
            Off::Legality => self.legality = [true; 3],
            Off::Books => self.books.clear(),
            Off::Category(i) => {
                if let Some(k) = self.categories.iter().nth(i).cloned() {
                    self.categories.remove(&k);
                }
            }
            Off::AtLeast(f) => {
                self.at_least.remove(f);
            }
        }
    }

    /// Legality option `i` clicked: none chosen (all shown) picks it
    /// alone; otherwise it toggles, and none or all left means all.
    fn pick_legality(&mut self, i: usize) {
        if self.legality == [true; 3] {
            self.legality = [false; 3];
            self.legality[i] = true;
        } else {
            self.legality[i] = !self.legality[i];
            if self.legality == [false; 3] {
                self.legality = [true; 3];
            }
        }
    }
}

/// Toggle `v` in a "shown; empty = all" set.
fn pick(set: &mut BTreeSet<String>, v: &str) {
    if !set.remove(v) {
        set.insert(v.to_owned());
    }
}

/// The records offered while buying for something.
#[derive(Debug, Clone, Hash)]
struct Only {
    /// What it is for, in the head ("Ammunition for Krime Calliope").
    label: String,
    /// Record ids, lower case.
    ids: BTreeSet<String>,
    /// The answer its records ask for (the weapon category of the
    /// ammunition), preset on each one picked.
    answer: Option<String>,
}

/// The rows for the current filters.
#[derive(Default)]
struct Rows {
    list: Vec<Row>,
    /// Records of the shown kinds in the character's books.
    total: usize,
    /// Matching the search but hidden by a filter.
    hidden: usize,
    /// Matching every other filter, by category and by book.
    categories: BTreeMap<String, usize>,
    books: BTreeMap<String, usize>,
}

/// The selected record with the current choices, applied to a copy.
struct Preview {
    sheet: Sheet,
    /// Creation: karma left after; career: karma after.
    karma: i32,
    /// Creation: the budget after (qualities' karma, free spells, power
    /// points).
    budget: Option<chargen::Budget>,
    /// Career: nuyen after; creation: nuyen left after.
    nuyen: f64,
    /// Why Add would be refused (career: not enough nuyen); the sheet is
    /// then the purchase's effect as if it were free.
    refused: Option<String>,
    /// A lifestyle's quality: what the lifestyle costs each month (week,
    /// day) before and after.
    monthly: Option<(f64, f64)>,
    /// The dice pools, skills and weapons it changes.
    pools: Vec<pool_diff::Line>,
}

/// A record kept for comparison, with the choices it was kept with
/// (rating, grade): the values that decide buying its kind.
#[derive(Debug, Clone)]
struct Compared {
    tag: &'static str,
    /// Its name, with the grade.
    name: String,
    rating: i32,
    stats: Vec<Stat>,
}

/// The catalog's state: one per character, for one item page.
pub struct Catalog {
    /// The page it is open on.
    pub(super) page: Page,
    slots: Vec<Slot>,
    search: String,
    filters: Filters,
    /// Adding into an item: the categories it takes (empty = any). Not a
    /// filter: what it cannot take is not offered, and the category
    /// filter picks among these from "All".
    scope: BTreeSet<String>,
    /// Buying for something (ammunition for a weapon): only these
    /// records are offered. Named over the list, where × leaves it.
    only: Option<Only>,
    selected: Option<(usize, usize)>,
    purchase: Purchase,
    /// Add whatever the availability (paid as usual); the item is marked.
    ignore_avail: bool,
    /// The GM's: the next add is hidden from the player.
    hidden: bool,
    /// Buy at the Black Market Pipeline's 10% off, where it applies (on
    /// until turned off for one purchase).
    black_market: bool,
    /// The bonus selections the selected record asks (the card asks the
    /// first), keyed by what they were worked out for.
    choices: Option<(u64, Vec<Choice>)>,
    /// The purchase card's height last frame (the results table gives
    /// its row that much).
    card_h: f32,
    preview: Option<(u64, Result<Preview, String>)>,
    compare: Vec<Compared>,
    rows: Option<(u64, Rows)>,
    /// Give the search field focus next frame.
    focus_search: bool,
    /// Scroll the selected row into view (moved with the arrow keys).
    scroll: bool,
    /// Scroll the purchase card into view (a row was clicked).
    scroll_card: bool,
    /// The location a group's "+" adds into: (guid, name).
    pub(super) location: Option<(String, String)>,
    /// The results as table rows, for the rows' key and the sort.
    table: Option<(u64, Vec<table::Row>)>,
    /// The item being bought into ("Adding into"): the catalog then
    /// sells the kinds it takes (`place::accepts`) instead of the page's
    /// own, and it is the purchase's parent.
    anchor: Option<String>,
    /// Why the selected record does not go into the anchor: (refusal,
    /// record, anchor).
    target_note: Option<(place::Misfit, String, String)>,
    /// What the target was last worked out for.
    retarget_key: u64,
    /// The custom items made here: (their record's id, what was given).
    /// Their records are in the slot's data (a copy), so the rows, the
    /// card and Add treat them as any record.
    customs: Vec<(String, items::custom::CustomSpec)>,
    /// A spell's options (Limited, Extended, Alchemical), for this one.
    spell: (bool, bool, bool),
    /// Bumped when a custom record changes (the rows are worked out again).
    custom_rev: u64,
    /// A custom item changed on the card: applied once the card is drawn
    /// (it holds the data the change replaces).
    custom_edit: Option<(usize, String, items::custom::CustomSpec)>,
    /// A custom item was just made: its name field takes the keys, its
    /// text selected, so what is typed next names it.
    focus_custom_name: bool,
}

impl Catalog {
    fn new(page: Page, tags: &[&str], on: &str, store: &chummer_core::data::DataStore) -> Option<Catalog> {
        let mut slots = Vec::new();
        for t in tags {
            let kind = *items::kind(t)?;
            let doc = store.doc(kind.file).ok()?;
            let grades = if matches!(kind.tag, "cyberware" | "bioware") { grades(&doc) } else { Vec::new() };
            let rated = data::records(&doc, kind.data_container, kind.data_item).iter().any(|r| rating_max(*r) > 0);
            slots.push(Slot { kind, doc, on: *t == on || (on == "cyberware" && kind.tag == "bioware"), grades, rated });
        }
        if !slots.iter().any(|s| s.on) {
            slots.first_mut()?.on = true;
        }
        Some(Catalog {
            page,
            slots,
            search: String::new(),
            filters: Filters { fits: true, ..Filters::none() },
            scope: BTreeSet::new(),
            only: None,
            selected: None,
            purchase: Purchase { qty: 1.0, cost_multiplier: 1.0, ..Default::default() },
            ignore_avail: false,
            hidden: false,
            black_market: true,
            choices: None,
            card_h: 160.0,
            preview: None,
            compare: Vec::new(),
            rows: None,
            focus_search: true,
            scroll: false,
            scroll_card: false,
            location: None,
            table: None,
            anchor: None,
            target_note: None,
            retarget_key: 0,
            customs: Vec::new(),
            spell: (false, false, false),
            custom_rev: 0,
            custom_edit: None,
            focus_custom_name: false,
        })
    }

    /// The container it adds into.
    pub(super) fn target(&self) -> Option<&str> {
        self.purchase.parent.as_deref()
    }

    /// Whether it sells kind `tag`.
    pub(super) fn sells(&self, tag: &str) -> bool {
        self.slots.iter().any(|s| s.kind.tag == tag)
    }

    /// The kinds it sells, in order.
    fn tags(&self) -> Vec<&'static str> {
        self.slots.iter().map(|s| s.kind.tag).collect()
    }

    /// The kind shown (the first, when several are).
    fn shown(&self) -> Option<&'static str> {
        self.slots.iter().find(|s| s.on).map(|s| s.kind.tag)
    }

    /// Sell the kinds `tags`, showing only `on` (else what a new catalog
    /// of them shows). New kinds start over: the search, the selection,
    /// the category filter and the comparison; another kind shown drops
    /// the selection and the category filter.
    fn set_kinds(&mut self, tags: &[&str], on: Option<&str>, store: &chummer_core::data::DataStore) {
        if self.tags() != tags {
            let Some(fresh) = Catalog::new(self.page, tags, on.unwrap_or(tags.first().copied().unwrap_or("")), store) else { return };
            self.slots = fresh.slots;
            self.search.clear();
            self.compare.clear();
            if let Some(on) = on {
                for s in self.slots.iter_mut() {
                    s.on = s.kind.tag == on;
                }
            }
            self.kind_changed();
        } else if let Some(on) = on {
            if self.slots.iter().any(|s| s.on != (s.kind.tag == on)) {
                for s in self.slots.iter_mut() {
                    s.on = s.kind.tag == on;
                }
                self.kind_changed();
            }
        }
    }

    fn kind_changed(&mut self) {
        self.selected = None;
        self.filters.categories.clear();
        self.scope.clear();
        self.preview = None;
        self.rows = None;
        self.table = None;
        self.choices = None;
        self.purchase.answer = None;
        self.purchase.rating = 0;
    }

    /// What the filters' words need, with the character's `essence`
    /// (formatted) and availability limit.
    fn filter_cx(&self) -> FilterCx<'static> {
        FilterCx {
            vehicles: self.slots.iter().any(|s| s.on && s.kind.tag == "vehicle"),
            file: self.slots.iter().find(|s| s.on).map_or("", |s| s.kind.file),
        }
    }

    fn ware(&self) -> bool {
        self.slots.iter().any(|s| s.on && !s.grades.is_empty())
    }

    /// The selected record's slot and element.
    fn record(&self) -> Option<(&Slot, Record<'_>)> {
        let (s, i) = self.selected?;
        let slot = self.slots.get(s)?;
        let rec = *data::records(&slot.doc, slot.kind.data_container, slot.kind.data_item).get(i)?;
        Some((slot, rec))
    }

    fn grade(&self, slot: &Slot) -> Option<Grade> {
        if slot.grades.is_empty() {
            return None;
        }
        let want = self.purchase.grade.as_deref().unwrap_or("Standard");
        slot.grades.iter().find(|g| g.name == want).or_else(|| slot.grades.iter().find(|g| g.name == "Standard")).cloned()
    }

    /// A new custom item of slot `si`'s kind: its record (every field at
    /// its default) put in the slot's data, selected, its card open.
    fn new_custom(&mut self, si: usize, lang: &Language) {
        let Some(slot) = self.slots.get(si) else { return };
        let (tag, item, container) = (slot.kind.tag, slot.kind.data_item, slot.kind.data_container);
        // In the category picked, else the first there is.
        let cat = self.filters.categories.iter().next().cloned().or_else(|| data::records(&slot.doc, container, item).iter().map(|r| r.category()).find(|c| !c.is_empty())).unwrap_or_default();
        let name = lang.tr_fmt("Custom {0}", &[&kind_noun(lang, slot.kind.label)]);
        let spec = items::custom::blank(tag, &name, &cat);
        let Ok(rec) = items::custom::record(tag, item, &spec) else { return };
        let id = rec.get("id");
        let doc = Arc::make_mut(&mut self.slots[si].doc);
        let Some(list) = doc.child_mut(container) else { return };
        list.push(rec);
        let index = data::records(&self.slots[si].doc, container, item).len() - 1;
        self.customs.push((id, spec));
        self.custom_rev += 1;
        self.rows = None;
        self.table = None;
        self.selected = None;
        self.select(si, index, 0);
        self.scroll_card = true;
        self.focus_custom_name = true;
    }

    /// What was given for the custom record `id`, if it is one.
    fn custom_spec(&self, id: &str) -> Option<&items::custom::CustomSpec> {
        self.customs.iter().find(|(i, _)| i.eq_ignore_ascii_case(id)).map(|(_, s)| s)
    }

    /// Change custom record `id` of slot `si` to `spec`: its record made
    /// again (same id, same place) when the spec is whole; the spec kept
    /// either way (the card says what is missing).
    fn set_custom(&mut self, si: usize, id: &str, spec: items::custom::CustomSpec) {
        let Some(slot) = self.slots.get(si) else { return };
        let (tag, item, container) = (slot.kind.tag, slot.kind.data_item, slot.kind.data_container);
        if let Ok(mut rec) = items::custom::record(tag, item, &spec) {
            rec.set_child_text("id", id);
            let doc = Arc::make_mut(&mut self.slots[si].doc);
            if let Some(list) = doc.child_mut(container) {
                if let Some(old) = list.elements_mut().find(|e| e.name == item && e.get_eq_ignore_case("id", id)) {
                    *old = rec;
                }
            }
            self.custom_rev += 1;
            self.rows = None;
            self.table = None;
            self.preview = None;
            self.choices = None;
        }
        if let Some(x) = self.customs.iter_mut().find(|(i, _)| i.eq_ignore_ascii_case(id)) {
            x.1 = spec;
        }
    }

    fn select(&mut self, slot: usize, index: usize, rating: i32) {
        if self.selected != Some((slot, index)) {
            self.selected = Some((slot, index));
            self.purchase.rating = rating;
            self.purchase.answer = self.only.as_ref().and_then(|o| o.answer.clone());
            self.choices = None;
        }
    }
}

/// `<grades>` of cyberware.xml/bioware.xml (with
/// their cost and availability).
fn grades(doc: &Element) -> Vec<Grade> {
    let num = |e: &Element, f: &str, d: f64| e.get(f).trim().parse::<f64>().unwrap_or(d);
    doc.child("grades")
        .map(|g| {
            g.children_named("grade")
                .filter(|e| e.child("hide").is_none() && e.get("name") != "None")
                .map(|e| Grade { name: e.get("name"), ess: num(e, "ess", 1.0), cost: num(e, "cost", 1.0), avail: num(e, "avail", 0.0) as i32 })
                .collect()
        })
        .unwrap_or_default()
}

/// A data expression ("Rating * 0.1") at `rating`.
fn eval_at(raw: &str, rating: i32, min: i32) -> Option<f64> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains("Variable") || raw.contains("Parent") || raw.contains("Gear") || raw.contains('{') {
        return None;
    }
    let s = expr::fixed_values(raw, rating).replace("MinRating", &min.to_string()).replace("Rating", &rating.to_string());
    if expr::needs_evaluation(&s) {
        expr::evaluate_num(&s).ok()
    } else {
        expr::parse_plain(&s)
    }
}

/// Availability of a record at `rating`, with the grade's modifier.
fn avail_at(r: Record<'_>, rating: i32, grade: Option<&Grade>) -> Option<Availability> {
    let raw = r.get("avail");
    if raw.trim().is_empty() || raw.contains("Gear") || raw.contains('{') {
        return None;
    }
    let mut a = Availability::parse(&raw, rating, r.el().get_i32("minrating").unwrap_or(0), &expr::NoAttributes);
    if let Some(g) = grade {
        a.value += g.avail;
    }
    Some(a)
}

fn legality_index(a: Option<&Availability>) -> usize {
    match a.map(|a| a.legality) {
        Some(Legality::Restricted) => 1,
        Some(Legality::Forbidden) => 2,
        _ => 0,
    }
}

/// The rating a record is shown and bought at: `want` within its range,
/// or its lowest (0 when it has none).
fn rating_for(r: Record<'_>, want: i32) -> i32 {
    let max = rating_max(r);
    let lowest = rating_default(r);
    if max == 0 {
        0
    } else if want > 0 {
        want.clamp(lowest, max)
    } else {
        lowest
    }
}

/// What the character has, by record id (or name), lowercase: (rating,
/// grade) of each.
/// Adding into a `target` (its guid): what is in it only, not the same
/// items in other vehicles, sensors or weapons.
fn owned_items(ch: &Character, sec: &chummer_core::sections::Section, target: Option<&str>) -> std::collections::HashMap<String, Vec<(i32, String)>> {
    let mut out: std::collections::HashMap<String, Vec<(i32, String)>> = std::collections::HashMap::new();
    fn walk(nodes: &[chummer_core::tree::ItemNode], out: &mut std::collections::HashMap<String, Vec<(i32, String)>>) {
        for n in nodes {
            if let chummer_core::tree::Entry::Item { el, .. } = &n.value {
                let id = el.get("sourceid");
                let key = if id.is_empty() { el.get("name") } else { id };
                out.entry(key.to_lowercase()).or_default().push((el.get_i32("rating").unwrap_or(0), el.get("grade")));
            }
            walk(&n.children, out);
        }
    }
    fn find<'a, 'b>(nodes: &'a [chummer_core::tree::ItemNode<'b>], guid: &str) -> Option<&'a chummer_core::tree::ItemNode<'b>> {
        nodes.iter().find_map(|n| match &n.value {
            chummer_core::tree::Entry::Item { el, .. } if el.get("guid").eq_ignore_ascii_case(guid) => Some(n),
            _ => find(&n.children, guid),
        })
    }
    let tree = chummer_core::tree::section_tree(&ch.doc, sec);
    match target {
        Some(g) => {
            if let Some(n) = find(&tree, g) {
                walk(&n.children, &mut out);
            }
        }
        None => walk(&tree, &mut out),
    }
    out
}

/// "Installed R2 · Alphaware", "Installed ×2".
fn owned_line(list: Option<&Vec<(i32, String)>>, lang: &Language) -> Option<String> {
    let list = list.filter(|l| !l.is_empty())?;
    if list.len() > 1 {
        return Some(lang.tr_fmt("Installed ×{0}", &[&list.len()]));
    }
    let (r, g) = &list[0];
    let mut s = if *r > 0 { lang.tr_fmt("Installed R{0}", &[r]) } else { lang.tr("Installed") };
    if !g.is_empty() && g != "Standard" && g != "None" {
        s = format!("{s} ({g})");
    }
    Some(s)
}

/// Whether a record of kind `tag` is one to buy: weapon mounts by their
/// size (the other `weaponmount` records are a mount's options).
fn listed(tag: &str, r: Record<'_>) -> bool {
    // The data's "Custom Item" (a name and a price) gives way to "Make a
    // custom gear…" (R15); items bought with it still load.
    if tag == "gear" && r.name() == "Custom Item" {
        return false;
    }
    tag != "weaponmount" || r.category() == "Size"
}

/// The names of the kinds an item takes, for the "Adding into" switch:
/// "Mods", "Weapon mounts", "Gear"…
pub(super) fn into_label(lang: &Language, parent: &str, tag: &str, label: &str) -> String {
    let en = match (parent, tag) {
        ("gear", "gear") => "Plugins",
        (_, "gear") => "Gear",
        (_, "mod") => "Mods",
        (_, "weaponmount") => "Weapon mounts",
        (_, "accessory") => "Accessories",
        (_, "lifestylequality") => "Lifestyle qualities",
        (_, "armormod") => "Armor mods",
        ("weapon", "weapon") => "Underbarrel weapons",
        (_, "weapon") => "Weapons",
        (_, "cyberware") => "Cyberware",
        (_, "bioware") => "Bioware",
        _ => label,
    };
    lang.tr(en)
}

fn hash_of(v: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

impl CharacterView {
    /// Open the catalog from the page (its strip or its switch): adding
    /// into the selected item when it takes anything (in the kind `tag`
    /// when it takes that), as if it had been selected with the catalog
    /// open; else at the top level, in `tag`.
    pub(crate) fn ws_open_catalog_here(&mut self, page: Page, tag: &str) {
        self.ws_open_catalog(page, tag);
        let container = super::ws_items::page_container(page);
        let Some(g) = self.item_editor.as_ref().map(|(g, _)| g.clone()).filter(|g| place::root_container(&self.doc, g) == Some(container)) else { return };
        let prefer = place::accepts(&self.doc, &self.store, &g).iter().find(|k| k.tag == tag).map(|k| k.tag);
        self.ws_catalog_into(page, &g, prefer);
    }

    /// Open the inline catalog on `page` for kind `tag` (of the page's
    /// kinds), at the top level.
    pub(crate) fn ws_open_catalog(&mut self, page: Page, tag: &str) {
        let container = super::ws_items::page_container(page);
        let kinds = page_kinds(container);
        let tags: Vec<&str> = if !kinds.contains(&tag) { vec![tag] } else { kinds.to_vec() };
        self.ws_gear.catalog = Catalog::new(page, &tags, tag, &self.store);
        self.ws_gear.focus_catalog = true;
        if let Some(v) = self.ws_gear.visit.as_mut() {
            v.folded = false;
        }
    }

    /// "Buy ammunition…" of a weapon: the Gear page's catalog, offering
    /// only what the weapon fires, the weapon category preset.
    pub(crate) fn ws_buy_ammo(&mut self, b: crate::play_ui::BuyAmmo, lang: &Language) {
        match &b.vehicle {
            // A weapon on a vehicle reloads from the vehicle's gear: the
            // Vehicles page, buying gear into it.
            Some(v) => {
                let page = (super::Tab::Vehicles, 0);
                self.ws_go(crate::workspace::Section::Page(super::Tab::Vehicles));
                self.ws_open_catalog(page, "vehicle");
                self.item_editor = Some((v.clone(), crate::item_editor::ItemEditor));
                self.ws_gear.scroll_to = Some(v.clone());
                if !self.ws_catalog_into(page, v, Some("gear")) {
                    return;
                }
            }
            None => {
                self.ws_go(crate::workspace::Section::Gear(0));
                self.ws_open_catalog((super::Tab::StreetGear, 0), "gear");
            }
        }
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            c.only = Some(Only { label: lang.tr_fmt("Ammunition for {0}", &[&b.weapon]), ids: b.ids.iter().map(|i| i.to_lowercase()).collect(), answer: Some(b.category).filter(|a| !a.is_empty()) });
            // Ammunition is not bought into the selected item.
            c.filters.categories.clear();
        }
    }

    /// Go to the page that buys `tag` items and open its catalog at the
    /// record `id` (searched by its `name`). False when there is no such
    /// page or record.
    pub(crate) fn ws_buy_record(&mut self, tag: &str, id: &str, name: &str) -> bool {
        let (section, page) = match tag {
            "gear" => (crate::workspace::Section::Gear(0), (super::Tab::StreetGear, 0)),
            "armor" => (crate::workspace::Section::Gear(1), (super::Tab::StreetGear, 1)),
            "weapon" => (crate::workspace::Section::Gear(2), (super::Tab::StreetGear, 2)),
            "drug" => (crate::workspace::Section::Gear(3), (super::Tab::StreetGear, 3)),
            "lifestyle" => (crate::workspace::Section::Gear(4), (super::Tab::StreetGear, 4)),
            "cyberware" | "bioware" => (crate::workspace::Section::Page(super::Tab::Cyberware), (super::Tab::Cyberware, 0)),
            "vehicle" => (crate::workspace::Section::Page(super::Tab::Vehicles), (super::Tab::Vehicles, 0)),
            _ => return false,
        };
        self.ws_go(section);
        self.ws_open_catalog(page, tag);
        let Some(c) = self.ws_gear.catalog.as_mut() else { return false };
        c.search = name.to_owned();
        c.rows = None;
        let found = c.slots.iter().enumerate().find(|(_, s)| s.kind.tag == tag).and_then(|(si, s)| {
            let recs = data::records(&s.doc, s.kind.data_container, s.kind.data_item);
            recs.iter().position(|r| r.id().eq_ignore_ascii_case(id)).map(|i| (si, i, rating_for(recs[i], 0)))
        });
        if let Some((si, i, rating)) = found {
            c.select(si, i, rating);
            c.scroll = true;
        }
        true
    }

    /// The catalog has a record selected and is on the page shown.
    pub(crate) fn ws_catalog_has_selection(&self) -> bool {
        self.ws_gear.catalog.as_ref().is_some_and(|c| c.selected.is_some() && self.ws_catalog_page(self.tab) == Some(c.page))
    }

    /// A weapon's value the data gives as a formula ("({STR}+2)P"),
    /// worked out for this character as the inventory shows it; `None`
    /// for a plain value.
    fn ws_worked(&self, slot: &Slot, r: Record<'_>, rating: i32, field: &str) -> Option<String> {
        if slot.kind.tag != "weapon" || !matches!(field, "damage" | "ap" | "accuracy") || !r.get(field).contains('{') {
            return None;
        }
        let w = items::weapon::weapon_element(&slot.doc, r, items::weapon::WeaponSpec { rating, ..Default::default() });
        let s = self.weapon_stats(&w, true);
        Some(match field {
            "damage" => s.damage,
            "ap" => s.ap,
            _ => s.accuracy.to_string(),
        })
    }

    /// The keys go to the inventory, not to the catalog's search.
    pub(crate) fn ws_catalog_hand_back(&mut self) {
        self.ws_gear.focus_catalog = false;
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            c.focus_search = false;
        }
    }

    /// The nuyen the character can spend: nuyen left while creating.
    fn ws_nuyen_now(&self) -> f64 {
        self.budget.as_ref().map_or(self.doc.nuyen, |b| b.nuyen_left())
    }

    fn ws_max_avail(&self) -> Option<i32> {
        (!self.doc.created).then(|| self.avail_limit.as_ref().map_or(12, |l| l.value)).filter(|m| *m > 0)
    }

    /// Recompute the rows when the filters or the character changed.
    fn ws_catalog_rows(&mut self, lang: &Language) {
        let _s = crate::trace::span("catalog rows");
        let Some(c) = self.ws_gear.catalog.as_ref() else { return };
        let key = hash_of((
            &c.search,
            &c.filters,
            &c.scope,
            &c.only,
            c.slots.iter().map(|s| (s.kind.tag, s.on)).collect::<Vec<_>>(),
            &c.purchase.grade,
            &c.purchase.parent,
            &c.anchor,
            self.doc.revision(),
            &lang.code,
            c.custom_rev,
        ));
        if c.rows.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let books = self.settings.as_ref().map(|s| s.books()).unwrap_or_default();
        let max_avail = self.ws_max_avail();
        let essence = self.sheet.essence;
        let nuyen = self.ws_nuyen_now();
        let check = Check { ch: &self.doc, sheet: &self.sheet, ignore_quality: None };
        let several = c.slots.iter().filter(|s| s.on).count() > 1;
        let needle = c.search.trim().to_lowercase();
        let owned = owned_items(&self.doc, &super::ws_items::section_of(c.page), c.purchase.parent.as_deref());
        // The target: what fits it sorts first.
        let vrules = self.doc.vehicle_rules();
        let host = c.purchase.parent.as_ref().and_then(|g| place::Host::of(&self.doc, &self.store, g)).map(|h| h.with_rules(&vrules));
        let target_name = host.as_ref().map(|h| super::display_name(&super::ws_items::section_of(c.page), &h.el, lang)).unwrap_or_default();
        let enforce = self.settings.as_ref().is_none_or(|s| s.flag("enforcecapacity"));
        let f = &c.filters;
        let mut out = Rows::default();
        // The kind's own columns are the first kind's shown (the table's
        // head): a row of another kind fills them from its own record.
        let head = c.slots.iter().find(|s| s.on).map_or("gear", |s| s.kind.tag);
        for (si, slot) in c.slots.iter().enumerate() {
            let grade = c.grade(slot);
            let cols: Vec<&str> = kind_columns(head).iter().map(|(_, f)| *f).filter(|f| !matches!(*f, "avail" | "cost" | "ess" | "rating")).collect();
            let kind_label = lang.tr(slot.kind.label);
            for (i, r) in data::records(&slot.doc, slot.kind.data_container, slot.kind.data_item).into_iter().enumerate() {
                // A custom item made here shows whatever the filters (it
                // is what the player is making).
                let mine = items::custom::is_custom(r.el());
                if r.hidden() || (!mine && ((!books.is_empty() && !r.source().is_empty() && !books.contains(&r.source())) || !listed(slot.kind.tag, r))) {
                    continue;
                }
                if !slot.on {
                    continue;
                }
                let category = r.category();
                // What the target cannot take is not offered at all.
                if !mine && !c.scope.is_empty() && !c.scope.contains(&category) {
                    continue;
                }
                if !mine && matches!(slot.kind.tag, "cyberware" | "bioware") && host.as_ref().is_some_and(|h| matches!(h.takes(slot.kind.tag, r.el(), None, 0, false, false), Err(place::Misfit::Required))) {
                    continue;
                }
                if c.only.as_ref().is_some_and(|o| !o.ids.contains(&r.id().to_lowercase())) {
                    continue;
                }
                out.total += 1;
                let name = lang.data_name(slot.kind.file, &r.id(), &r.name());
                let shown_category = if category.is_empty() { String::new() } else { lang.data_name(slot.kind.file, "", &category) };
                let rank = if needle.is_empty() {
                    0
                } else {
                    let lower = name.to_lowercase();
                    if lower.starts_with(&needle) {
                        0
                    } else if lower.contains(&needle) {
                        1
                    } else if crate::combo::matches(&name, &needle) || crate::combo::matches(&r.name(), &needle) || crate::combo::matches(&shown_category, &needle) {
                        2
                    } else {
                        continue;
                    }
                };
                let rating = rating_for(r, 0);
                let min = r.el().get_i32("minrating").unwrap_or(0);
                // With the character's Availability improvements for it, as
                // the bought item will total it (`items::avail`).
                let avail = avail_at(r, rating, grade.as_ref()).map(|mut a| {
                    a.value = (a.value + expr::standard_round(self.doc.improvements.val("Availability", Some(&r.id())))).max(0);
                    a
                });
                // With the house rule's restricted / forbidden multiplier.
                let legal_mult = match (self.settings.as_ref(), avail.as_ref()) {
                    (Some(st), Some(a)) => items::legality_cost_multiplier(st, a.legality),
                    _ => 1.0,
                };
                let cost = preview_cost(r, &Purchase { rating, qty: 1.0, cost_multiplier: 1.0, ..Default::default() }).map(|v| v * grade.as_ref().map_or(1.0, |g| g.cost) * legal_mult);
                // A lifestyle's points pay for some: free there.
                let cost = match host.as_ref().filter(|_| slot.kind.tag == "lifestylequality") {
                    Some(h) if items::lifestyle::quality_free_in(&h.el, r) => Some(0.0),
                    _ => cost,
                };
                // As the installed ware will count it: the grade and what
                // the character's qualities do to ware's essence.
                let ess = if slot.grades.is_empty() {
                    None
                } else {
                    eval_at(&r.get("ess"), rating, min).map(|v| {
                        let (less, times) = if r.get("forcegrade") == "None" { (0.0, 1.0) } else { calc::ware_ess_factors(&self.doc, slot.kind.tag == "bioware", category == "Basic") };
                        calc::round_essence(v * ((grade.as_ref().map_or(1.0, |g| g.ess) - less) * times).max(0.0), &self.rules)
                    })
                };
                let mut why = unavailable_reasons(slot.kind.tag, r, &check, 0);
                let over = match (max_avail, &avail) {
                    (Some(m), Some(a)) if !a.add_to_parent && a.value > m => Some(lang.tr_fmt("Avail {0} over limit {1}", &[&a.to_string(), &m])),
                    _ => None,
                };
                // Filters (counted as hidden).
                let mut hide = !mine && !f.legality[legality_index(avail.as_ref())];
                hide |= !mine && f.fits && (over.is_some() || ess.is_some_and(|e| e > essence) || !why.is_empty());
                hide |= !mine && f.affordable && cost.is_some_and(|v| v > nuyen);
                // Vehicle stats at least (a stat it lacks counts as 0).
                hide |= slot.kind.tag == "vehicle" && f.at_least.iter().any(|(k, m)| first_num(&r.get(k)).unwrap_or(0.0) < f64::from(*m));
                // Each category counts what every other filter lets
                // through, and so does each book.
                let source = r.source();
                let book_ok = mine || f.books.is_empty() || f.books.contains(&source);
                let cat_ok = mine || f.categories.is_empty() || f.categories.contains(&category);
                if !hide && book_ok {
                    *out.categories.entry(category.clone()).or_default() += 1;
                }
                if !hide && cat_ok {
                    *out.books.entry(source).or_default() += 1;
                }
                if hide || !book_ok || !cat_ok {
                    out.hidden += 1;
                    continue;
                }
                let is_over = over.is_some();
                if let Some(o) = over {
                    why.push(o);
                }
                // What fits the target: the purchase rules, free capacity at
                // the rating shown (`items::place`).
                let fits = match host.as_ref().map(|h| h.takes(slot.kind.tag, r.el(), None, rating, enforce, false)) {
                    Some(Err(m)) => {
                        why.insert(0, super::ws_inventory::misfit_text(lang, &m, &name, &target_name));
                        false
                    }
                    _ => true,
                };
                let owned = owned_line(owned.get(&r.id().to_lowercase()).or_else(|| owned.get(&r.name().to_lowercase())), lang);
                // The kind and its category, the category only when it says
                // more ("Armor", not "Armor · Armor").
                let same = shown_category.trim().to_lowercase().trim_end_matches('s') == kind_label.trim().to_lowercase().trim_end_matches('s');
                // One priced as a share of the lifestyle has no nuyen cost.
                let shown_category = match r.el().get_f64("multiplier").filter(|m| *m != 0.0 && slot.kind.tag == "lifestylequality") {
                    Some(m) => format!("{shown_category} ({})", lang.tr_fmt("{0}% cost", &[&percent(m)])),
                    None => shown_category,
                };
                let sub = if several && same {
                    kind_label.clone()
                } else if several {
                    if shown_category.is_empty() { kind_label.clone() } else { format!("{kind_label} ({shown_category})") }
                } else {
                    shown_category
                };
                // Slots at the rating shown, not their formula; a weapon's
                // Strength in its damage worked out, the formula on hover.
                let mut formulas = Vec::new();
                let extra = cols
                    .iter()
                    .enumerate()
                    .map(|(k, f)| match *f {
                        "slots" => match rated_value(&r.get(f), rating, min) {
                            Ok(v) => v.map(chummer_core::improvement::fmt_num).unwrap_or_default(),
                            // Short for the column; the card says "By vehicle".
                            Err(()) => lang.tr("Varies"),
                        },
                        // What it holds ("4") and takes ("[2]"), at the rating.
                        "capacity" | "armorcapacity" => capacity_text(&r.get(f), rating),
                        _ => match self.ws_worked(slot, r, rating, f) {
                            Some(v) => {
                                formulas.push((k, r.get(f)));
                                v
                            }
                            None => column_text(f, r, lang),
                        },
                    })
                    .collect();
                let device = if slot.kind.tag == "gear" { items::gear::device_rating(r.el(), rating) } else { None };
                out.list.push(Row { slot: si, index: i, name, sub, rating, rating_max: rating_max(r), device, ess, avail, cost, extra, formulas, source: SourceRef::of(r.el()), find: crate::knowledge_ui::Find::record("", &r.id(), &r.name()), why, over: is_over, rank, owned, fits, mine });
            }
        }
        out.list.sort_by_key(|r| r.rank);
        // What fits the target first; the custom items made here before all.
        out.list.sort_by_key(|r| !r.fits);
        out.list.sort_by_key(|r| !r.mine);
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            c.rows = Some((key, out));
        }
    }

    /// The catalog panel in `rect`: its head, the search with the kind
    /// switch, the active filters as chips (all of them behind Filters),
    /// what is listed (all, or only what fits a target), the results and the key hints. `stacked`: above
    /// the inventory (one-line rows); `fold`: the inspector is folded
    /// away, so the selected row opens its details strip. Returns true if
    /// the character changed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ws_catalog_panel(&mut self, ui: &mut egui::Ui, rect: egui::Rect, stacked: bool, fold: bool, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> bool {
        self.ws_catalog_retarget();
        self.ws_catalog_rows(lang);
        let _ = fold;
        self.ws_catalog_choices(engine);
        self.ws_catalog_preview(engine);
        let ws = theme::ws(ui);
        let mut changed = false;
        let mut close = false;
        let mut add: Option<bool> = None;
        // Keys, before the search field takes them: arrows move, Enter
        // adds (and hands the keys to the inventory), Shift+Enter adds and
        // stays, Esc closes.
        let prefs = crate::prefs::Catalog::get(ui.ctx());
        let search_id = egui::Id::new("ws_catalog_search");
        let search_focused = ui.ctx().memory(|m| m.has_focus(search_id));
        let free = (self.ws_gear.focus_catalog && widgets::keys_free(ui.ctx())) || search_focused;
        if free && !ui.ctx().is_popup_open() {
            use egui::{Key, Modifiers};
            let (down, up, enter_stay, enter, esc) = ui.input_mut(|i| {
                (
                    i.consume_key(Modifiers::NONE, Key::ArrowDown),
                    i.consume_key(Modifiers::NONE, Key::ArrowUp),
                    i.consume_key(Modifiers::SHIFT, Key::Enter),
                    i.consume_key(Modifiers::NONE, Key::Enter),
                    i.consume_key(Modifiers::NONE, Key::Escape),
                )
            });
            if down || up {
                self.ws_catalog_step(if down { 1 } else { -1 });
            }
            if (enter || enter_stay) && self.ws_catalog_has_selection() {
                add = Some(enter);
            }
            // Esc closes it; when it is always open, it first drops what
            // the list is for, then gives the keys to the inventory.
            if esc && !(prefs.always && self.ws_item_page(self.tab).is_some()) {
                close = true;
            } else if esc {
                ui.memory_mut(|m| m.surrender_focus(search_id));
                if self.ws_catalog_limit(lang).is_some() {
                    self.ws_catalog_everything();
                } else {
                    self.ws_catalog_hand_back();
                }
            }
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut child;
        ui.painter().rect(rect, CornerRadius::same(6), ws.raised, egui::Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        let inner = rect.shrink(1.0);
        ui.set_clip_rect(inner.intersect(ui.clip_rect()));
        // (A click between its controls is not one on the page's ground.)
        ui.interact(rect, egui::Id::new("ws_catalog_ground"), Sense::click());
        if ui.rect_contains_pointer(inner) && ui.input(|i| i.pointer.any_pressed()) {
            self.ws_gear.focus_catalog = true;
        }
        // Head.
        let mut filters_button: Option<egui::Response> = None;
        let n_filters = self.ws_gear.catalog.as_ref().map_or(0, |c| c.filters.behind_button(c.filter_cx().vehicles));
        let head = egui::Rect::from_min_size(inner.min, egui::vec2(inner.width(), 36.0));
        ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(head.left(), head.bottom() - 1.0), egui::vec2(head.width(), 1.0)), CornerRadius::ZERO, ws.divider);
        {
            let Some(c) = self.ws_gear.catalog.as_mut() else { return false };
            let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(head.shrink2(egui::vec2(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            hu.spacing_mut().item_spacing.x = 8.0;
            hu.label(icons::icon(icons::STOREFRONT, 15.0, ws.accent));
            hu.label(widgets::title(&lang.tr("Catalog"), &ws));
            let kinds: Vec<String> = c.slots.iter().filter(|s| s.on || c.anchor.is_none()).map(|s| lang.tr(s.kind.label)).collect();
            hu.add(egui::Label::new(RichText::new(kinds.join(" & ")).size(11.0).color(ws.muted)).truncate());
            hu.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // Back into its strip: down (under a narrow page's
                // inventory) or to its side (beside a wide one's).
                let glyph = match (stacked, prefs.left) {
                    (true, _) => icons::CARET_DOWN,
                    (_, true) => icons::CARET_DOUBLE_LEFT,
                    _ => icons::CARET_DOUBLE_RIGHT,
                };
                let tip = if prefs.always { lang.tr("Fold the catalog away here") } else { lang.tr("Close the catalog (Esc)") };
                if widgets::icon_button(ui, glyph, 22.0).on_hover_text(tip).clicked() {
                    close = true;
                }
                let n = n_filters;
                let label = if n > 0 { format!("{} {n}", lang.tr("Filters")) } else { lang.tr("Filters") };
                let r = widgets::button(ui, Some(icons::FUNNEL_SIMPLE), &label, if n > 0 { Look::Secondary } else { Look::Ghost }, 24.0);
                filters_button = Some(r.on_hover_text(lang.tr("Legality, books and more")));
            });
        }
        let body = egui::Rect::from_min_max(egui::pos2(inner.left() + 10.0, head.bottom() + 8.0), egui::pos2(inner.right() - 10.0, inner.bottom()));
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        bu.spacing_mut().item_spacing.y = 8.0;
        self.ws_catalog_search(&mut bu, lang);
        self.ws_catalog_chips(&mut bu, lang);
        // The rarer filters, in a popup from the head's button.
        if let Some(r) = &filters_button {
            let screen = ui.ctx().content_rect();
            let width = (screen.width() - 32.0).clamp(380.0, 700.0);
            let height = (screen.bottom() - r.rect.bottom() - 80.0).clamp(220.0, 560.0);
            egui::Popup::menu(r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).width(width).show(|ui| {
                ui.set_width(width);
                self.ws_catalog_filters(ui, height, lang);
            });
        }
        // Results, then the key hints.
        let hints_h = 30.0;
        let rest = bu.available_rect_before_wrap();
        // What the list holds: on a line of its own, always there, so the
        // list keeps its place when a target comes and goes.
        let line = egui::Rect::from_min_size(egui::pos2(inner.left(), rest.top()), egui::vec2(inner.width(), 30.0));
        self.ws_catalog_listed(ui, line, lang);
        let results = egui::Rect::from_min_max(egui::pos2(inner.left(), line.bottom()), egui::pos2(inner.right(), inner.bottom() - hints_h));
        let mut ru = ui.new_child(egui::UiBuilder::new().max_rect(results).layout(egui::Layout::top_down(egui::Align::Min)));
        ru.painter().rect_filled(egui::Rect::from_min_size(results.min, egui::vec2(results.width(), 1.0)), CornerRadius::ZERO, ws.divider);
        if let Some(a) = self.ws_catalog_results(&mut ru, results.height(), stacked, engine, lang, pdfs, status) {
            add = Some(a);
        }
        let hints = egui::Rect::from_min_max(egui::pos2(inner.left(), inner.bottom() - hints_h), inner.max);
        // Part of the card: its surface, a divider above (R35).
        ui.painter().rect_filled(egui::Rect::from_min_size(hints.min, egui::vec2(hints.width(), 1.0)), CornerRadius::ZERO, ws.divider);
        // The key hints, as many as fit.
        let row = hints.shrink2(egui::vec2(10.0, 0.0));
        let left = row;
        let mut hu = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::left_to_right(egui::Align::Center)));
        hu.set_clip_rect(left.intersect(ui.clip_rect()));
        hu.spacing_mut().item_spacing.x = 5.0;
        let target = self.ws_gear.catalog.as_ref().and_then(|c| c.target()).and_then(|g| edit::find(&self.doc, g)).map(|e| e.get("name"));
        let enter = match &target {
            Some(t) => lang.tr_fmt("add into {0}", &[t]),
            None => lang.tr("add"),
        };
        let tab_to = if self.ws_gear.catalog.as_ref().is_some_and(|c| self.ws_item_page(c.page.0).is_some()) { lang.tr("to the inventory") } else { lang.tr("to the page") };
        for (k, t) in [("Enter", enter), ("Shift+Enter", lang.tr("add, keep focus")), ("Tab", tab_to)] {
            let need = hu.painter().layout_no_wrap(format!("{k}  {t}"), egui::FontId::proportional(11.0), ws.muted).size().x + 26.0;
            if hu.available_width() < need {
                break;
            }
            widgets::kbd(&mut hu, k);
            hu.label(RichText::new(t).size(11.0).color(ws.muted));
            hu.add_space(6.0);
        }
        if let Some(to_inventory) = add {
            let added = self.ws_catalog_add(lang, status, to_inventory);
            if added && to_inventory {
                // The keys go to the inventory, where the new row is.
                ui.memory_mut(|m| m.surrender_focus(search_id));
            }
            changed |= added;
        }
        if close {
            self.ws_gear.catalog = None;
            self.ws_gear.focus_catalog = false;
            if let Some(v) = self.ws_gear.visit.as_mut() {
                v.folded = true;
            }
        }
        changed
    }

    /// Move the selection `by` rows.
    fn ws_catalog_step(&mut self, by: i32) {
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let Some((_, rows)) = &c.rows else { return };
        if rows.list.is_empty() {
            return;
        }
        let at = c.selected.and_then(|s| rows.list.iter().position(|r| (r.slot, r.index) == s));
        let next = match at {
            Some(i) => (i as i32 + by).clamp(0, rows.list.len() as i32 - 1) as usize,
            None => 0,
        };
        let r = &rows.list[next];
        let (slot, index, rating) = (r.slot, r.index, r.rating);
        c.select(slot, index, rating);
        c.scroll = true;
    }

    /// The filters behind the head's Filters button, in a popup of a
    /// fixed size (it fits the window; long lists scroll in their
    /// column): the categories on the left (found by typing, ticked with
    /// what each would show); on the right the least each vehicle stat
    /// must be, the legality (a chain of switches) and the books. Each
    /// list's "All" is a pill by its heading: on while nothing is picked.
    fn ws_catalog_filters(&mut self, ui: &mut egui::Ui, height: f32, lang: &Language) {
        let ws = theme::ws(ui);
        let book_names: BTreeMap<String, String> = chummer_core::sources::book_list(&self.store).into_iter().map(|b| (b.code, b.name)).collect();
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let cx = c.filter_cx();
        let vehicles = cx.vehicles;
        let any = c.filters.behind_button(vehicles) > 0;
        // The categories and books listed: every one the other filters let
        // through, and the chosen ones even when nothing in them does.
        let (row_cats, row_books) = c.rows.as_ref().map_or_else(Default::default, |(_, r)| (r.categories.clone(), r.books.clone()));
        let (head, ware, page) = (c.shown().unwrap_or("gear"), c.ware(), c.page);
        let f = &mut c.filters;
        let mut cats: Vec<(String, String, usize)> = row_cats.iter().map(|(k, n)| (k.clone(), *n)).chain(f.categories.iter().filter(|k| !row_cats.contains_key(*k)).map(|k| (k.clone(), 0))).map(|(k, n)| (if k.is_empty() { lang.tr("Other") } else { lang.data_name(cx.file, "", &k) }, k, n)).collect();
        cats.sort_by_key(|a| a.0.to_lowercase());
        let mut books: Vec<(String, usize)> = row_books.iter().map(|(k, n)| (k.clone(), *n)).chain(f.books.iter().filter(|k| !row_books.contains_key(*k)).map(|k| (k.clone(), 0))).collect();
        books.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

        ui.spacing_mut().item_spacing = egui::vec2(6.0, 2.0);
        ui.horizontal(|ui| {
            ui.set_height(26.0);
            ui.label(icons::icon(icons::FUNNEL, 14.0, ws.muted));
            ui.label(widgets::title(&lang.tr("Filters"), &ws));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add_enabled_ui(any, |ui| widgets::button(ui, None, &lang.tr("Clear all"), Look::Ghost, 22.0)).inner;
                if r.on_hover_text(lang.tr("Show every category, legality, book and value")).clicked() {
                    f.clear_behind_button();
                }
            });
        });
        ui.add_space(6.0);
        let body = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), height));
        ui.allocate_rect(body, Sense::hover());
        // A heading with its "All" pill; true when the pill is clicked.
        let heading = |ui: &mut egui::Ui, t: &str, pill: &str, on: bool| -> bool {
            let mut hit = false;
            ui.horizontal(|ui| {
                ui.set_height(22.0);
                ui.label(RichText::new(t.to_uppercase()).size(10.5).strong().color(ws.muted));
                ui.add_space(2.0);
                hit = widgets::all_pill(ui, pill, on).clicked();
            });
            ui.add_space(4.0);
            hit
        };

        // Left: the categories.
        let show_cats = cats.len() > 1 || !f.categories.is_empty();
        let left_w = if show_cats { (body.width() * 0.42).clamp(200.0, 280.0) } else { 0.0 };
        if show_cats {
            let left = egui::Rect::from_min_size(body.min, egui::vec2(left_w, height));
            ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(left.right() + 8.0, body.top()), egui::vec2(1.0, height)), CornerRadius::ZERO, ws.divider);
            let mut lu = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Min)));
            let ui = &mut lu;
            ui.spacing_mut().item_spacing.y = 0.0;
            if heading(ui, &lang.tr("Category"), &lang.tr("All"), f.categories.is_empty()) {
                f.categories.clear();
            }
            let find_id = egui::Id::new("ws_catalog_category_find");
            let mut find: String = ui.data(|d| d.get_temp(find_id)).unwrap_or_default();
            widgets::text_field(ui, &mut find, &lang.tr("Find a category"), left_w);
            ui.add_space(4.0);
            let needle = find.trim().to_lowercase();
            ui.data_mut(|d| d.insert_temp(find_id, find));
            let list_h = ui.available_height();
            egui::ScrollArea::vertical().id_salt("ws_catalog_cat_list").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                let mut shown = 0;
                for (label, k, n) in &cats {
                    let on = f.categories.contains(k);
                    if !on && !needle.is_empty() && !label.to_lowercase().contains(&needle) && !crate::combo::matches(label, &needle) {
                        continue;
                    }
                    shown += 1;
                    if option_row(ui, on, label, None, Some(*n), false).clicked() {
                        pick(&mut f.categories, k);
                    }
                }
                if shown == 0 {
                    ui.label(RichText::new(lang.tr("No category matches")).size(11.5).color(ws.muted));
                }
            });
        }

        // Right: stats, legality, books.
        let right = egui::Rect::from_min_max(egui::pos2(body.left() + if show_cats { left_w + 17.0 } else { 0.0 }, body.top()), body.max);
        let mut ru = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::top_down(egui::Align::Min)));
        let ui = &mut ru;
        ui.spacing_mut().item_spacing.y = 0.0;
        if vehicles {
            if heading(ui, &lang.tr("Stats at least"), &lang.tr("Any"), f.at_least.is_empty()) {
                f.at_least.clear();
            }
            // Two to a line.
            let cell_w = ((right.width() - 12.0) / 2.0).floor();
            for pair in VEHICLE_STATS.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (field, label) in pair {
                        ui.allocate_ui_with_layout(egui::vec2(cell_w, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.set_width(cell_w);
                            ui.label(RichText::new(lang.tr(label)).size(12.5).color(ws.text));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mut v = f.at_least.get(field).copied().unwrap_or(0);
                                widgets::num_stepper(ui, ("ws_catalog_at_least", *field), &mut v, 0, 50, &lang.tr("Lower"), &lang.tr("Higher"));
                                if v > 0 {
                                    f.at_least.insert(field, v);
                                } else {
                                    f.at_least.remove(field);
                                }
                            });
                        });
                    }
                });
            }
            ui.add_space(8.0);
        }
        // Sort by a value of the kind shown: the catalog's columns may be
        // too narrow to show it (R23: the way stays open).
        {
            let sort_id = table::table_id(("ws_catalog", page.0 as u8, page.1, head));
            let sort_now = table::sort_of(ui.ctx(), sort_id);
            // "Best match" is the pill by the heading.
            let mut opts: Vec<(Option<(String, bool)>, String)> = Vec::new();
            let extra = kind_columns(head).iter().filter(|(_, f)| !matches!(*f, "avail" | "cost" | "ess" | "rating"));
            for (k, (h, field)) in extra.enumerate().take(EXTRA_KEYS.len()) {
                // Words are not sorted by size.
                if matches!(*field, "mode" | "ammo" | "category" | "type" | "mount" | "range" | "target" | "limit" | "levels" | "action" | "duration" | "fv") {
                    continue;
                }
                let label = VEHICLE_STATS.iter().find(|(f, _)| f == field).map_or(*h, |(_, l)| *l);
                // AP: the most negative first.
                let opt = if *field == "ap" { (true, "{0}, lowest first") } else { (false, "{0}, highest first") };
                opts.push((Some((EXTRA_KEYS[k].to_owned(), opt.0)), lang.tr_fmt(opt.1, &[&lang.tr(label)])));
            }
            if ware {
                opts.push((Some(("ess".to_owned(), true)), lang.tr("Essence, lowest first")));
            }
            opts.push((Some(("avail".to_owned(), true)), lang.tr("Availability, lowest first")));
            opts.push((Some(("cost".to_owned(), true)), lang.tr("Cost, lowest first")));
            if heading(ui, &lang.tr("Sort by"), &lang.tr("Best match"), sort_now.is_none()) {
                table::set_sort(ui.ctx(), sort_id, None);
            }
            let cur = match &sort_now {
                None => lang.tr("Choose a value"),
                Some(_) => opts.iter().find(|(s, _)| *s == sort_now).map_or_else(|| lang.tr("By column"), |(_, l)| l.clone()),
            };
            // A submenu: a combo box would close the popup.
            ui.menu_button(format!("{cur}  {}", icons::CARET_DOWN), |ui| {
                for (sv, label) in &opts {
                    if ui.selectable_label(sort_now == *sv, label).clicked() {
                        table::set_sort(ui.ctx(), sort_id, sv.clone());
                        ui.close();
                    }
                }
            });
            ui.add_space(12.0);
        }
        let every = f.legality == [true; 3];
        if heading(ui, &lang.tr("Legality"), &lang.tr("All"), every) {
            f.legality = [true; 3];
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let mut on = [0, 1, 2].map(|i| !every && f.legality[i]);
            let was = on;
            let [a, b, d] = &mut on;
            let mut parts = [
                widgets::InbuiltSwitch { on: a, glyph: icons::SEAL_CHECK, tip: lang.tr("Show legal items"), usable: true },
                widgets::InbuiltSwitch { on: b, glyph: icons::IDENTIFICATION_CARD, tip: lang.tr("Show restricted items (they need a license)"), usable: true },
                widgets::InbuiltSwitch { on: d, glyph: icons::PROHIBIT, tip: lang.tr("Show forbidden items"), usable: true },
            ];
            let labels = [lang.tr("Legal"), lang.tr("Restricted"), lang.tr("Forbidden")];
            widgets::switch_chain(ui, &mut parts, &labels, 28.0);
            if let Some(i) = (0..3).find(|i| on[*i] != was[*i]) {
                f.pick_legality(i);
            }
        });
        if books.len() > 1 || !f.books.is_empty() {
            ui.add_space(12.0);
            if heading(ui, &lang.tr("Books"), &lang.tr("All"), f.books.is_empty()) {
                f.books.clear();
            }
            let list_h = ui.available_height();
            egui::ScrollArea::vertical().id_salt("ws_catalog_book_list").max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                for (b, n) in &books {
                    let label = match book_names.get(b) {
                        Some(name) => format!("{name} ({b})"),
                        None => b.clone(),
                    };
                    if option_row(ui, f.books.contains(b), &label, None, Some(*n), false).clicked() {
                        pick(&mut f.books, b);
                    }
                }
            });
        }
    }
}

/// An option in a filter list: a check box (or a radio dot for one of
/// several), its label, an optional line under it and a count on the right.
fn option_row(ui: &mut egui::Ui, on: bool, label: &str, detail: Option<&str>, count: Option<usize>, radio: bool) -> egui::Response {
    let ws = theme::ws(ui);
    let w = ui.available_width();
    let count_g = count.map(|n| ui.painter().layout_no_wrap(n.to_string(), FontId::proportional(11.0), ws.muted));
    let count_w = count_g.as_ref().map_or(0.0, |g| g.size().x + 10.0);
    let text_x = 10.0 + 14.0 + 8.0;
    let room = (w - text_x - count_w - 8.0).max(40.0);
    let name = ui.painter().layout(label.to_owned(), FontId::proportional(12.5), ws.text, room);
    let sub = detail.map(|d| ui.painter().layout(d.to_owned(), FontId::proportional(11.0), ws.muted, room));
    let h = (6.0 + name.size().y + sub.as_ref().map_or(0.0, |g| g.size().y + 1.0) + 6.0).max(26.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::same(5), ws.hover);
        }
        let top = rect.top() + 6.0;
        let b = egui::Rect::from_min_size(egui::pos2(rect.left() + 10.0, top + (name.size().y - 14.0) / 2.0), egui::vec2(14.0, 14.0));
        let border = if on || resp.hovered() { ws.primary } else { ws.control };
        if radio {
            ui.painter().circle(b.center(), 7.0, ws.well, egui::Stroke::new(1.0_f32, border));
            if on {
                ui.painter().circle_filled(b.center(), 4.0, ws.primary);
            }
        } else {
            ui.painter().rect(b, CornerRadius::same(3), if on { ws.primary } else { ws.well }, egui::Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
            if on {
                icons::paint(ui.painter(), b, icons::CHECK, 11.0, ws.on_primary);
            }
        }
        let x = rect.left() + text_x;
        let nh = name.size().y;
        ui.painter().galley(egui::pos2(x, top), name, ws.text);
        if let Some(g) = sub {
            ui.painter().galley(egui::pos2(x, top + nh + 1.0), g, ws.muted);
        }
        if let Some(g) = count_g {
            let gw = g.size();
            ui.painter().galley(egui::pos2(rect.right() - 8.0 - gw.x, top + (nh - gw.y) / 2.0), g, ws.muted);
        }
    }
    resp
}

/// Apply the purchase to a copy of the character and compute its sheet
/// (and, while creating, the nuyen left).
/// `before` is the character's current sheet, for the dice pools.
/// The command that adds a record of kind `tag`: `AddSpell` for a spell
/// (with its options, `spell`: Limited, Extended, Alchemical), else
/// `AddItem`.
/// With `hidden`, the GM's add the player isn't told of.
fn add_command(tag: &str, rec: &Element, p: Purchase, spell: (bool, bool, bool), hidden: bool) -> Command {
    if hidden {
        let spell = (tag == "spell").then(|| items::magic::spell::SpellOptions { limited: spell.0, extended: spell.1, alchemical: spell.2, free_bonus: true, ..Default::default() });
        return Command::AddHidden { tag: tag.to_owned(), record: RecordRef::of(Record(rec)), purchase: p, spell, hint: String::new() };
    }
    if tag == "spell" {
        let options = items::magic::spell::SpellOptions { limited: spell.0, extended: spell.1, alchemical: spell.2, free_bonus: p.free, ..Default::default() };
        return Command::AddSpell { record: RecordRef::of(Record(rec)), answer: p.answer, options };
    }
    Command::AddItem { tag: tag.to_owned(), record: RecordRef::of(Record(rec)), purchase: p }
}

#[allow(clippy::too_many_arguments)]
fn preview(ch: &Character, before: &Sheet, settings: Option<&chummer_core::settings::CharacterSettings>, engine: &Engine, tag: &str, rec: &Element, p: &Purchase, spell: (bool, bool, bool)) -> Result<Preview, String> {
    let mut copy = ch.clone();
    let store = engine.store_for_character(&copy);
    let parent = p.parent.clone();
    let mut p = p.clone();
    if p.answer.is_none() {
        // Preview with the first choice a bonus selection offers.
        let choices = items::choices(tag, &copy, &store, Record(rec), &p);
        if let Some(first) = choices.first().and_then(|c| c.options.first()) {
            p.answer = Some(first.clone());
        }
    }
    let cmd = |p: Purchase| add_command(tag, rec, p, spell, false);
    let mut refused = None;
    if let Err(e) = command::apply(&mut copy, engine, &Envelope::new(cmd(p.clone()), 0, 0, "")) {
        // Show what it would do anyway (a refused career purchase).
        let free = Purchase { free: true, ..p };
        command::apply(&mut copy, engine, &Envelope::new(cmd(free), 0, 0, "")).map_err(|_| e.reason.clone())?;
        refused = Some(e.reason);
    }
    let rules = engine.rules_for(&copy);
    let sheet = calc::compute(&copy, &rules, Some(&store), Some(&engine.catalog));
    let budget = match (settings, copy.created) {
        (Some(st), false) => Some(chargen::budget_with(&copy, &sheet, &rules, st, Some(&store))),
        _ => None,
    };
    let nuyen = budget.as_ref().map_or(copy.nuyen, chargen::Budget::nuyen_left);
    let karma = budget.as_ref().map_or(copy.karma, chargen::Budget::karma_left);
    let pools = pool_diff::diff((ch, before), (&copy, &sheet));
    let monthly = parent.as_deref().filter(|_| tag == "lifestylequality").and_then(|g| {
        let cost = |ch: &Character| edit::find(ch, g).map(|l| items::lifestyle::monthly_cost(ch, l));
        cost(ch).zip(cost(&copy))
    });
    Ok(Preview { monthly, sheet, karma, budget, nuyen, refused, pools })
}

/// Attributes the preview compares.
const ATTRIBUTES: &[&str] = &["BOD", "AGI", "REA", "STR", "CHA", "INT", "LOG", "WIL", "EDG", "MAG", "RES", "DEP"];

impl CharacterView {
    /// The search field with its two switches (Fits this build,
    /// Affordable) and, for pages with several kinds, the kind switch
    /// (All / Cyberware / Bioware).
    fn ws_catalog_search(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let into = self.ws_catalog_into_kinds(lang);
        let max_avail = self.ws_max_avail();
        let essence = format::essence(self.sheet.essence, self.rules.essence_decimals);
        let nuyen = format::nuyen(self.ws_nuyen_now());
        let mut switch: Option<&'static str> = None;
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let shown = c.shown().unwrap_or("");
        let total = c.rows.as_ref().map_or(0, |(_, r)| r.total);
        let kinds: Vec<String> = c.slots.iter().filter(|s| s.on).map(|s| kind_noun(lang, s.kind.label)).collect();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // One switch, in one place: the kinds sold, or (adding into
                // an item) the kinds it takes.
                if !into.is_empty() {
                    let items: Vec<(&str, &str)> = into.iter().map(|(_, l)| (l.as_str(), "")).collect();
                    let cur = into.iter().position(|(t, _)| *t == shown).unwrap_or(0);
                    if let Some(i) = widgets::segmented(ui, &items, cur, 28.0) {
                        if i != cur {
                            switch = Some(into[i].0);
                        }
                    }
                } else if c.slots.len() > 1 && c.anchor.is_none() {
                    let labels: Vec<String> = std::iter::once(lang.tr("All")).chain(c.slots.iter().map(|s| short_kind(lang, s.kind.label))).collect();
                    let items: Vec<(&str, &str)> = labels.iter().map(|l| (l.as_str(), "")).collect();
                    let on: Vec<usize> = (0..c.slots.len()).filter(|i| c.slots[*i].on).collect();
                    let cur = if on.len() == 1 { on[0] + 1 } else { 0 };
                    if let Some(i) = widgets::segmented(ui, &items, cur, 28.0) {
                        for (k, s) in c.slots.iter_mut().enumerate() {
                            s.on = i == 0 || k + 1 == i;
                        }
                        c.selected = None;
                    }
                }
                // The switches, joined to the field's right side.
                let ware = c.ware();
                let mut fits_tip = vec![lang.tr("Fits this build: hide what this character cannot take now")];
                if let Some(m) = max_avail {
                    fits_tip.push(lang.tr_fmt("Availability {0} or less", &[&m]));
                }
                if ware {
                    fits_tip.push(lang.tr_fmt("Essence {0} or less", &[&essence]));
                }
                fits_tip.push(lang.tr("Its requirements met"));
                // Affordable: only for what costs nuyen.
                let priced = c.slots.iter().any(|s| s.on && goods(s.kind.tag));
                let mut parts = vec![widgets::InbuiltSwitch { on: &mut c.filters.fits, glyph: icons::USER_CHECK, tip: fits_tip.join("\n"), usable: true }];
                if priced {
                    parts.push(widgets::InbuiltSwitch { on: &mut c.filters.affordable, glyph: icons::COINS, tip: lang.tr_fmt("Affordable: hide what costs more than the {0} there is", &[&nuyen]), usable: true });
                }
                ui.spacing_mut().item_spacing.x = 0.0;
                // As tall as the field they are joined to (measured on
                // the last frame).
                let h_id = egui::Id::new("ws_catalog_search_h");
                let h: f32 = ui.data(|d| d.get_temp(h_id)).unwrap_or(30.0);
                widgets::inbuilt_switches(ui, &mut parts, h);
                let field_w = ui.available_width();
                let field = egui::Frame::new().fill(ws.well).stroke(egui::Stroke::new(1.0_f32, ws.control)).corner_radius(CornerRadius { nw: 5, sw: 5, ne: 0, se: 0 }).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                    ui.set_width((field_w - 18.0).max(0.0));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.label(icons::icon(icons::MAGNIFYING_GLASS, 13.0, ws.muted));
                        let hint = if total > 0 { lang.tr_fmt("Search {0} {1}", &[&total, &kinds.join(" / ")]) } else { lang.tr_fmt("Search {0}", &[&kinds.join(" / ")]) };
                        let r = ui.add(egui::TextEdit::singleline(&mut c.search).id(egui::Id::new("ws_catalog_search")).frame(false).hint_text(hint).desired_width(f32::INFINITY));
                        if c.focus_search {
                            r.request_focus();
                            c.focus_search = false;
                        }
                    });
                });
                ui.data_mut(|d| d.insert_temp(h_id, field.response.rect.height()));
                // A click anywhere on the field (the icon, the margin) types in it.
                if ui.interact(field.response.rect, egui::Id::new("ws_catalog_search_frame"), Sense::click()).clicked() {
                    ui.memory_mut(|m| m.request_focus(egui::Id::new("ws_catalog_search")));
                }
            });
        });
        if let (Some(t), Some(a)) = (switch, c.anchor.clone()) {
            let page = c.page;
            self.ws_remember_into_kind(&a, t);
            self.ws_catalog_into(page, &a, Some(t));
        }
    }

    /// What the filters behind the Filters button are set to, as chips
    /// (× turns one off). Nothing when nothing is set.
    fn ws_catalog_chips(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let chips = c.filters.active(&c.filter_cx(), lang);
        if chips.is_empty() {
            return;
        }
        let mut drop = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            for (text, off) in &chips {
                if chip_x(ui, text, &ws) {
                    drop = Some(*off);
                }
            }
        });
        if let Some(off) = drop {
            c.filters.turn_off(off);
        }
    }

    /// What the catalog is limited to or buys into, if anything: its icon
    /// and the words for it.
    fn ws_catalog_limit(&self, lang: &Language) -> Option<(&'static str, String)> {
        let c = self.ws_gear.catalog.as_ref()?;
        if let Some(o) = &c.only {
            return Some((icons::CROSSHAIR, lang.tr_fmt("Only {0}", &[&o.label])));
        }
        if let Some(e) = c.target().and_then(|g| edit::find(&self.doc, g)) {
            let name = super::display_name(&super::ws_items::section_of(c.page), e, lang);
            return Some((kind_icon(edit::tag_of(e)), lang.tr_fmt("Only what fits {0}", &[&name])));
        }
        c.location.as_ref().map(|(_, n)| (icons::FOLDER_OPEN, lang.tr_fmt("Buying into {0}", &[n])))
    }

    /// Everything the page sells again: no target, no place, no weapon to
    /// buy ammunition for. (An owned item stays selected.)
    fn ws_catalog_everything(&mut self) {
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            if c.only.take().is_some() {
                c.purchase.answer = None;
            }
        }
        self.ws_catalog_leave_into();
    }

    /// The line over the results: how many are listed, and when the list
    /// is limited to what fits an item (or buys into a place), that, in
    /// the accent colour, with the way back to everything.
    fn ws_catalog_listed(&mut self, ui: &mut egui::Ui, rect: egui::Rect, lang: &Language) {
        let ws = theme::ws(ui);
        let Some(c) = self.ws_gear.catalog.as_ref() else { return };
        let (shown, total, hidden) = c.rows.as_ref().map_or((0, 0, 0), |(_, r)| (r.list.len(), r.total, r.hidden));
        let limited = c.only.is_some() || c.target().is_some();
        let of = lang.tr_fmt("{0} of {1}", &[&shown, &total]);
        let hides = lang.tr_fmt("{0} hidden by filters", &[&hidden]);
        let caption = widgets::font(widgets::Role::Caption);
        let row = rect.shrink2(egui::vec2(table::INSET, 0.0));
        let limit = self.ws_catalog_limit(lang);
        // The change shows: the line lights up as the target comes.
        let lit = crate::workspace::controls::animate(ui.ctx(), "ws_catalog_limit", limit.is_some(), 0.18);
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 1.0)), CornerRadius::ZERO, ws.divider);
        if lit > 0.0 {
            let band = egui::Rect::from_min_max(rect.min + egui::vec2(0.0, 1.0), rect.max);
            ui.painter().rect_filled(band, CornerRadius::ZERO, ws.primary.gamma_multiply(0.30 * lit));
        }
        let mid = rect.center().y.round();
        let Some((glyph, text)) = limit else {
            let t = if hidden > 0 { format!("{of} ({hides})") } else { of };
            ui.painter().text(egui::pos2(row.left(), mid), egui::Align2::LEFT_CENTER, t, caption, ws.muted);
            return;
        };
        // From the right: the way out, the count; the words get the rest.
        let all = if limited { lang.tr("Show everything") } else { lang.tr("No location") };
        let bold = widgets::bold(12.5);
        let (text_w, of_w) = (widgets::text_width(ui, &text, &bold), widgets::text_width(ui, &of, &caption));
        let full = widgets::button_width(ui, Some(icons::X), &all, 22.0);
        let whole = 20.0 + text_w + 10.0 + of_w + 6.0 + full <= row.width() + 6.0;
        let w = if whole { full } else { 22.0 };
        // (The button's own padding hangs over the text inset.)
        let at = egui::Rect::from_min_max(egui::pos2(row.right() + 6.0 - w, mid - 11.0), egui::pos2(row.right() + 6.0, mid + 11.0));
        let mut bu = ui.new_child(egui::UiBuilder::new().id_salt("ws_catalog_all").max_rect(at).layout(egui::Layout::left_to_right(egui::Align::Center)));
        bu.spacing_mut().interact_size.y = 22.0;
        let r = if whole { widgets::button(&mut bu, Some(icons::X), &all, Look::Ghost, 22.0) } else { widgets::icon_button(&mut bu, icons::X, 22.0) };
        let tip = if limited { lang.tr("Show everything this page sells, not only what fits") } else { lang.tr("Buy without putting it in this location") };
        let everything = r.on_hover_text(if whole { tip } else { format!("{all}\n{tip}") }).clicked();
        let p = ui.painter();
        icons::paint(p, egui::Rect::from_center_size(egui::pos2(row.left() + 7.0, mid), egui::vec2(14.0, 14.0)), glyph, 14.0, ws.accent);
        let count = p.text(egui::pos2(at.left() - 6.0, mid), egui::Align2::RIGHT_CENTER, &of, caption, ws.muted);
        let room = count.left() - 10.0 - row.left() - 20.0;
        let fitted = widgets::fit_text(ui, &text, &bold, room + 0.5);
        let cut = fitted != text;
        let said = ui.painter().text(egui::pos2(row.left() + 20.0, mid), egui::Align2::LEFT_CENTER, fitted, bold, ws.text);
        if cut {
            ui.interact(said, egui::Id::new("ws_catalog_limit_text"), Sense::hover()).on_hover_text(&text);
        }
        if hidden > 0 {
            ui.interact(count, egui::Id::new("ws_catalog_limit_count"), Sense::hover()).on_hover_text(hides);
        }
        if everything {
            self.ws_catalog_everything();
        }
    }

    /// The kinds the item bought into takes, with their labels (none
    /// when it takes one only).
    fn ws_catalog_into_kinds(&self, lang: &Language) -> Vec<(&'static str, String)> {
        let Some(c) = self.ws_gear.catalog.as_ref() else { return Vec::new() };
        let Some(a) = c.anchor.as_deref() else { return Vec::new() };
        let Some(t) = c.target().filter(|t| t.eq_ignore_ascii_case(a)).and_then(|g| edit::find(&self.doc, g)) else { return Vec::new() };
        let ptag = edit::tag_of(t);
        let v: Vec<(&'static str, String)> = place::accepts(&self.doc, &self.store, a).into_iter().map(|k| (k.tag, into_label(lang, ptag, k.tag, k.label))).collect();
        if v.len() > 1 { v } else { Vec::new() }
    }

    /// An inventory row was selected: when the item takes other items,
    /// the catalog adds into it ([`Self::ws_catalog_into`]); else it adds
    /// at the top level, in the page's own kinds.
    pub(crate) fn ws_catalog_target(&mut self, page: Page, guid: &str) {
        if self.ws_gear.catalog.as_ref().is_none_or(|c| c.page != page) {
            return;
        }
        // The record stays selected (for the target); the inspector shows
        // the item.
        if !self.ws_catalog_into(page, guid, None) {
            self.ws_catalog_leave_into();
        }
    }

    /// Add into `guid`: the catalog sells the kinds it takes, showing
    /// `prefer`, else the kind last chosen for items of its type this
    /// session, else the most natural one (`place::accepts` order), with
    /// the categories it takes as the category filter. Returns false
    /// when it takes nothing (the catalog is left as it was).
    pub(crate) fn ws_catalog_into(&mut self, page: Page, guid: &str, prefer: Option<&str>) -> bool {
        let accepted = place::accepts(&self.doc, &self.store, guid);
        if accepted.is_empty() {
            return false;
        }
        let item_tag = edit::find(&self.doc, guid).map(|e| edit::tag_of(e).to_owned()).unwrap_or_default();
        let has = |t: &str| accepted.iter().any(|a| a.tag == t);
        let remembered = self.ws_gear.into_kinds.get(&item_tag).copied();
        let want = prefer.filter(|t| has(t)).or(remembered.filter(|t| has(t))).unwrap_or(accepted[0].tag);
        let tags: Vec<&str> = accepted.iter().map(|a| a.tag).collect();
        let cats = accepted.iter().find(|a| a.tag == want).map(|a| a.categories.clone()).unwrap_or_default();
        let store = self.store.clone();
        let Some(c) = self.ws_gear.catalog.as_mut().filter(|c| c.page == page) else { return false };
        let fresh = c.anchor.as_deref().is_none_or(|a| !a.eq_ignore_ascii_case(guid)) || c.shown() != Some(want);
        c.set_kinds(&tags, Some(want), &store);
        if fresh {
            // The categories it takes, as the data spells them: the scope;
            // the category filter starts from "All" of them.
            c.filters.categories.clear();
            c.scope.clear();
            if let Some(slot) = c.slots.iter().find(|s| s.on) {
                let recs = data::records(&slot.doc, slot.kind.data_container, slot.kind.data_item);
                for w in &cats {
                    if let Some(r) = recs.iter().find(|r| r.category().eq_ignore_ascii_case(w)) {
                        c.scope.insert(r.category());
                    }
                }
            }
        }
        c.anchor = Some(guid.to_owned());
        c.purchase.parent = Some(guid.to_owned());
        c.location = None;
        c.target_note = None;
        c.retarget_key = 0;
        true
    }

    /// Stop adding into an item: the top level, in the page's own kinds.
    pub(crate) fn ws_catalog_leave_into(&mut self) {
        let store = self.store.clone();
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let tags = page_kinds(super::ws_items::page_container(c.page));
        c.scope.clear();
        if c.anchor.take().is_some() && !tags.is_empty() {
            c.set_kinds(tags, None, &store);
            c.filters.categories.clear();
        } else if c.slots.iter().all(|s| !s.on || parent_of(s.kind.tag).is_some()) {
            // A kind that needs a container: back to the page's own kind.
            for (i, s) in c.slots.iter_mut().enumerate() {
                s.on = i == 0;
            }
            c.selected = None;
        }
        c.purchase.parent = None;
        c.location = None;
        c.target_note = None;
    }

    /// Remember the kind chosen for adding into items like `guid`.
    pub(crate) fn ws_remember_into_kind(&mut self, guid: &str, tag: &'static str) {
        if let Some(e) = edit::find(&self.doc, guid) {
            self.ws_gear.into_kinds.insert(edit::tag_of(e).to_owned(), tag);
        }
    }

    /// Add into `guid` from its inspector's "Add …" or the inventory's
    /// hint: open the catalog on the page when it is closed, select the
    /// item and switch the catalog to kind `prefer` (remembered).
    pub(crate) fn ws_add_into(&mut self, page: Page, guid: &str, prefer: Option<&'static str>) {
        if self.ws_gear.catalog.as_ref().is_none_or(|c| c.page != page) {
            let Some(first) = page_kinds(super::ws_items::page_container(page)).first() else { return };
            self.ws_open_catalog(page, first);
        }
        if self.item_editor.as_ref().is_none_or(|(g, _)| g != guid) {
            self.item_editor = Some((guid.to_owned(), crate::item_editor::ItemEditor));
        }
        if let Some(t) = prefer {
            self.ws_remember_into_kind(guid, t);
        }
        self.ws_catalog_into(page, guid, prefer);
        self.ws_gear.focus_catalog = true;
    }

    /// A group's "+": add into location `loc` (its guid).
    pub(crate) fn ws_catalog_set_location(&mut self, loc: Option<String>, _lang: &Language) {
        let names: Vec<(String, String)> = {
            let Some(c) = self.ws_gear.catalog.as_ref() else { return };
            let container = super::ws_items::page_container(c.page);
            let tag = page_kinds(container).first().copied().unwrap_or("");
            let lc = match tag {
                "gear" => "gearlocations",
                "armor" => "armorlocations",
                "weapon" => "weaponlocations",
                "vehicle" => "vehiclelocations",
                _ => "",
            };
            self.doc.doc.child(lc).map(|l| l.children_named("location").map(|e| (e.get("guid"), e.get("name"))).collect()).unwrap_or_default()
        };
        let loc = loc.and_then(|g| names.into_iter().find(|(lg, _)| *lg == g));
        if loc.is_some() {
            self.ws_catalog_leave_into();
        }
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        c.location = loc;
    }

    /// Whether the selected record goes into the anchor (at the chosen
    /// rating): the reason in the target bar when it does not (Add then
    /// refuses it). An anchor that is gone ends adding into it.
    pub(crate) fn ws_catalog_retarget(&mut self) {
        let enforce = self.settings.as_ref().is_none_or(|s| s.flag("enforcecapacity"));
        let Some(c) = self.ws_gear.catalog.as_ref() else { return };
        let Some(anchor) = c.anchor.clone() else { return };
        let key = hash_of((&anchor, c.selected, c.purchase.rating, self.doc.revision()));
        if c.retarget_key == key {
            return;
        }
        let Some(names) = edit::find(&self.doc, &anchor).map(|e| e.get("name")) else {
            self.ws_catalog_leave_into();
            return;
        };
        // What it takes can change with what is in it: a cybergun with its
        // gun in takes no other, and does again once it is out.
        let takes: Vec<&str> = place::accepts(&self.doc, &self.store, &anchor).iter().map(|a| a.tag).collect();
        let (page, shown, sells) = (c.page, c.shown(), c.tags());
        if takes.is_empty() {
            self.ws_catalog_leave_into();
            return;
        }
        if shown.is_some_and(|s| !takes.contains(&s)) || takes.iter().any(|t| !sells.contains(t)) {
            self.ws_catalog_into(page, &anchor, shown);
        }
        let Some(c) = self.ws_gear.catalog.as_ref() else { return };
        let record = c.record().map(|(slot, r)| (slot.kind.tag, r.el().clone(), r.name()));
        let rating = c.purchase.rating;
        let fit = record.as_ref().map(|(tag, rec, _)| place::Host::of(&self.doc, &self.store, &anchor).map_or(Err(place::Misfit::Missing), |h| h.with_rules(&self.doc.vehicle_rules()).takes(tag, rec, None, rating, enforce, false)));
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        c.retarget_key = key;
        c.target_note = match (fit, record) {
            (Some(Err(m)), Some((_, _, n))) => Some((m, n, names)),
            _ => None,
        };
    }

    /// The catalog's target container (tests).
    #[cfg(test)]
    pub(crate) fn ws_catalog_target_guid(&self) -> Option<String> {
        self.ws_gear.catalog.as_ref().and_then(|c| c.target().map(str::to_owned))
    }

    /// The kinds the catalog sells and the one it shows (tests).
    #[cfg(test)]
    pub(crate) fn ws_catalog_kinds(&self) -> (Vec<&'static str>, Option<&'static str>) {
        self.ws_gear.catalog.as_ref().map_or((Vec::new(), None), |c| (c.tags(), c.shown()))
    }

    /// The sheet after the catalog's picked record is added (on the page
    /// shown), for the attribute radar's before → after.
    pub(crate) fn ws_catalog_preview_sheet(&self) -> Option<&Sheet> {
        let c = self.ws_gear.catalog.as_ref()?;
        if self.ws_catalog_page(self.tab) != Some(c.page) {
            return None;
        }
        c.preview.as_ref().and_then(|(_, p)| p.as_ref().ok()).map(|p| &p.sheet)
    }

    /// The selected record's preview after the purchase, for the budget
    /// strip.
    pub(crate) fn ws_catalog_preview_after(&self) -> Option<After> {
        let c = self.ws_gear.catalog.as_ref()?;
        if self.ws_catalog_page(self.tab) != Some(c.page) {
            return None;
        }
        let (slot, r) = c.record()?;
        let (_, Ok(p)) = c.preview.as_ref()? else { return None };
        let name = r.name();
        let what = if c.purchase.rating > 0 && rating_max(r) > 0 { format!("{name} {}", c.purchase.rating) } else { name };
        let _ = slot;
        Some(After { essence: p.sheet.essence, nuyen: p.nuyen, karma: p.karma, what })
    }

    /// The results as table rows (kept until the rows or the sort change).
    fn ws_catalog_table_rows(&mut self, cols: &[Col], sort: Option<(String, bool)>, stacked: bool, lang: &Language) {
        let device_tip = lang.tr("Device rating");
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let Some((rows_key, rows)) = &c.rows else { return };
        let key = hash_of((rows_key, &sort, stacked, cols.len(), &lang.code));
        if c.table.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let col = |k: &str| cols.iter().position(|c| c.key == k);
        let mut out: Vec<table::Row> = rows
            .list
            .iter()
            .map(|r| {
                let tag = c.slots.get(r.slot).map_or("gear", |s| s.kind.tag);
                let mut cells = vec![Cell::default(); cols.len() - 1];
                let mut set = |k: &str, cell: Cell| {
                    if let Some(i) = col(k) {
                        cells[i - 1] = cell;
                    }
                };
                // The range it comes in; the card's stepper picks one.
                set("rating", match (r.rating, r.rating_max) {
                    // A commlink, a deck: its Device Rating.
                    (_, 0) if r.device.is_some() => {
                        let d = r.device.unwrap_or(0);
                        Cell::num(d.to_string(), Some(d as f64)).tip(device_tip.clone())
                    }
                    (_, 0) => Cell::text("—").tone(Tone::Muted),
                    (lo, hi) if hi > lo => Cell::num(format!("{lo}–{hi}"), Some(hi as f64)),
                    (lo, _) => Cell::num(lo.to_string(), Some(lo as f64)),
                });
                set("ess", r.ess.map_or_else(|| Cell::text("—").tone(Tone::Muted), |e| Cell::num(format!("{e:.2}"), Some(e))));
                let over = r.over || r.avail.as_ref().is_some_and(|a| a.legality == Legality::Forbidden);
                set("avail", r.avail.as_ref().map_or_else(|| Cell::text("—").tone(Tone::Muted), |a| Cell::num(a.to_string(), Some(a.value as f64)).tone(if over { Tone::Warn } else { Tone::Normal })));
                set("cost", r.cost.map_or_else(|| Cell::text("—").tone(Tone::Muted), |v| Cell::num(format::nuyen(v), Some(v))));
                set("source", r.source.as_ref().map_or_else(Cell::default, |s| Cell::text(format!("{} {}", s.book, s.page)).tone(Tone::Muted).edit(table::Edit::Book { src: s.clone(), find: r.find.clone() })));
                for (k, v) in r.extra.iter().enumerate() {
                    if let Some(i) = cols.iter().position(|c| c.key == EXTRA_KEYS.get(k).copied().unwrap_or("")) {
                        let cell = Cell::num(minus(v), first_num(v));
                        cells[i - 1] = match r.formulas.iter().find(|(f, _)| *f == k) {
                            Some((_, raw)) => cell.tip(raw.clone()),
                            None => cell,
                        };
                    }
                }
                let sub = match &r.owned {
                    Some(o) => Tag { text: o.clone(), tone: Tone::Teal, chip: false, icon: Some(icons::CHECK) },
                    None => Tag::text(r.sub.clone(), Tone::Muted),
                };
                // (Without a second line the name is centred.)
                let sub = Some(sub).filter(|s| !s.text.is_empty());
                let (sub, tags) = if stacked { (None, sub.into_iter().collect()) } else { (sub, vec![]) };
                table::Row::new(
                    format!("{}:{}", r.slot, r.index),
                    RowData {
                        kind: RowKind::Item,
                        name: r.name.clone(),
                        icon: Some(kind_icon(tag)),
                        tags,
                        sub,
                        cells,
                        dim: r.why.first().cloned(),
                        hover: if r.why.len() > 1 { r.why.join("\n") } else { String::new() },
                        selectable: true,
                        ..Default::default()
                    },
                )
            })
            .collect();
        if let Some((k, asc)) = &sort {
            if let Some(i) = col(k) {
                table::sort_tree(&mut out, i, *asc);
            }
        }
        c.table = Some((key, out));
    }

    /// The results table. Returns `Some(to_inventory)` when a row asks to
    /// be added (double click: add and stay).
    #[allow(clippy::too_many_arguments)]
    fn ws_catalog_results(&mut self, ui: &mut egui::Ui, height: f32, stacked: bool, engine: &Arc<Engine>, lang: &Language, pdfs: &SourcebookLibrary, status: &mut Status) -> Option<bool> {
        let (cols, salt) = {
            let c = self.ws_gear.catalog.as_ref()?;
            let first = c.slots.iter().find(|s| s.on).map(|s| s.kind.tag).unwrap_or("gear");
            let extra: Vec<(&str, &str)> = kind_columns(first).iter().filter(|(_, f)| !matches!(*f, "avail" | "cost" | "ess" | "rating")).copied().collect();
            let mut cols = vec![Col::name(lang.tr("Name"))];
            // Only where something shown has a rating (not a column of
            // "—" for vehicles).
            if c.slots.iter().any(|s| s.on && s.rated) {
                cols.push(Col::new("rating", "R").px(40.0).num().prio(70));
            }
            let many = extra.len() > 4;
            for (k, (h, f)) in extra.iter().enumerate().take(EXTRA_KEYS.len()) {
                // Vehicles: handling, speed and seats stay longest on a
                // narrow page.
                let prio = match *f {
                    "handling" => 30,
                    "speed" => 29,
                    "seats" => 28,
                    _ => 20 - k as u8,
                };
                let col = Col::new(EXTRA_KEYS[k], lang.tr(h)).px(if many { 46.0 } else { 52.0 }).prio(prio);
                cols.push(if many { col.num() } else { col.mono() });
            }
            if c.ware() {
                cols.push(Col::new("ess", lang.tr("Ess")).px(40.0).num().prio(80));
            }
            // Karma and points are the kind's own columns.
            if goods(first) {
                if has_avail(first) {
                    cols.push(Col::new("avail", lang.tr("Avail")).px(40.0).num().prio(60));
                }
                cols.push(Col::new("cost", lang.tr("Cost")).px(72.0).num().prio(90));
            }
            cols.push(Col::new("source", lang.tr("Source")).px(60.0).prio(55));
            (cols, ("ws_catalog", c.page.0 as u8, c.page.1, first))
        };
        let id = table::table_id(salt);
        let sort = table::sort_of(ui.ctx(), id);
        self.ws_catalog_table_rows(&cols, sort, stacked, lang);
        let limit = self.ws_catalog_limit(lang);
        let c = self.ws_gear.catalog.as_mut()?;
        let (key, mut rows) = c.table.take()?;
        // "Custom …" first, for each kind shown that has custom items
        // (while the search is empty or asks for it).
        let needle = c.search.trim().to_lowercase();
        let pinned: Vec<table::Row> = c
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.on && items::custom::has_custom(s.kind.tag) && c.only.is_none())
            .filter(|_| needle.is_empty() || lang.tr("Custom").to_lowercase().contains(&needle) || "custom".contains(&needle))
            .map(|(si, s)| {
                table::Row::new(
                    format!("custom:{si}"),
                    RowData {
                        kind: RowKind::Item,
                        name: lang.tr_fmt("Make a custom {0}…", &[&kind_noun(lang, s.kind.label)]),
                        icon: Some(icons::PLUS),
                        sub: Some(Tag::text(lang.tr("Your own: its stats, price and rating"), Tone::Muted)),
                        selectable: true,
                        ..Default::default()
                    },
                )
            })
            .collect();
        let n_pinned = pinned.len();
        rows.splice(0..0, pinned);
        let selected = c.selected.map(|(s, i)| format!("{s}:{i}"));
        let scroll = std::mem::take(&mut c.scroll);
        let scroll_card = std::mem::take(&mut c.scroll_card);
        // The purchase card under the selected row.
        let detail_at = selected.as_ref().and_then(|k| rows.iter().position(|r| r.key == *k));
        if let Some(i) = detail_at {
            rows[i].children.push(table::Row::new("detail", RowData { kind: RowKind::Detail, ..Default::default() }));
        }
        // Moved to with the keys: the row at the top, its card under it.
        // Clicked: the card scrolled into view.
        let (scroll_to, scroll_align) = if scroll {
            (selected.as_deref(), Some(egui::Align::TOP))
        } else if scroll_card && detail_at.is_some() {
            (Some("detail"), None)
        } else {
            (None, None)
        };
        let states = States { selected: selected.as_deref(), scroll_to, scroll_align, ..Default::default() };
        // Nothing found: said with what the list is limited to, which is
        // the first thing to lift.
        let limited = c.only.is_some() || c.purchase.parent.is_some();
        let search = c.search.trim().to_owned();
        let empty = match limit.as_ref().filter(|_| limited) {
            Some((_, what)) => table::EmptyCard {
                title: if search.is_empty() { lang.tr("Nothing matches.") } else { lang.tr_fmt("Nothing here matches “{0}”.", &[&search]) },
                sub: format!("{what}."),
                button: lang.tr("Show everything"),
                glyph: icons::X,
            },
            None => table::EmptyCard { title: lang.tr("Nothing matches."), sub: lang.tr("Clear a filter or change the search."), button: lang.tr("Clear filters"), glyph: icons::X },
        };
        let row_h = if stacked { 30.0 } else { 36.0 };
        let mut strip_add = false;
        let card_h = c.card_h;
        let cx = self.ws_catalog_card_ctx(engine, lang);
        let t = table::Table::new(salt, &cols).height(height).row_height(row_h).flat().empty(empty).detail_height(card_h).draggable().books(pdfs);
        let events = {
            let sheet = &self.sheet;
            let c = self.ws_gear.catalog.as_mut()?;
            let ev = t.show(ui, &rows, &states, lang, |ui, _| {
                if let Some(cx) = &cx {
                    strip_add |= purchase_card(ui, c, cx, sheet, lang);
                }
            });
            if (c.card_h - card_h).abs() > 0.5 {
                ui.ctx().request_repaint();
            }
            ev
        };
        if let Some(i) = detail_at {
            rows[i].children.clear();
        }
        rows.drain(0..n_pinned);
        let c = self.ws_gear.catalog.as_mut()?;
        c.table = Some((key, rows));
        if let Some((si, id, spec)) = c.custom_edit.take() {
            c.set_custom(si, &id, spec);
        }
        let mut out = strip_add.then_some(false);
        let mut everything = false;
        let rating_of = |c: &Catalog, k: &str| -> Option<(usize, usize, i32)> {
            let (s, i) = k.split_once(':')?;
            let (s, i) = (s.parse().ok()?, i.parse().ok()?);
            let r = c.rows.as_ref()?.1.list.iter().find(|r| r.slot == s && r.index == i)?;
            Some((s, i, r.rating))
        };
        for e in events {
            // "Custom …": a new custom item of that kind.
            if let Event::Select(k) | Event::Open(k) = &e {
                if let Some(si) = k.strip_prefix("custom:").and_then(|s| s.parse::<usize>().ok()) {
                    c.new_custom(si, lang);
                    continue;
                }
            }
            match e {
                Event::Select(k) => {
                    if let Some((s, i, r)) = rating_of(c, &k) {
                        c.select(s, i, r);
                        c.scroll_card = true;
                    }
                }
                Event::Open(k) | Event::Action(k, "add", _) => {
                    if let Some((s, i, r)) = rating_of(c, &k) {
                        c.select(s, i, r);
                        out = Some(false);
                    }
                }
                Event::AddInto(_) if limited => everything = true,
                Event::AddInto(_) => c.filters = Filters::none(),
                Event::Source(r) => pdf_ui::open(pdfs, &r, status),
                _ => {}
            }
        }
        if everything {
            self.ws_catalog_everything();
        }
        out
    }

    /// Add the selected record (`Command::AddItem`, as the selection
    /// dialog does). A bonus selection is asked first, in the inspector.
    /// `close` closes the catalog afterwards. Returns true if the
    /// character changed.
    fn ws_catalog_add(&mut self, lang: &Language, status: &mut Status, to_inventory: bool) -> bool {
        let store = self.store.clone();
        // The purchase rules for the place (as the rows show them).
        if let Some(c) = self.ws_gear.catalog.as_ref() {
            if let (Some((slot, r)), Some(pg)) = (c.record(), c.purchase.parent.as_deref()) {
                let enforce = self.settings.as_ref().is_none_or(|s| s.flag("enforcecapacity"));
                if let Some(h) = place::Host::of(&self.doc, &store, pg).map(|h| h.with_rules(&self.doc.vehicle_rules())) {
                    if let Err(m) = h.takes(slot.kind.tag, r.el(), None, c.purchase.rating, enforce, false) {
                        let sec = super::ws_items::section_of(c.page);
                        let name = lang.data_name(slot.kind.file, &r.id(), &r.name());
                        *status = Some((super::ws_inventory::misfit_text(lang, &m, &name, &super::display_name(&sec, &h.el, lang)), true));
                        return false;
                    }
                }
            }
        }
        let Some(c) = self.ws_gear.catalog.as_mut() else { return false };
        let Some((slot, r)) = c.record() else { return false };
        let tag = slot.kind.tag;
        let rec = r.el().clone();
        if parent_of(tag).is_some() && c.purchase.parent.is_none() {
            *status = Some((lang.tr("Choose where to install it"), true));
            return false;
        }
        let mut purchase = c.purchase.clone();
        // The discount for this very record (a drop buys another than the
        // one the card showed).
        purchase.cost_multiplier = if c.black_market && !purchase.free && items::black_market(&self.doc, &self.store, tag, r).is_some() { 0.9 } else { 1.0 };
        // A custom item: made from what was given (whole, or Add says
        // what is missing).
        if let Some(spec) = c.custom_spec(&rec.get("id")).cloned() {
            let missing = items::custom::problems(tag, &spec);
            if !missing.is_empty() {
                *status = Some((lang.tr_fmt("The custom item needs: {0}", &[&missing.join(", ")]), true));
                return false;
            }
            purchase.custom = Some(spec);
        }
        // The bonus selection is answered in the card; Add without an
        // answer (Enter, a drop) says what is missing.
        if tag != "weaponmount" {
            let mut ask = purchase.clone();
            ask.answer = None;
            let choices = items::choices(tag, &self.doc, &store, Record(&rec), &ask);
            if let Some(first) = choices.first() {
                let given = purchase.answer.as_deref().map(str::trim).filter(|a| !a.is_empty());
                match given {
                    Some(a) if first.options.is_empty() || first.options.iter().any(|o| o == a) => purchase.answer = Some(a.to_owned()),
                    _ if first.options.len() == 1 => purchase.answer = Some(first.options[0].clone()),
                    _ => {
                        let cap = lang.tr(&widgets::choice_caption(&first.prompt, &rec.get("name")));
                        *status = Some((lang.tr_fmt("Choose the {0} first", &[&cap.to_lowercase()]), true));
                        return false;
                    }
                }
            }
        }
        let sec = super::ws_items::section_of(c.page);
        // A location's "+": one command (the add puts it there).
        purchase.location = c.location.as_ref().filter(|_| purchase.parent.is_none()).map(|(g, _)| g.clone());
        let before = super::ws_items::section_guids(&self.doc, &sec);
        let mark = c.ignore_avail && !purchase.free;
        let gear_before = mark.then(|| chummer_core::chargen::issues::gear_guids(&self.doc));
        let spell = c.spell;
        let hidden = c.hidden && self.campaign_member.is_some() && purchase.parent.is_none();
        match self.doc.apply(add_command(tag, &rec, purchase, spell, hidden)) {
            Ok(rep) => {
                *status = rep.message.map(|m| (m, false));
                if let Some(c) = self.ws_gear.catalog.as_mut() {
                    if tag != "weaponmount" {
                        c.purchase.answer = None;
                    }
                    c.choices = None;
                    // Free, Ignore availability and turning the discount
                    // off were for this one.
                    c.purchase.free = false;
                    c.ignore_avail = false;
                    c.hidden = false;
                    c.black_market = true;
                    c.spell = (false, false, false);
                }
                // The new item: the one added whose parent is not new too.
                let after = super::ws_items::section_guids(&self.doc, &sec);
                let new: Vec<&String> = after.difference(&before).collect();
                let top = new.iter().find(|g| edit::parent(&self.doc, g).is_none_or(|p| !new.contains(&&p.get("guid")))).map(|g| (*g).clone());
                // Ignore availability: the item added is marked (a
                // command, so the history and the server have it).
                if let Some(old) = gear_before {
                    let added = chummer_core::chargen::issues::gear_guids(&self.doc);
                    let marked: Vec<String> = added.difference(&old).filter(|g| edit::parent(&self.doc, g).is_none_or(|p| !added.contains(&p.get("guid")) || old.contains(&p.get("guid")))).cloned().collect();
                    for g in marked {
                        let _ = self.doc.apply(Command::SetItemText { guid: g.clone(), field: chummer_core::chargen::issues::IGNORE_AVAIL.into(), value: "True".into() });
                    }
                }
                if let Some(g) = top {
                    self.ws_record_add(g);
                }
                if to_inventory {
                    self.ws_gear.focus_catalog = false;
                    if let Some(c) = self.ws_gear.catalog.as_mut() {
                        c.focus_search = false;
                    }
                }
                true
            }
            Err(e) => {
                *status = Some((e.reason, true));
                false
            }
        }
    }

    /// The catalog record a results row key ("slot:index") names: (kind,
    /// data element, the rating the table shows, name).
    pub(crate) fn ws_catalog_record_at(&self, key: &str) -> Option<(String, Element, i32, String)> {
        let c = self.ws_gear.catalog.as_ref()?;
        let (s, i) = key.split_once(':')?;
        let (s, i): (usize, usize) = (s.parse().ok()?, i.parse().ok()?);
        let slot = c.slots.get(s)?;
        let rec = *data::records(&slot.doc, slot.kind.data_container, slot.kind.data_item).get(i)?;
        let rating = c.rows.as_ref().and_then(|(_, r)| r.list.iter().find(|r| r.slot == s && r.index == i)).map_or(0, |r| r.rating);
        Some((slot.kind.tag.to_owned(), rec.el().clone(), rating, rec.name()))
    }

    /// A catalog row dropped on the inventory: select it and buy it
    /// into that place (the same path as Add; a bonus question is asked
    /// in the inspector first). Returns true if the character changed.
    pub(crate) fn ws_catalog_drop_buy(&mut self, key: &str, to: place::Dest, lang: &Language, status: &mut Status) -> bool {
        let Some((s, i)) = key.split_once(':').and_then(|(s, i)| Some((s.parse::<usize>().ok()?, i.parse::<usize>().ok()?))) else { return false };
        let rating = self.ws_catalog_record_at(key).map_or(0, |r| r.2);
        let names: Vec<(String, String)> = {
            let Some(c) = self.ws_gear.catalog.as_ref() else { return false };
            let container = super::ws_items::page_container(c.page);
            let lc = match page_kinds(container).first().copied().unwrap_or("") {
                "gear" => "gearlocations",
                "armor" => "armorlocations",
                "weapon" => "weaponlocations",
                "vehicle" => "vehiclelocations",
                _ => "",
            };
            self.doc.doc.child(lc).map(|l| l.children_named("location").map(|e| (e.get("guid"), e.get("name"))).collect()).unwrap_or_default()
        };
        let Some(c) = self.ws_gear.catalog.as_mut() else { return false };
        c.select(s, i, rating);
        // Bought where it was dropped; the catalog's target stays.
        let keep = (c.purchase.parent.clone(), c.location.clone());
        match to {
            place::Dest::Item(g) => {
                c.purchase.parent = Some(g);
                c.location = None;
            }
            place::Dest::Top => {
                c.purchase.parent = None;
                c.location = None;
            }
            place::Dest::Location(l) => {
                c.purchase.parent = None;
                c.location = names.into_iter().find(|(g, _)| *g == l);
            }
        }
        self.item_editor = None;
        let added = self.ws_catalog_add(lang, status, false);
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            (c.purchase.parent, c.location) = keep;
        }
        added
    }

    /// Compute the preview of the selected record when it changed.
    pub(crate) fn ws_catalog_preview(&mut self, engine: &Engine) {
        // The black-market discount, where the pipeline covers the record
        // and its switch is on (Free pays nothing anyway).
        let discount = {
            let Some(c) = self.ws_gear.catalog.as_ref() else { return };
            let Some((slot, r)) = c.record() else { return };
            c.black_market && !c.purchase.free && items::black_market(&self.doc, &self.store, slot.kind.tag, r).is_some()
        };
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            c.purchase.cost_multiplier = if discount { 0.9 } else { 1.0 };
        }
        let Some(c) = self.ws_gear.catalog.as_ref() else { return };
        let Some((slot, r)) = c.record() else { return };
        // A custom item: bought from what was given, as Add does.
        let mut p = c.purchase.clone();
        p.custom = c.custom_spec(&r.id()).cloned();
        let spell = c.spell;
        let key = hash_of((slot.kind.tag, c.selected, p.rating, &p.grade, p.qty.to_bits(), p.free, p.cost_multiplier.to_bits(), &p.parent, &p.answer, self.doc.revision(), c.custom_rev, spell));
        if c.preview.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let p = &p;
        let result = crate::trace::time("catalog preview (clone+apply+compute)", || preview(&self.doc, &self.sheet, self.settings.as_ref(), engine, slot.kind.tag, r.el(), p, spell));
        if let Some(c) = self.ws_gear.catalog.as_mut() {
            c.preview = Some((key, result));
        }
    }

    /// The bonus selection the selected record asks for (worked out
    /// when the record, its rating or the place changes, so the card can
    /// ask it next to the other choices).
    fn ws_catalog_choices(&mut self, engine: &Engine) {
        let Some(c) = self.ws_gear.catalog.as_ref() else { return };
        let Some((slot, r)) = c.record() else { return };
        let p = &c.purchase;
        let key = hash_of((slot.kind.tag, c.selected, p.rating, &p.parent, self.doc.revision()));
        if c.choices.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        // A weapon mount's answer carries its options instead.
        let list = if slot.kind.tag == "weaponmount" {
            Vec::new()
        } else {
            let store = engine.store_for_character(&self.doc);
            let mut p = p.clone();
            p.answer = None;
            items::choices(slot.kind.tag, &self.doc, &store, r, &p)
        };
        let owned = owned_names(&self.doc);
        let Some(c) = self.ws_gear.catalog.as_mut() else { return };
        let list: Vec<Choice> = list
            .into_iter()
            .map(|mut ch| {
                sort_options(&mut ch.options, &owned);
                ch
            })
            .collect();
        // One answer only: taken. An answer that is no longer offered: dropped.
        if let Some(first) = list.first() {
            match &c.purchase.answer {
                Some(a) if first.options.is_empty() || first.options.contains(a) => {}
                _ => c.purchase.answer = (first.options.len() == 1).then(|| first.options[0].clone()),
            }
        }
        c.choices = Some((key, list));
    }

    /// What the purchase card shows besides the catalog's own state.
    fn ws_catalog_card_ctx(&self, engine: &Engine, lang: &Language) -> Option<CardCtx> {
        let c = self.ws_gear.catalog.as_ref()?;
        let (slot, r) = c.record()?;
        let check = Check { ch: &self.doc, sheet: &self.sheet, ignore_quality: None };
        let check_failures = unavailable_reasons(slot.kind.tag, r, &check, 0);
        let target_name = c.purchase.parent.as_ref().and_then(|g| items::edit::find(&self.doc, g)).map(|e| e.get("name"));
        let per = lang.tr(items::lifestyle::units_of(c.purchase.parent.as_ref().and_then(|g| edit::find(&self.doc, g))).1);
        let mount_opts = if slot.kind.tag == "weaponmount" {
            let cat = c.purchase.parent.as_ref().and_then(|g| items::edit::find(&self.doc, g)).map(|v| v.get("category")).unwrap_or_default();
            items::vehicle::mount_options(&engine.store_for_character(&self.doc), &r.id(), &cat)
        } else {
            Vec::new()
        };
        let misfit = c.target_note.as_ref().map(|(m, item, at)| super::ws_inventory::misfit_text(lang, m, item, at));
        let full = c.target_note.as_ref().is_some_and(|(m, _, _)| matches!(m, place::Misfit::Full { .. } | place::Misfit::FullCategory { .. }));
        let room = c.purchase.parent.as_ref().and_then(|g| place::Host::of(&self.doc, &self.store, g)).and_then(|h| {
            let h = h.with_rules(&self.doc.vehicle_rules());
            let vehicle = h.el.name == "vehicle";
            // A vehicle's room is for its mods and mounts (gear in it takes none).
            if vehicle && !matches!(slot.kind.tag, "mod" | "weaponmount") {
                return None;
            }
            h.room_for(slot.kind.tag, r.el(), None, c.purchase.rating).filter(|(_, total, _, _)| *total > 0.0).map(|(u, t, n, cat)| (u, t, n, cat, vehicle))
        });
        let worked = [("dv", "damage"), ("ap", "ap"), ("accuracy", "accuracy")].into_iter().filter_map(|(key, f)| self.ws_worked(slot, r, c.purchase.rating, f).map(|v| (key, v, r.get(f)))).collect();
        Some(CardCtx {
            worked,
            room,
            full,
            avail_bonus: expr::standard_round(self.doc.improvements.val("Availability", Some(&r.id()))),
            black_market: items::black_market(&self.doc, &self.store, slot.kind.tag, r),
            gm: self.gm_sees(),
            legal_mult: self.settings.as_ref().map_or((1.0, 1.0), |st| (items::legality_cost_multiplier(st, Legality::Restricted), items::legality_cost_multiplier(st, Legality::Forbidden))),
            check_failures,
            target_name,
            per,
            misfit,
            mount_opts,
            max_avail: self.ws_max_avail(),
            nuyen_now: self.ws_nuyen_now(),
            karma_now: self.budget.as_ref().map_or(self.doc.karma, chargen::Budget::karma_left),
            budget: self.budget.clone(),
            career: self.doc.created,
            quality_taken: if slot.kind.tag == "quality" { items::quality::taken(&self.doc, r) } else { 0 },
            grade_blocks: if matches!(slot.kind.tag, "cyberware" | "bioware") { items::cyberware::blocked_grades(&self.doc, slot.kind.tag == "bioware") } else { Vec::new() },
            grades_offered: if matches!(slot.kind.tag, "cyberware" | "bioware") { items::cyberware::grades_with(&self.doc, &self.store, slot.kind.tag == "bioware", r, true) } else { Vec::new() },
            power_max: if slot.kind.tag == "power" { items::magic::power::total_maximum_levels(r.el(), self.sheet.attr("MAG"), self.doc.flag("ignorerules")).max(1) } else { 1 },
            decimals: self.rules.essence_decimals,
        })
    }
}

/// How many skill lines the preview lists before "and N more".
const SKILL_LINES: usize = 6;

/// The preview's dice pools (in [`pool_diff::diff`]'s order: fixed
/// pools, skills, weapons): "Pistols 12 → 14", a weapon's changed values
/// under its name.
///
/// On a weapon's own card (`own`) the new weapon's damage, AP and accuracy
/// are tiles already: only its pool is listed.
fn pool_lines(ui: &mut egui::Ui, lines: &[pool_diff::Line], own: bool, lang: &Language) {
    use pool_diff::Subject;
    let ws = theme::ws(ui);
    let skill_name = |n: &str| lang.data_name("skills.xml", "", n);
    // Every change as (label, before, after); a weapon's several values
    // as one line each ("Ares Predator (DV)  8P → 9P").
    let mut all: Vec<(String, String, String)> = Vec::new();
    // (One weapon is new: the one on the card, not named again.)
    let one_new = own && lines.iter().filter(|l| matches!(l.subject, Subject::Weapon { new: true, .. })).count() == 1;
    for l in lines {
        match &l.subject {
            Subject::Fixed(label) => all.push((lang.tr(label), l.parts[0].before.clone().unwrap_or_default(), l.parts[0].after.clone())),
            Subject::Skill(n) => all.push((skill_name(n), l.parts[0].before.clone().unwrap_or_default(), l.parts[0].after.clone())),
            Subject::Weapon { name, new } => {
                let name = lang.data_name("weapons.xml", "", name);
                let title = if *new { format!("{name} ({})", lang.tr("New")) } else { name };
                for p in l.parts.iter().filter(|p| !(*new && one_new) || p.field == pool_diff::Field::Pool) {
                    let label = if *new && one_new {
                        lang.tr(p.field.label())
                    } else if p.field == pool_diff::Field::Pool && l.parts.len() == 1 { title.clone() } else { format!("{title} ({})", lang.tr(p.field.label())) };
                    all.push((label, p.before.clone().unwrap_or_default(), p.after.clone()));
                }
            }
        }
    }
    if all.is_empty() {
        return;
    }
    ui.add_space(4.0);
    ui.label(widgets::overline(&lang.tr("Dice Pools"), &ws));
    let shown = all.len().min(SKILL_LINES + 4);
    change_list(ui, &all[..shown]);
    if all.len() > shown {
        let rest: Vec<String> = all[shown..].iter().map(|(k, b, x)| format!("{k} {b} → {x}")).collect();
        ui.label(RichText::new(lang.tr_fmt("and {0} more", &[&rest.len()])).size(11.5).color(ws.muted)).on_hover_text(rest.join("\n"));
    }
}

/// Changes on the sheet as (label, before, after): in two columns where
/// there is room, the labels on the left of each and the values on its
/// right ("Pistols      12 → 14").
fn change_list(ui: &mut egui::Ui, lines: &[(String, String, String)]) {
    const H: f32 = 20.0;
    const GAP: f32 = 24.0;
    let ws = theme::ws(ui);
    let full = ui.available_width().floor();
    let (font, mono) = (FontId::proportional(12.0), FontId::monospace(12.0));
    let values: Vec<_> = lines
        .iter()
        .map(|(_, b, x)| {
            let mut job = egui::text::LayoutJob::default();
            let fmt = |color: Color32| egui::TextFormat { font_id: mono.clone(), color, ..Default::default() };
            if !b.is_empty() {
                job.append(&format!("{} → ", minus(b)), 0.0, fmt(ws.muted));
            }
            job.append(&minus(x), 0.0, fmt(ws.accent));
            ui.painter().layout_job(job)
        })
        .collect();
    // Two columns when every value leaves its label some room.
    let half = ((full - GAP) / 2.0).floor();
    let two = lines.len() > 1 && lines.iter().zip(&values).all(|((l, _, _), v)| v.size().x + 10.0 + widgets::text_width(ui, l, &font).min(90.0) <= half);
    let (cols, w) = if two { (2, half) } else { (1, full) };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(full, lines.len().div_ceil(cols) as f32 * H), Sense::hover());
    for (i, ((label, _, _), v)) in lines.iter().zip(values).enumerate() {
        let left = rect.left() + (i % cols) as f32 * (w + GAP);
        let line = egui::Rect::from_min_size(egui::pos2(left, rect.top() + (i / cols) as f32 * H), egui::vec2(w, H));
        let room = w - v.size().x - 10.0;
        let shown = widgets::fit_text(ui, label, &font, room);
        if shown != *label {
            ui.interact(line, ui.id().with(("change", i, label)), Sense::hover()).on_hover_text(label);
        }
        let p = ui.painter();
        p.text(line.left_center(), egui::Align2::LEFT_CENTER, shown, font.clone(), ws.muted);
        p.galley(egui::pos2(line.right() - v.size().x, line.center().y - v.size().y / 2.0), v, ws.text);
    }
}

/// Keys of the kinds' own columns in the results table.
const EXTRA_KEYS: [&str; 8] = ["x0", "x1", "x2", "x3", "x4", "x5", "x6", "x7"];

/// A vehicle's stats the catalog filters on (minimums) and shows as
/// tiles: (data field, label).
const VEHICLE_STATS: [(&str, &str); 8] = [("handling", "Handling"), ("speed", "Speed"), ("accel", "Acceleration"), ("body", "Body"), ("armor", "Armor"), ("pilot", "Pilot"), ("sensor", "Sensor"), ("seats", "Seats")];

/// A negative value with a true minus sign, as the inventory has it.
fn minus(v: &str) -> String {
    match v.strip_prefix('-') {
        Some(n) if n.starts_with(|c: char| c.is_ascii_digit()) => format!("−{n}"),
        _ => v.to_owned(),
    }
}

/// The first number in a value ("4/3" is 4, "+2" is 2, "" is none).
fn first_num(v: &str) -> Option<f64> {
    let s = v.trim_start().trim_start_matches('+');
    let end = s.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(s.len());
    s[..end].parse().ok()
}

/// Which way a value is better, where that is clear-cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Better {
    Higher,
    Lower,
}

/// A value that decides a purchase (a vehicle's handling, a weapon's AP,
/// what a mod takes of its vehicle's slots): shown as a tile on the card
/// and as a line of the comparison. `key` matches the same value across
/// kinds (a vehicle's and a jacket's armor).
#[derive(Debug, Clone)]
struct Stat {
    key: &'static str,
    label: String,
    text: String,
    /// What the comparison compares (`None`: not a number, e.g. a DV
    /// with Strength in it).
    num: Option<f64>,
    better: Option<Better>,
}

impl Stat {
    fn new(key: &'static str, label: String, text: String, better: Option<Better>) -> Stat {
        let num = first_num(&text);
        Stat { key, label, text: minus(&text), num, better }
    }
}

/// A capacity at `rating` as the tables write it: what it holds ("4"),
/// what it takes of its parent's ("[2]"), or both ("4/[1]").
pub(crate) fn capacity_text(raw: &str, rating: i32) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    let f = chummer_core::improvement::fmt_num;
    match edit::parse_capacity(raw, rating) {
        (h, t) if h > 0.0 && t > 0.0 => format!("{}/[{}]", f(h), f(t)),
        (h, _) if h > 0.0 => f(h),
        (_, t) if t > 0.0 => format!("[{}]", f(t)),
        _ => String::new(),
    }
}

/// A rated data value ("Rating * 2", "FixedValues(5,14,20)") at
/// `rating`; `Err(())` when it depends on something the record does not
/// say (a vehicle's Speed).
fn rated_value(raw: &str, rating: i32, min: i32) -> Result<Option<f64>, ()> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let rest = raw.replace("FixedValues", "").replace("MinRating", "").replace("Rating", "").replace("number", "");
    if rest.chars().any(|c| c.is_alphabetic()) {
        return Err(());
    }
    Ok(eval_at(raw, rating, min))
}

/// The values that decide a purchase of a record of kind `tag`, at
/// `rating`, in the order shown: a vehicle's stats with its mod slots
/// and weapon mounts, a weapon's DV, AP, accuracy, modes, recoil and
/// ammunition, armor's rating and capacity, what a mod or an accessory
/// takes (slots, a mount, capacity). Not its rating, availability and
/// cost (the card's choices and price line show them).
fn kind_stats(tag: &str, r: Record<'_>, rating: i32, lang: &Language) -> Vec<Stat> {
    use Better::{Higher, Lower};
    let get = |f: &str| r.get(f).trim().to_owned();
    let min = r.el().get_i32("minrating").unwrap_or(0);
    let mut out: Vec<Stat> = Vec::new();
    // A plain field, left out when empty (or zero, where zero means none).
    let field = |out: &mut Vec<Stat>, key: &'static str, f: &str, label: &str, better: Option<Better>, skip_zero: bool| {
        let v = get(f);
        if v.is_empty() || (skip_zero && matches!(v.as_str(), "0" | "+0" | "-")) {
            return;
        }
        out.push(Stat::new(key, lang.tr(label), v, better));
    };
    // Capacity: what it holds (more is better) and what it takes of
    // its parent's (`[n]`, less is better), at the rating.
    let capacity = |out: &mut Vec<Stat>, f: &str| {
        let raw = get(f);
        if raw.is_empty() {
            return;
        }
        let (holds, takes) = edit::parse_capacity(&raw, rating);
        if holds > 0.0 {
            out.push(Stat { key: "capacity", label: lang.tr("Capacity"), text: chummer_core::improvement::fmt_num(holds), num: Some(holds), better: Some(Higher) });
        }
        if takes > 0.0 {
            out.push(Stat { key: "takes", label: lang.tr("Takes capacity"), text: format!("[{}]", chummer_core::improvement::fmt_num(takes)), num: Some(takes), better: Some(Lower) });
        }
    };
    // A vehicle mod's or mount's slots at the rating.
    let slots = |out: &mut Vec<Stat>| match rated_value(&get("slots"), rating, min) {
        Ok(Some(v)) => out.push(Stat { key: "slots", label: lang.tr("Takes mod slots"), text: chummer_core::improvement::fmt_num(v), num: Some(v), better: Some(Lower) }),
        Ok(None) => {}
        Err(()) => out.push(Stat { key: "slots", label: lang.tr("Takes mod slots"), text: lang.tr("By vehicle"), num: None, better: None }),
    };
    match tag {
        "vehicle" => {
            for (f, label) in VEHICLE_STATS {
                out.push(Stat::new(f, lang.tr(label), get(f), Some(Higher)));
            }
            // As the vehicle counts them once bought (`edit::capacity`):
            // a drone's mod slots, else 4 or Body and the added slots.
            let st = items::vehicle::stats(r.el());
            let slots = if st.is_drone { st.drone_mod_slots } else { st.slots };
            out.push(Stat::new("modslots", lang.tr("Mod slots"), slots.to_string(), Some(Higher)));
            let mounts = r.el().child("weaponmounts").map_or(0, |m| m.children_named("weaponmount").count());
            out.push(Stat::new("mounts", lang.tr("Weapon mounts"), mounts.to_string(), Some(Higher)));
        }
        "weapon" => {
            // Not marked: 9S(e) is not plainly better than 8P.
            field(&mut out, "dv", "damage", "DV", None, false);
            // AP: the more negative, the better.
            field(&mut out, "ap", "ap", "AP", Some(Lower), false);
            field(&mut out, "accuracy", "accuracy", "Accuracy", Some(Higher), false);
            field(&mut out, "mode", "mode", "Mode", None, true);
            field(&mut out, "rc", "rc", "RC", Some(Higher), get("type") == "Melee");
            field(&mut out, "ammo", "ammo", "Ammo", None, true);
            field(&mut out, "reach", "reach", "Reach", Some(Higher), true);
            // A lower modifier is easier to hide.
            field(&mut out, "conceal", "conceal", "Conceal", Some(Lower), false);
        }
        "accessory" => {
            let mount = [get("mount"), get("extramount")].into_iter().filter(|m| !m.is_empty() && m != "None").collect::<Vec<_>>().join(" + ");
            if !mount.is_empty() {
                out.push(Stat::new("mount", lang.tr("Mount"), mount, None));
            }
            field(&mut out, "accuracy", "accuracy", "Accuracy", Some(Higher), true);
            field(&mut out, "rc", "rc", "RC", Some(Higher), true);
            field(&mut out, "conceal", "conceal", "Conceal", Some(Lower), true);
        }
        "armor" | "armormod" => {
            match rated_value(&get("armor"), rating, min) {
                Ok(Some(v)) if v != 0.0 => {
                    // "+2" adds to the armor worn (a helmet, a shield):
                    // a line of its own, not weighed against a jacket's 12.
                    let n = chummer_core::improvement::fmt_num(v);
                    if get("armor").starts_with('+') {
                        out.push(Stat { key: "armoradd", label: lang.tr("Adds armor"), text: format!("+{n}"), num: Some(v), better: Some(Higher) });
                    } else {
                        out.push(Stat { key: "armor", label: lang.tr("Armor"), text: n, num: Some(v), better: Some(Higher) });
                    }
                }
                _ => {}
            }
            capacity(&mut out, "armorcapacity");
        }
        "mod" | "weaponmount" => slots(&mut out),
        "gear" => {
            // A commlink, a deck, an RCC: its Device Rating and Matrix
            // attributes (a deck's array is assigned when used).
            if let Some(d) = items::gear::device_rating(r.el(), rating) {
                out.push(Stat { key: "device", label: lang.tr("Device rating"), text: d.to_string(), num: Some(f64::from(d)), better: Some(Higher) });
                let array = get("attributearray");
                if array.is_empty() {
                    field(&mut out, "dataprocessing", "dataprocessing", "Data processing", Some(Higher), true);
                    field(&mut out, "firewall", "firewall", "Firewall", Some(Higher), true);
                } else {
                    out.push(Stat::new("attributearray", lang.tr("Attribute array"), array.split(',').map(str::trim).collect::<Vec<_>>().join(" "), None));
                }
                field(&mut out, "programs", "programs", "Programs", Some(Higher), true);
            }
            capacity(&mut out, "capacity");
        }
        "cyberware" | "bioware" => capacity(&mut out, "capacity"),
        // Lifestyle points to spend on its qualities (Run Faster).
        "lifestyle" => {
            if let Some(lp) = r.el().get_i32("lp").filter(|lp| *lp > 0) {
                out.push(Stat::new("lp", lang.tr("Lifestyle points"), lp.to_string(), Some(Higher)));
            }
        }
        "lifestylequality" => {
            field(&mut out, "lp", "lp", "Lifestyle points", Some(Lower), true);
            field(&mut out, "comforts", "comforts", "Comforts", Some(Higher), true);
            field(&mut out, "area", "area", "Neighborhood", Some(Higher), true);
            field(&mut out, "security", "security", "Security", Some(Higher), true);
            if let Some(m) = r.el().get_f64("multiplier").filter(|m| *m != 0.0) {
                out.push(Stat { key: "percent", label: lang.tr("Lifestyle cost"), text: format!("{}%", percent(m)), num: Some(m), better: Some(Lower) });
            }
        }
        "drug" => field(&mut out, "vectors", "vectors", "Vectors", None, false),
        // What decides taking it (compared side by side).
        "power" => {
            field(&mut out, "points", "points", "PP per level", Some(Lower), false);
            field(&mut out, "action", "action", "Action", None, false);
        }
        "complexform" => {
            field(&mut out, "target", "target", "Target", None, false);
            field(&mut out, "duration", "duration", "Duration", None, false);
            field(&mut out, "fv", "fv", "Fading", None, false);
        }
        "critterpower" => {
            field(&mut out, "type", "type", "Type", None, false);
            field(&mut out, "action", "action", "Action", None, false);
            field(&mut out, "range", "range", "Range", None, false);
            field(&mut out, "duration", "duration", "Duration", None, false);
        }
        // A style: how many techniques it teaches (learned on the page).
        "martialart" => {
            let n = items::magic::martialart::technique_names(r).len();
            if n > 0 {
                out.push(Stat { key: "techniques", label: lang.tr("Techniques"), text: n.to_string(), num: Some(n as f64), better: Some(Higher) });
            }
        }
        "spell" => {
            field(&mut out, "type", "type", "Type", None, false);
            field(&mut out, "range", "range", "Range", None, false);
            field(&mut out, "duration", "duration", "Duration", None, false);
            field(&mut out, "damage", "damage", "Damage", None, true);
            field(&mut out, "dv", "dv", "Drain", None, false);
        }
        _ => {}
    }
    out
}

/// A value on the card: its label over it, a mark or a note after it.
#[derive(Default)]
struct Fact {
    label: String,
    text: String,
    /// `None`: the text colour.
    color: Option<Color32>,
    mark: Option<(&'static str, Color32)>,
    note: String,
    tip: String,
}

/// Values as tiles from edge to edge: as many equal columns as fit, the
/// same number in each row where that comes out even; the last tile of a
/// row takes what is left of it. A value too long for a column takes as
/// many as it needs (its edges stay on the grid); one longer than the
/// row wraps inside its tile. Values are never cut.
fn fact_tiles(ui: &mut egui::Ui, facts: &[Fact]) {
    let ws = theme::ws(ui);
    if facts.is_empty() {
        return;
    }
    let gap = 6.0;
    let full = ui.available_width().floor();
    let most = (((full + gap) / (84.0 + gap)).floor() as usize).max(1);
    let per = facts.len().div_ceil(facts.len().div_ceil(most));
    let edge = |k: usize| (k as f32 * (full + gap) / per as f32).round();
    let font = FontId::monospace(12.5);
    let small = FontId::proportional(10.5);
    // Each tile: its row, first column and columns.
    let mut spots: Vec<(usize, usize, usize)> = Vec::new();
    let (mut row, mut used) = (0, 0);
    for f in facts {
        let mark = if f.mark.is_some() { 17.0 } else { 0.0 };
        let note = if f.note.is_empty() { 0.0 } else { 6.0 + widgets::text_width(ui, &f.note, &font) };
        let need = widgets::text_width(ui, &f.label, &small).max(widgets::text_width(ui, &f.text, &font) + mark + note) + 16.0;
        let span = (1..=per).find(|k| edge(*k) - gap >= need).unwrap_or(per);
        if used + span > per {
            row += 1;
            used = 0;
        }
        spots.push((row, used, span));
        used += span;
    }
    for i in 0..spots.len() {
        if spots.get(i + 1).is_none_or(|n| n.0 != spots[i].0) {
            spots[i].2 = per - spots[i].1;
        }
    }
    let width = |s: &(usize, usize, usize)| edge(s.1 + s.2) - gap - edge(s.1);
    let texts: Vec<_> = facts.iter().zip(&spots).map(|(f, s)| ui.painter().layout(if f.text.is_empty() { "—".to_owned() } else { f.text.clone() }, font.clone(), f.color.unwrap_or(ws.text), width(s) - 16.0)).collect();
    let mut heights = vec![widgets::TILE_H; row + 1];
    for (g, s) in texts.iter().zip(&spots) {
        heights[s.0] = heights[s.0].max((22.0 + g.size().y + 7.0).ceil());
    }
    let total = heights.iter().sum::<f32>() + gap * row as f32;
    let (area, _) = ui.allocate_exact_size(egui::vec2(full, total), Sense::hover());
    for (i, ((f, s), g)) in facts.iter().zip(&spots).zip(texts).enumerate() {
        let top = area.top() + heights[..s.0].iter().sum::<f32>() + gap * s.0 as f32;
        let rect = egui::Rect::from_min_size(egui::pos2(area.left() + edge(s.1), top), egui::vec2(width(s), heights[s.0]));
        let p = ui.painter();
        p.rect(rect, CornerRadius::same(6), ws.well, egui::Stroke::new(1.0_f32, ws.divider), egui::StrokeKind::Inside);
        p.text(egui::pos2(rect.left() + 8.0, rect.top() + 12.0), egui::Align2::LEFT_CENTER, &f.label, small.clone(), ws.muted);
        // (One line sits where the dock's tiles have theirs.)
        let mid = rect.top() + 30.0;
        let y = if g.rows.len() > 1 { rect.top() + 21.0 } else { mid - g.size().y / 2.0 };
        let mut x = rect.left() + 8.0 + g.size().x;
        p.galley(egui::pos2(rect.left() + 8.0, y), g, ws.text);
        if let Some((glyph, c)) = f.mark {
            icons::paint(p, egui::Rect::from_center_size(egui::pos2(x + 11.0, mid), egui::vec2(12.0, 12.0)), glyph, 11.0, c);
            x += 17.0;
        }
        if !f.note.is_empty() {
            p.text(egui::pos2(x + 6.0, mid), egui::Align2::LEFT_CENTER, &f.note, font.clone(), ws.accent);
        }
        if !f.tip.is_empty() {
            ui.interact(rect, ui.id().with(("fact", i, &f.label)), Sense::hover()).on_hover_text(&f.tip);
        }
    }
}

/// What the record comes with, by kind (weapon mounts, mods, gear,
/// accessories).
fn comes_with<'a>(r: Record<'a>) -> impl Iterator<Item = (&'static str, &'a Element)> {
    ["weaponmounts", "mods", "gears", "accessories", "cyberwares"].into_iter().filter_map(move |k| r.el().child(k).filter(|c| c.elements().next().is_some()).map(|c| (k, c)))
}

/// [`comes_with`] on the card:
/// each heading on the line of its first entry, the entries under one
/// another.
fn comes_with_ui(ui: &mut egui::Ui, r: Record<'_>, lang: &Language) {
    let ws = theme::ws(ui);
    let groups: Vec<(String, &Element)> = comes_with(r).map(|(k, c)| (lang.tr(&if k == "gears" { "Gear".to_owned() } else { crate::browser::field_label(k) }), c)).collect();
    ui.add_space(4.0);
    ui.label(widgets::overline(&lang.tr("Comes with"), &ws));
    let font = FontId::proportional(12.0);
    let full = ui.available_width().floor();
    let label_w = groups.iter().map(|(l, _)| widgets::text_width(ui, l, &font)).fold(0.0, f32::max).ceil() + 14.0;
    for (label, g) in groups {
        for (i, e) in g.elements().enumerate() {
            let text = ui.painter().layout(crate::browser::entry_line(e), font.clone(), ws.text, full - label_w);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(full, text.size().y), Sense::hover());
            if i == 0 {
                ui.painter().text(rect.min, egui::Align2::LEFT_TOP, &label, font.clone(), ws.muted);
            }
            ui.painter().galley(egui::pos2(rect.left() + label_w, rect.top()), text, ws.text);
        }
    }
}

/// "Cyber" for Cyberware in the kind switch.
fn short_kind(lang: &Language, label: &str) -> String {
    match label {
        "Cyberware" => lang.tr("Cyber"),
        "Bioware" => lang.tr("Bio"),
        l => lang.tr(l),
    }
}

/// An accent chip with an ×; returns whether it was clicked.
fn chip_x(ui: &mut egui::Ui, text: &str, ws: &theme::WsPalette) -> bool {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(11.0), ws.accent);
    let w = galley.size().x + 14.0 + 14.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 18.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(9), ws.hover);
    }
    p.rect_stroke(rect, CornerRadius::same(9), egui::Stroke::new(1.0_f32, ws.primary), egui::StrokeKind::Inside);
    p.galley(egui::pos2(rect.left() + 7.0, rect.center().y - galley.size().y / 2.0), galley, ws.accent);
    icons::paint(p, egui::Rect::from_min_size(egui::pos2(rect.right() - 16.0, rect.top() + 2.0), egui::vec2(12.0, 14.0)), icons::X, 10.0, ws.accent);
    resp.on_hover_text(text).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// The budget strip's values after the catalog's picked record is added.
pub(crate) struct After {
    pub essence: f64,
    /// Creation: nuyen left; career: nuyen.
    pub nuyen: f64,
    /// Creation: karma left; career: karma.
    pub karma: i32,
    /// The record (with its rating).
    pub what: String,
}

/// Kinds whose records have an availability and a price (gear and the
/// like); the others (qualities, powers, spells…) cost karma or points.
pub(crate) fn goods(tag: &str) -> bool {
    matches!(tag, "gear" | "cyberware" | "bioware" | "armor" | "armormod" | "weapon" | "accessory" | "vehicle" | "mod" | "weaponmount" | "drug" | "lifestyle" | "lifestylequality")
}

/// Kinds of [`goods`] with an availability.
fn has_avail(tag: &str) -> bool {
    goods(tag) && !matches!(tag, "lifestyle" | "lifestylequality")
}

/// "+10", "−10".
fn percent(v: f64) -> String {
    let n = chummer_core::improvement::fmt_num(v.abs());
    if v < 0.0 { format!("−{n}") } else { format!("+{n}") }
}

/// The extra columns of a kind's results (header, data field), after the
/// name: what decides buying it. Avail, cost, essence and rating have
/// columns of their own.
pub(crate) fn kind_columns(tag: &str) -> &'static [(&'static str, &'static str)] {
    match tag {
        "quality" => &[("Karma", "karma"), ("Levels", "limit")],
        "power" => &[("PP", "points"), ("Levels", "levels"), ("Action", "action")],
        "complexform" => &[("Target", "target"), ("Duration", "duration"), ("FV", "fv")],
        "spell" => &[("Type", "type"), ("Range", "range"), ("Duration", "duration"), ("Drain", "dv")],
        // Its category is under its name.
        "aiprogram" => &[],
        // A style's techniques are learned in its row, on the page.
        "martialart" => &[],
        "critterpower" => &[("Type", "type"), ("Action", "action"), ("Range", "range"), ("Duration", "duration")],
        _ => item_columns(tag),
    }
}

/// A record's value for a column of [`kind_columns`], as shown.
fn column_text(field: &str, r: Record<'_>, lang: &Language) -> String {
    match field {
        // A quality's levels: none said for one, "any" for no limit.
        "limit" => match r.get("limit").trim() {
            "" | "1" => String::new(),
            "False" => lang.tr("any"),
            n => n.to_owned(),
        },
        // A power bought in levels.
        "levels" => if r.el().get_bool("levels").unwrap_or(false) { lang.tr("yes") } else { String::new() },
        f => r.get(f),
    }
}

/// What the purchase card asks: a level or a rating (from the least),
/// how many, a grade, the bonus selection.
#[derive(Clone, Copy)]
enum Ask {
    Level(i32, i32),
    Rating(i32),
    Quantity,
    Grade,
    Choice { mounts: bool },
}

/// What the purchase card needs from the view, worked out before the
/// results table borrows the catalog.
struct CardCtx {
    check_failures: Vec<String>,
    /// The item it is bought into.
    target_name: Option<String>,
    /// What a lifestyle bought into is paid by: "month", "week", "day".
    per: String,
    /// Why the record does not go into it.
    misfit: Option<String>,
    mount_opts: Vec<(&'static str, Vec<items::vehicle::MountOption>)>,
    max_avail: Option<i32>,
    nuyen_now: f64,
    /// Creation: karma left; career: karma.
    karma_now: i32,
    /// Creation: the budget now.
    budget: Option<chargen::Budget>,
    /// Career mode (a quality's levels go further).
    career: bool,
    /// A quality's levels already taken.
    quality_taken: i32,
    /// A power's most levels (1 when it has none).
    power_max: i32,
    /// Ware: grades the character may not take, with what blocks them.
    grade_blocks: Vec<(String, String)>,
    /// Ware: the grades this record offers (empty: not worked out).
    grades_offered: Vec<String>,
    decimals: u32,
    /// The room it takes in the item it goes into: (used, total, needed,
    /// the Rigger 5 category, the target is a vehicle).
    room: Option<(f64, f64, f64, Option<&'static str>, bool)>,
    /// The target's refusal is only that it is full (the room says so).
    full: bool,
    /// The character's Availability improvements for the record.
    avail_bonus: i32,
    /// The Black Market Pipeline category that covers it, if any.
    black_market: Option<String>,
    /// The GM's look at a campaign's character: what is added can be
    /// hidden from its player.
    gm: bool,
    /// The settings' cost multiplier for a restricted and a forbidden
    /// item (1 when the house rule is off).
    legal_mult: (f64, f64),
    /// A weapon's values worked out for the character: (the stat's key,
    /// the value, the data's formula).
    worked: Vec<(&'static str, String, String)>,
}

impl CardCtx {
    /// `stats` with the character's own values where the data has a
    /// formula, each with that formula ("" for a plain value).
    fn worked_out(&self, stats: Vec<Stat>) -> Vec<(Stat, String)> {
        stats
            .into_iter()
            .map(|s| match self.worked.iter().find(|(k, _, _)| *k == s.key) {
                Some((_, v, raw)) => (Stat::new(s.key, s.label, v.clone(), s.better), raw.clone()),
                None => (s, String::new()),
            })
            .collect()
    }
}

/// The names of the character's vehicles, drones and weapons (a choice
/// that lists models or weapons shows the owned ones first).
fn owned_names(ch: &Character) -> Vec<String> {
    fn walk(e: &Element, out: &mut Vec<String>) {
        for c in e.elements() {
            if matches!(c.name.as_str(), "vehicle" | "weapon") {
                let n = c.get("name");
                if !n.is_empty() && !out.contains(&n) {
                    out.push(n);
                }
            }
            walk(c, out);
        }
    }
    let mut out = Vec::new();
    for top in ["vehicles", "weapons"] {
        if let Some(e) = ch.doc.child(top) {
            walk(e, &mut out);
        }
    }
    out
}

/// A long list of answers, sorted: what the character owns first, then
/// by name. Short lists (sides, attributes) keep the rules' order.
fn sort_options(options: &mut [String], owned: &[String]) {
    if options.len() <= 8 {
        return;
    }
    options.sort_by_key(|a| (!owned.contains(a), a.to_lowercase()));
}

/// The selected record's purchase card, under its row in the results:
/// the choices (rating, grade, quantity, a bonus selection, a mount's
/// options), what it costs and changes, what stands in the way, and
/// Add. Returns whether Add was clicked.
#[allow(clippy::too_many_arguments)]
fn purchase_card(ui: &mut egui::Ui, c: &mut Catalog, cx: &CardCtx, sheet: &Sheet, lang: &Language) -> bool {
    let ws = theme::ws(ui);
    let Some((slot_i, index)) = c.selected else { return false };
    let Some(slot) = c.slots.get(slot_i) else { return false };
    let tag = slot.kind.tag;
    let file = slot.kind.file;
    let doc = slot.doc.clone();
    let recs = data::records(&doc, slot.kind.data_container, slot.kind.data_item);
    let Some(r) = recs.get(index).copied() else { return false };
    let grade = c.grade(slot);
    let grade_list = slot.grades.clone();
    let name = lang.data_name(file, &r.id(), &r.name());
    let mut add = false;
    let mut to_compare = false;
    let top = ui.cursor().top();
    ui.add_space(6.0);
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 6.0);
    let caption = |ui: &mut egui::Ui, t: &str| {
        ui.label(RichText::new(t).size(11.5).color(ws.muted));
    };

    // Labels wrap (the table's cells truncate).
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    // A custom item: what it is, to change here (the rest of the card
    // follows it: its tiles, price, what it does to the sheet).
    if items::custom::is_custom(r.el()) {
        if let Some(spec) = c.custom_spec(&r.id()).cloned() {
            let cats: Vec<String> = {
                let mut v: Vec<String> = recs.iter().map(|x| x.category()).filter(|x| !x.is_empty()).collect();
                v.sort();
                v.dedup();
                v
            };
            let focus = std::mem::take(&mut c.focus_custom_name);
            if let Some(new) = custom_form(ui, tag, &spec, &cats, file, lang, true, focus) {
                // Shown at once; its record is made again after drawing.
                if let Some(x) = c.customs.iter_mut().find(|(i, _)| i.eq_ignore_ascii_case(&r.id())) {
                    x.1 = new.clone();
                }
                c.custom_edit = Some((slot_i, r.id(), new));
            }
        }
    }
    // The rating the card is at (the stepper below keeps it in range).
    let rating = match rating_max(r) {
        0 => c.purchase.rating,
        max => c.purchase.rating.clamp(r.el().get_i32("minrating").unwrap_or(1).clamp(1, max), max),
    };
    // What it takes of the target's room is said by the room below.
    let tiles: Vec<Fact> = cx.worked_out(kind_stats(tag, r, rating, lang)).into_iter().filter(|(s, _)| cx.room.is_none() || !matches!(s.key, "takes" | "slots")).map(|(s, raw)| Fact { label: s.label, text: s.text, tip: raw, ..Default::default() }).collect();
    // The tiles wait for what goes under them: with nothing between, the
    // price joins them in one grid.
    let mut facts = tiles;
    if comes_with(r).next().is_some() {
        fact_tiles(ui, &std::mem::take(&mut facts));
        comes_with_ui(ui, r, lang);
    }

    // A spell's options (`SelectSpell`'s checkboxes), for this one.
    if tag == "spell" {
        fact_tiles(ui, &std::mem::take(&mut facts));
        let extended_area = r.get("descriptor").split(',').any(|d| d.trim().eq_ignore_ascii_case("Extended Area"));
        let can_extend = r.category() == "Detection" && !extended_area;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::check_box(ui, c.spell.0, &lang.tr("Limited")).on_hover_text(lang.tr("−2 drain, needs a fetish or focus")).clicked() {
                c.spell.0 = !c.spell.0;
            }
            if can_extend {
                if widgets::check_box(ui, c.spell.1, &lang.tr("Extended")).on_hover_text(lang.tr("Detection spells only: extended area, +2 drain")).clicked() {
                    c.spell.1 = !c.spell.1;
                }
            } else {
                c.spell.1 = false;
            }
            if widgets::check_box(ui, c.spell.2, &lang.tr("Alchemical Preparation")).on_hover_text(lang.tr("Brewed into a preparation instead of cast")).clicked() {
                c.spell.2 = !c.spell.2;
            }
        });
    }
    // The choices, each under its caption, side by side as they fit.
    let choice = c.choices.as_ref().and_then(|(_, v)| v.first().cloned());
    let mut missing_choice: Option<String> = None;
    let mut asks: Vec<(Ask, widgets::Block)> = Vec::new();
    let steps = |ui: &egui::Ui, min: i32, max: i32, v: i32| egui::vec2(widgets::stepper_width(ui, &min.to_string(), &max.to_string(), &v.to_string()), 24.0);
    // A quality with levels: the level to reach (`SelectQuality`'s
    // Level), from one above those taken to its limit.
    if tag == "quality" {
        match items::quality::level_limit(r.el(), cx.career) {
            Some(limit) => {
                let min = (cx.quality_taken + 1).min(limit);
                c.purchase.rating = c.purchase.rating.clamp(min, limit);
                let note = if cx.quality_taken > 0 { lang.tr_fmt("level {0} taken", &[&cx.quality_taken]) } else { String::new() };
                asks.push((Ask::Level(min, limit), widgets::Block { caption: lang.tr("Level"), note, size: steps(ui, min, limit, c.purchase.rating), ..Default::default() }));
            }
            None => c.purchase.rating = 0,
        }
    }
    // A power bought in levels: how many (up to Magic, or its own most).
    if tag == "power" {
        c.purchase.rating = c.purchase.rating.clamp(1, cx.power_max.max(1));
        if cx.power_max > 1 {
            asks.push((Ask::Level(1, cx.power_max), widgets::Block { caption: lang.tr("Level"), size: steps(ui, 1, cx.power_max, c.purchase.rating), ..Default::default() }));
        }
    }
    let max_rating = rating_max(r);
    if max_rating > 0 {
        let min = r.el().get_i32("minrating").unwrap_or(1).clamp(1, max_rating);
        let caption = r.el().child_text("ratinglabel").map(|l| if lang.has(&l) { lang.s(&l) } else { l }).filter(|l| !l.starts_with("String_") && !l.starts_with("Label_")).unwrap_or_else(|| lang.tr("Rating"));
        c.purchase.rating = c.purchase.rating.clamp(min, max_rating);
        asks.push((Ask::Rating(min), widgets::Block { caption, size: steps(ui, min, max_rating, c.purchase.rating), ..Default::default() }));
    }
    let single = tag == "gear" && items::edit::single_install(&r.category());
    if single {
        c.purchase.qty = 1.0;
    }
    if matches!(tag, "gear" | "drug") && !single {
        asks.push((Ask::Quantity, widgets::Block { caption: lang.tr("Quantity"), size: steps(ui, 1, 1000, c.purchase.qty as i32), ..Default::default() }));
    }
    if !grade_list.is_empty() {
        asks.push((Ask::Grade, widgets::Block { caption: lang.tr("Grade"), size: egui::vec2(150.0, 24.0), grow: true, ..Default::default() }));
    }
    // The bonus selection (an autosoft's model, a skill, a side): asked
    // here, with the other choices, in a searchable list. An accessory's
    // mount: the free mounts it fits, side by side.
    if let Some(ch) = &choice {
        let caption = lang.tr(&widgets::choice_caption(&ch.prompt, &r.name()));
        let mounts = ch.node == "mount" && !ch.options.is_empty() && ch.options.len() <= 6;
        let shown: Vec<String> = ch.options.iter().map(|o| lang.tr(o)).collect();
        let items: Vec<(&str, &str)> = shown.iter().map(|o| (o.as_str(), "")).collect();
        let w = if mounts { widgets::segmented_width(ui, &items, 24.0) } else { 180.0 };
        asks.push((Ask::Choice { mounts }, widgets::Block { caption, size: egui::vec2(w, 24.0), grow: !mounts, ..Default::default() }));
    }
    if !asks.is_empty() {
        fact_tiles(ui, &std::mem::take(&mut facts));
        ui.add_space(4.0);
        let (asks, blocks): (Vec<Ask>, Vec<widgets::Block>) = asks.into_iter().unzip();
        let widths = widgets::BlockRow::new(ui, blocks, ui.available_width(), 24.0);
        widths.show(ui, "ws_catalog_card_asks", |ui, i| match asks[i] {
            Ask::Level(min, max) => {
                widgets::stepper(ui, ("ws_catalog_card_level", r.id()), &mut c.purchase.rating, min, max, &lang.tr("Lower level"), &lang.tr("Raise level"));
            }
            Ask::Rating(min) => {
                widgets::rating_stepper(ui, &mut c.purchase.rating, min, max_rating, &lang.tr("Lower Rating"), &lang.tr("Raise Rating"));
            }
            Ask::Quantity => {
                widgets::qty_stepper(ui, "ws_catalog_qty", &mut c.purchase.qty, 1.0, 1000.0, 1.0, 0, &lang.tr("Lower"), &lang.tr("Raise"));
            }
            Ask::Grade => {
                let mut cur = grade.as_ref().map_or_else(|| "Standard".to_owned(), |g| g.name.clone());
                // A quality rules the current grade out (Cyber-snob and
                // Standard): the first one it allows instead.
                let blocked = |n: &str| cx.grade_blocks.iter().any(|(b, _)| n.contains(b.as_str()));
                if blocked(&cur) {
                    if let Some(g) = grade_list.iter().find(|g| !blocked(&g.name) && (cx.grades_offered.is_empty() || cx.grades_offered.contains(&g.name))) {
                        c.purchase.grade = Some(g.name.clone());
                        cur = g.name.clone();
                    }
                }
                crate::combo::Combo::from_id_salt("ws_catalog_card_grade").selected_text(cur.clone()).width(widths.width(i)).show_ui(ui, |ui| {
                    for g in &grade_list {
                        let label = format!("{} ({} ×{})", g.name, lang.tr("ess"), chummer_core::improvement::fmt_num(g.ess));
                        // Blocked by a quality: in the list, greyed, saying
                        // which. Not offered for this ware (its banned or
                        // forced grades, the Adapsin variants): left out.
                        if !cx.grades_offered.is_empty() && !cx.grades_offered.contains(&g.name) {
                            continue;
                        }
                        let why = cx.grade_blocks.iter().find(|(n, _)| g.name.contains(n.as_str())).map(|(_, from)| lang.tr_fmt("{0} rules this grade out", &[from]));
                        match why {
                            Some(w) => {
                                // Clearly weaker: a ⊘ and the faint text colour.
                                let weak = ws.muted.gamma_multiply(0.55);
                                ui.add_enabled(false, egui::Button::selectable(false, RichText::new(format!("{}  {label}", icons::PROHIBIT)).color(weak))).on_disabled_hover_text(w);
                            }
                            None => {
                                if crate::combo::selectable_label(ui, cur == g.name, label).clicked() {
                                    c.purchase.grade = Some(g.name.clone());
                                }
                            }
                        }
                    }
                });
            }
            Ask::Choice { mounts } => {
                let Some(ch) = &choice else { return };
                // (A text field as tall as the steppers beside it.)
                ui.spacing_mut().interact_size.y = 16.0;
                let mut text = c.purchase.answer.clone().unwrap_or_default();
                if mounts {
                    // (The first until another is picked.)
                    let shown: Vec<String> = ch.options.iter().map(|o| lang.tr(o)).collect();
                    let items: Vec<(&str, &str)> = shown.iter().map(|o| (o.as_str(), "")).collect();
                    let at = ch.options.iter().position(|o| *o == text).unwrap_or(0);
                    if let Some(i) = widgets::segmented(ui, &items, at, 24.0) {
                        text = ch.options[i].clone();
                    } else if text.is_empty() {
                        text = ch.options[0].clone();
                    }
                    if c.purchase.answer.as_deref() != Some(text.as_str()) {
                        c.purchase.answer = Some(text);
                    }
                } else if widgets::answer_picker(ui, "ws_catalog_card_choice", ch, &mut text, &lang.tr("Choose…"), widths.width(i)).changed() || c.purchase.answer.as_deref().unwrap_or("") != text {
                    c.purchase.answer = (!text.trim().is_empty()).then_some(text);
                }
            }
        });
    }
    if let Some(ch) = choice.as_ref().filter(|_| c.purchase.answer.as_deref().is_none_or(|a| a.trim().is_empty())) {
        missing_choice = Some(lang.tr(&widgets::choice_caption(&ch.prompt, &r.name())));
    }
    // A weapon mount's visibility, flexibility and control: the picks are
    // option ids in the purchase's answer; a category without one takes
    // its cheapest (what Add does without any).
    if !cx.mount_opts.is_empty() {
        fact_tiles(ui, &std::mem::take(&mut facts));
        let sep = items::vehicle::OPTION_SEP;
        let given: Vec<String> = c.purchase.answer.as_deref().unwrap_or("").split(sep).map(str::to_owned).collect();
        let mut picks: Vec<String> = cx
            .mount_opts
            .iter()
            .map(|(_, o)| o.iter().find(|o| given.contains(&o.id)).or_else(|| o.iter().min_by(|a, b| a.cost.total_cmp(&b.cost))).map(|o| o.id.clone()).unwrap_or_default())
            .collect();
        let mut changed = false;
        // The lists reach the card's right edge, as the tiles do.
        let label_w = cx.mount_opts.iter().map(|(c, _)| widgets::text_width(ui, &lang.tr(c), &FontId::proportional(11.5))).fold(0.0, f32::max).ceil();
        let w = (ui.available_width() - label_w - 10.0).max(160.0).floor();
        egui::Grid::new("ws_catalog_card_mount").num_columns(2).min_col_width(label_w).spacing([10.0, 6.0]).show(ui, |ui| {
            for ((cat, opts), pick) in cx.mount_opts.iter().zip(picks.iter_mut()) {
                caption(ui, &lang.tr(cat));
                let label = |o: &items::vehicle::MountOption| {
                    let name = lang.data_name(file, &o.id, &o.name);
                    let mut extra = Vec::new();
                    if o.cost > 0.0 {
                        extra.push(format!("+{}", format::nuyen(o.cost)));
                    }
                    if o.slots > 0 {
                        extra.push(lang.tr_fmt("+{0} slots", &[&o.slots]));
                    }
                    if o.avail != "0" && !o.avail.is_empty() {
                        extra.push(format!("{} +{}", lang.tr("Avail"), o.avail));
                    }
                    if extra.is_empty() { name } else { format!("{name}  ({})", extra.join(", ")) }
                };
                let cur = opts.iter().find(|o| &o.id == pick).map(label).unwrap_or_default();
                crate::combo::Combo::from_id_salt(("ws_catalog_mount_opt", *cat)).selected_text(cur).width(w).show_ui(ui, |ui| {
                    for o in opts {
                        if crate::combo::selectable_label(ui, &o.id == pick, label(o)).clicked() && &o.id != pick {
                            *pick = o.id.clone();
                            changed = true;
                        }
                    }
                });
                ui.end_row();
            }
        });
        // Also when a pick is no longer allowed (another vehicle).
        let joined = picks.join(&sep.to_string());
        if changed || c.purchase.answer.as_ref().is_some_and(|a| *a != joined) {
            c.purchase.answer = Some(joined);
        }
    }
    // What it costs and changes, as tiles too.
    ui.add_space(4.0);
    let after = c.preview.as_ref().and_then(|(_, p)| p.as_ref().ok());
    let avail = avail_at(r, c.purchase.rating, grade.as_ref()).map(|mut a| {
        a.value = (a.value + cx.avail_bonus).max(0);
        a
    });
    let base_cost = preview_cost(r, &c.purchase);
    let legal_mult = match avail.as_ref().map(|a| a.legality) {
        Some(Legality::Restricted) => cx.legal_mult.0,
        Some(Legality::Forbidden) => cx.legal_mult.1,
        _ => 1.0,
    };
    let static_cost = base_cost.map(|b| b * grade.as_ref().map_or(1.0, |g| g.cost) * legal_mult);
    let cost = match after {
        Some(a) if a.refused.is_none() => Some(cx.nuyen_now - a.nuyen),
        _ => static_cost,
    };
    let mut price = facts;
    {
        let note = match (&grade, base_cost) {
            (Some(g), Some(b)) if (g.cost - 1.0).abs() > 1e-9 => Some(format!("{} × {}", format::nuyen(b), chummer_core::improvement::fmt_num(g.cost))),
            _ => None,
        };
        // Bought through the pipeline: "−10%", the list price on hover.
        let discounted = (c.purchase.cost_multiplier - 0.9).abs() < 1e-9;
        let (mark, note) = match (discounted, static_cost, &cx.black_market) {
            (true, Some(v), Some(cat)) => {
                let list = lang.tr_fmt("List price {0}; 10% off through the black-market pipeline ({1})", &[&format::nuyen(v / 0.9), &lang.tr(cat)]);
                ("−10%", Some(note.map_or(list.clone(), |n| format!("{n}\n{list}"))))
            }
            _ => ("", note),
        };
        // Karma and points: what it costs and what that leaves of the
        // limits the budget strip does not show.
        if !goods(tag) {
            if let Some(a) = after {
                let karma = cx.karma_now - a.karma;
                if karma != 0 {
                    let label = if karma < 0 { lang.tr("Karma gained") } else { lang.tr("Karma") };
                    price.push(Fact { label, text: karma.abs().to_string(), ..Default::default() });
                }
                if let (Some(b), Some(n)) = (cx.budget.as_ref(), a.budget.as_ref()) {
                    let mut room = |label: String, was: i32, now: i32, limit: i32| {
                        if was != now {
                            let over = now > limit;
                            price.push(Fact { label, text: format!("{was} → {now} / {limit}"), color: over.then_some(ws.error), mark: over.then_some((icons::WARNING, ws.error)), ..Default::default() });
                        }
                    };
                    room(lang.tr("Positive qualities"), b.positive_quality_karma, n.positive_quality_karma, b.quality_limit);
                    room(lang.tr("Negative qualities"), b.negative_quality_karma, n.negative_quality_karma, b.quality_limit);
                    // Free spells (creation): what is left of them.
                    if b.free_spells.1 != n.free_spells.1 {
                        let over = n.free_spells.1 > b.free_spells.0;
                        price.push(Fact { label: lang.tr("Free spells"), text: format!("{} → {} / {}", b.free_spells.1, n.free_spells.1, b.free_spells.0), color: over.then_some(ws.warning), tip: if over { lang.tr("More than are free: the rest cost karma") } else { String::new() }, ..Default::default() });
                    }
                    if let (Some((total, was)), Some((_, now))) = (b.power_points, n.power_points) {
                        if (was - now).abs() > 1e-9 {
                            let f = chummer_core::improvement::fmt_num;
                            let over = now > total + 1e-9;
                            price.push(Fact { label: lang.tr("Power points"), text: format!("{} → {} / {}", f(was), f(now), f(total)), color: over.then_some(ws.error), mark: over.then_some((icons::WARNING, ws.error)), ..Default::default() });
                        }
                    }
                }
            }
        }
        // What the lifestyle it goes into costs from then on (in career
        // mode nothing is paid now).
        let monthly = after.and_then(|a| a.monthly);
        if let Some((was, now)) = monthly {
            price.push(Fact { label: lang.tr_fmt("Per {0}", &[&cx.per]), text: if (was - now).abs() < 0.5 { format::nuyen(now) } else { format!("{} → {}", format::nuyen(was), format::nuyen(now)) }, tip: cx.target_name.clone().unwrap_or_default(), ..Default::default() });
        }
        if goods(tag) && !(cx.career && monthly.is_some()) {
            price.push(Fact { label: lang.tr("Cost"), text: cost.map_or(String::new(), format::nuyen), note: mark.to_owned(), tip: note.unwrap_or_default(), ..Default::default() });
        }
        if let Some(a) = avail.as_ref().filter(|_| has_avail(tag)) {
            let over = cx.max_avail.is_some_and(|m| !a.add_to_parent && a.value > m);
            let (mark, tip) = match cx.max_avail {
                Some(m) if over => (Some((icons::WARNING, ws.warning)), lang.tr_fmt("Over the limit of {0}", &[&m])),
                Some(m) => (Some((icons::CHECK, ws.stun)), lang.tr_fmt("Within the limit of {0}", &[&m])),
                None => (None, String::new()),
            };
            let color = if over {
                ws.warning
            } else if a.legality == Legality::Forbidden {
                ws.error
            } else {
                ws.text
            };
            price.push(Fact { label: lang.tr("Availability"), text: a.to_string(), color: Some(color), mark, tip, ..Default::default() });
        }
        // Essence and nuyen before → after are the budget bar's (it shows
        // them while this record is picked); short of nuyen is said below.
        // The room it takes in what it goes into: "9 → 11 / 15".
        if let Some((used, total, need, cat, vehicle)) = cx.room {
            let f = chummer_core::improvement::fmt_num;
            let label = match cat {
                Some(cat) => lang.tr_fmt("{0} mod slots", &[&lang.tr(cat)]),
                None if vehicle => lang.tr("Mod slots"),
                None => lang.tr("Capacity"),
            };
            // Only what it adds can be refused (Add lets a 0 into a full one).
            let over = need > 0.0 && used + need > total + 1e-9;
            let text = if need > 0.0 { format!("{} → {} / {}", f(used), f(used + need), f(total)) } else { format!("{} / {}", f(used), f(total)) };
            let target = cx.target_name.clone().unwrap_or_default();
            let tip = lang.tr_fmt("{0}: {1} of {2} used; this takes {3}", &[&target, &f(used), &f(total), &f(need)]);
            let mark = Some(if over { (icons::X_CIRCLE, ws.error) } else { (icons::CHECK, ws.stun) });
            let tip = if over { cx.misfit.clone().unwrap_or(tip) } else { tip };
            price.push(Fact { label, text, color: over.then_some(ws.error), mark, tip, ..Default::default() });
        }
    }
    fact_tiles(ui, &price);
    let short_of_nuyen = after.is_some_and(|a| a.refused.is_some()) && cost.is_some_and(|c| cx.nuyen_now - c < 0.0);
    let nuyen_after = match after {
        Some(a) if a.refused.is_some() => cost.map(|c| cx.nuyen_now - c),
        Some(a) => Some(a.nuyen),
        None => cost.map(|c| cx.nuyen_now - c),
    };

    // What stands in the way (nothing shown when all is well).
    let mut blocked = false;
    let mut problems: Vec<(&str, String, Color32)> = Vec::new();
    for w in &cx.check_failures {
        problems.push((icons::WARNING, (w).to_string(), ws.warning));
        blocked = true;
    }
    // Full is said by the room above.
    if let Some(m) = cx.misfit.as_ref().filter(|_| !(cx.full && cx.room.is_some())) {
        problems.push((icons::X_CIRCLE, m.clone(), ws.error));
    }
    if let (Some(m), Some(a)) = (cx.max_avail, &avail) {
        if !a.add_to_parent && a.value > m {
            if c.purchase.free || c.ignore_avail {
                problems.push((icons::INFO, lang.tr_fmt("Availability {0} is above the limit of {1}: allowed.", &[&a.to_string(), &m]), ws.accent));
            } else {
                problems.push((icons::WARNING, lang.tr_fmt("Availability {0} is above the limit of {1}. Turn on Ignore availability by Add to add it anyway.", &[&a.to_string(), &m]), ws.warning));
                blocked = true;
            }
        }
    }
    // Short of nuyen: once, with by how much (the bar shows the after).
    if let Some(n) = nuyen_after.filter(|n| *n < 0.0) {
        let (icon, color) = if short_of_nuyen { (icons::X_CIRCLE, ws.error) } else { (icons::WARNING, ws.warning) };
        problems.push((icon, lang.tr_fmt("Not enough nuyen: {0} short.", &[&format::nuyen(-n)]), color));
    }
    if let Some(a) = after {
        if let Some(r) = &a.refused {
            if !short_of_nuyen {
                problems.push((icons::X_CIRCLE, (r).to_string(), ws.error));
            }
            blocked = true;
        }
        if a.sheet.essence < 0.0 {
            problems.push((icons::X_CIRCLE, lang.tr("Essence would drop below zero."), ws.error));
        }
    }
    let needs_parent = parent_of(tag).is_some() && c.purchase.parent.is_none();
    if let Some((_, Err(e))) = &c.preview {
        // Not blocking: the preview may lack an answer Add has. Without
        // a parent it fails for want of one, which the line below says.
        if !needs_parent {
            problems.push((icons::X_CIRCLE, (e).to_string(), ws.error));
        }
    }
    if needs_parent {
        problems.push((icons::INFO, lang.tr("Choose where to install it: select an item in your list."), ws.muted));
    }

    // Add, with how it is paid: free (whatever its price or
    // availability), or paid whatever its availability. Both are for
    // this purchase only.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let can = !blocked && !needs_parent && missing_choice.is_none();
        let why = match &missing_choice {
            Some(m) => lang.tr_fmt("Choose the {0} first", &[&m.to_lowercase()]),
            None if short_of_nuyen && problems.is_empty() => after.and_then(|a| a.refused.clone()).unwrap_or_default(),
            None => lang.tr("Fix the problems above first"),
        };
        let free = c.purchase.free;
        let priced = goods(tag);
        let mut parts = vec![widgets::InbuiltSwitch {
            on: &mut c.purchase.free,
            glyph: icons::GIFT,
            tip: if tag == "lifestylequality" { lang.tr("Free: it adds nothing to the lifestyle's cost (a GM's gift, a story reward).") } else if priced { lang.tr("Free: add at no cost, whatever its price or availability (a GM's gift, a find). The history says it was free; in career mode the ledger records it.") } else { lang.tr("Free: add it without paying karma (a GM's gift, a story reward). The history says it was free.") },
            usable: true,
        }];
        // Availability: only what has one.
        if has_avail(tag) {
            parts.push(widgets::InbuiltSwitch {
                on: &mut c.ignore_avail,
                glyph: icons::PROHIBIT,
                tip: if free { lang.tr("Free things ignore availability anyway") } else { lang.tr("Ignore availability: add it whatever its availability, at its price (the GM allowed it, or a quality the app does not cover). The history says so, and creation does not count it as an error.") },
                usable: !free,
            });
        }
        if let Some(cat) = &cx.black_market {
            parts.push(widgets::InbuiltSwitch {
                on: &mut c.black_market,
                glyph: icons::TAG,
                tip: if free { lang.tr("Free things cost nothing anyway") } else { lang.tr_fmt("Black-market pipeline ({0}): buy at 10% off. Turn off to buy it another way, for this purchase.", &[&lang.tr(cat)]) },
                usable: !free,
            });
        }
        if cx.gm && c.purchase.parent.is_none() && chummer_core::hidden::KINDS.iter().any(|(_, t)| *t == tag || tag == "bioware") {
            parts.push(widgets::InbuiltSwitch {
                on: &mut c.hidden,
                glyph: icons::EYE_SLASH,
                tip: lang.tr("Hidden: the player doesn't know they have it, and it counts all the same. It costs nothing."),
                usable: true,
            });
        }
        let resp = widgets::split_button(ui, icons::PLUS, &lang.tr("Add"), can, &mut parts, 28.0);
        if c.hidden {
            // (Money gone with no reason for it would give it away.)
            c.purchase.free = true;
        }
        let tip = match &cx.target_name {
            Some(t) => lang.tr_fmt("Add {0} to {1} (Enter)", &[&name, t]),
            None => lang.tr_fmt("Add {0} (Enter)", &[&name]),
        };
        let resp = if can { resp.on_hover_text(tip) } else { resp.on_hover_text(why) };
        if can && resp.clicked() {
            add = true;
        }
        ui.add_space(6.0);
        let full = c.compare.len() >= COMPARE_MAX;
        let resp = ui.add_enabled_ui(!full, |ui| widgets::icon_button(ui, icons::SCALES, 28.0)).inner;
        if resp.on_hover_text(lang.tr("Add to comparison")).on_disabled_hover_text(lang.tr_fmt("Up to {0} records", &[&COMPARE_MAX])).clicked() {
            to_compare = true;
        }
    });

    // Two checks can find the same problem; say it once.
    let mut seen = BTreeSet::new();
    problems.retain(|(_, t, _)| seen.insert(t.clone()));
    for (g, t, col) in &problems {
        widgets::icon_line(ui, g, t, *col, ws.text);
    }

    // What else it changes on the sheet.
    if let Some(a) = after {
        let mut lines: Vec<(String, String, String)> = Vec::new();
        let init = |s: &Sheet| format!("{} + {}d6", s.initiative, s.initiative_dice);
        if init(&a.sheet) != init(sheet) {
            lines.push((lang.tr("Initiative"), init(sheet), init(&a.sheet)));
        }
        for at in ATTRIBUTES {
            let (b, x) = (sheet.attr(at), a.sheet.attr(at));
            if b != x {
                lines.push((lang.tr(at), b.to_string(), x.to_string()));
            }
        }
        if a.sheet.armor != sheet.armor {
            lines.push((lang.tr("Armor"), sheet.armor.to_string(), a.sheet.armor.to_string()));
        }
        let limits = |s: &Sheet| format!("{} / {} / {}", s.limit_physical, s.limit_mental, s.limit_social);
        if limits(&a.sheet) != limits(sheet) {
            lines.push((lang.tr("Limits"), limits(sheet), limits(&a.sheet)));
        }
        if (a.sheet.physical_cm, a.sheet.stun_cm) != (sheet.physical_cm, sheet.stun_cm) {
            let cm = |s: &Sheet| format!("{} / {}", s.physical_cm, s.stun_cm);
            lines.push((lang.tr("Condition Monitor"), cm(sheet), cm(&a.sheet)));
        }
        if !lines.is_empty() {
            change_list(ui, &lines);
        }
        pool_lines(ui, &a.pools, tag == "weapon", lang);
    }

    if to_compare {
        // The rating has a line of its own; the grade goes with the name.
        let short = match &grade {
            Some(g) if g.name != "Standard" => format!("{name} ({})", g.name),
            _ => name.clone(),
        };
        // The kind's own values, then what it does to the sheet (only
        // where it does something), then its price.
        let mut stats = Vec::new();
        if max_rating > 0 {
            stats.push(Stat { key: "rating", label: lang.tr("Rating"), text: c.purchase.rating.to_string(), num: None, better: None });
        }
        stats.extend(cx.worked_out(kind_stats(tag, r, c.purchase.rating, lang)).into_iter().map(|(s, _)| s));
        let ess = after.map(|a| sheet.essence - a.sheet.essence).filter(|e| !grade_list.is_empty() || e.abs() > 1e-9);
        if let Some(e) = ess {
            stats.push(Stat { key: "ess", label: lang.tr("Essence"), text: format::essence(e, cx.decimals), num: Some(e), better: Some(Better::Lower) });
        }
        if let Some(a) = after {
            let (d, dd) = (a.sheet.initiative - sheet.initiative, a.sheet.initiative_dice - sheet.initiative_dice);
            let text = match (d, dd) {
                (0, 0) => None,
                (0, dd) => Some(format!("{dd:+}d6")),
                (d, 0) => Some(format!("{d:+}")),
                (d, dd) => Some(format!("{d:+} {dd:+}d6")),
            };
            if let Some(text) = text {
                // A die is worth 3.5 on average.
                stats.push(Stat { key: "init", label: lang.tr("Initiative"), text, num: Some(f64::from(d) + 3.5 * f64::from(dd)), better: Some(Better::Higher) });
            }
        }
        if let Some(a) = &avail {
            // Not marked best: 3F is not plainly better than 4.
            stats.push(Stat { key: "avail", label: lang.tr("Availability"), text: a.to_string(), num: None, better: None });
        }
        if let Some(v) = cost {
            stats.push(Stat { key: "cost", label: lang.tr("Cost"), text: format::nuyen(v), num: Some(v), better: Some(Better::Lower) });
        }
        let entry = Compared { tag, name: short, rating: c.purchase.rating, stats };
        c.compare.retain(|x| (x.tag, &x.name, x.rating) != (entry.tag, &entry.name, entry.rating));
        c.compare.push(entry);
    }
    if !c.compare.is_empty() {
        compare_table(ui, c, lang);
    }

    // The record's data, folded.
    if widgets::fold_line(ui, egui::Id::new("ws_catalog_card_data"), &lang.tr("All data")) {
        egui::ScrollArea::vertical().id_salt("ws_catalog_card_data_scroll").max_height(220.0).show(ui, |ui| {
            crate::browser::record_fields(ui, r.el(), 0);
        });
    }
    ui.add_space(6.0);
    c.card_h = (ui.cursor().top() - top).max(60.0);
    add
}

/// The comparison, in the card: the records kept side by side, one
/// column each (its name, its kind's icon, an × to drop it), and a line
/// for each value that decides buying them ([`Compared::stats`]). A
/// line no record has a value for is left out; a record without one
/// shows "—". Where "better" is clear-cut (less cost, more armor) and
/// the records differ, the best is marked; values all the same are
/// muted.
fn compare_table(ui: &mut egui::Ui, c: &mut Catalog, lang: &Language) {
    let ws = theme::ws(ui);
    let mut clear = false;
    let mut drop = None;
    ui.horizontal(|ui| {
        ui.label(widgets::overline(&lang.tr("Compare"), &ws));
        if widgets::button(ui, None, &lang.tr("Clear"), Look::Ghost, 20.0).clicked() {
            clear = true;
        }
    });
    // The lines: every key in the order the records first give it, the
    // kinds' own values first, then what they do to the sheet, then
    // availability and cost (records of different kinds line up).
    let mut keys: Vec<(&'static str, String)> = Vec::new();
    for e in &c.compare {
        for s in &e.stats {
            if !s.text.is_empty() && !keys.iter().any(|(k, _)| *k == s.key) {
                keys.push((s.key, s.label.clone()));
            }
        }
    }
    let rank = |k: &str| match k {
        "rating" => 0,
        "ess" | "init" => 2,
        "avail" => 3,
        "cost" => 4,
        _ => 1,
    };
    keys.sort_by_key(|(k, _)| rank(k));
    // Which is better only means something among records of one kind
    // (a vehicle is not a cheaper mod).
    let family = |t: &'static str| if t == "bioware" { "cyberware" } else { t };
    let one_kind = c.compare.iter().all(|e| family(e.tag) == family(c.compare[0].tag));
    let n = c.compare.len();
    let gap = 8.0;
    let label_w = 104.0;
    let col_w = ((ui.available_width() - label_w - n as f32 * gap - 4.0) / n.max(1) as f32).clamp(72.0, 200.0);
    let cell = |ui: &mut egui::Ui, w: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.allocate_ui_with_layout(egui::vec2(w, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.x = 3.0;
            add(ui);
        });
    };
    // Head: each record's name (cut, whole on hover) and its ×.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        cell(ui, label_w, &mut |_| {});
        for (i, e) in c.compare.iter().enumerate() {
            cell(ui, col_w, &mut |ui| {
                ui.label(icons::icon(kind_icon(e.tag), 12.0, ws.muted));
                let name_w = (ui.available_width() - 22.0).max(20.0);
                ui.allocate_ui_with_layout(egui::vec2(name_w, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_width(name_w);
                    ui.add(egui::Label::new(RichText::new(&e.name).size(12.0).color(ws.text)).truncate());
                });
                if widgets::icon_button(ui, icons::X, 18.0).on_hover_text(lang.tr("Remove")).clicked() {
                    drop = Some(i);
                }
            });
        }
    });
    for (k, label) in &keys {
        let vals: Vec<Option<&Stat>> = c.compare.iter().map(|e| e.stats.iter().find(|s| s.key == *k && !s.text.is_empty())).collect();
        // The best value, where better is clear-cut and they differ.
        let nums: Vec<f64> = vals.iter().filter_map(|v| v.and_then(|s| s.num)).collect();
        let better = vals.iter().flatten().find_map(|s| s.better);
        let best = match better {
            Some(b) if one_kind && nums.len() >= 2 && nums.iter().any(|x| (x - nums[0]).abs() > 1e-9) => Some(match b {
                Better::Higher => nums.iter().copied().fold(f64::MIN, f64::max),
                Better::Lower => nums.iter().copied().fold(f64::MAX, f64::min),
            }),
            _ => None,
        };
        let same = n >= 2 && vals.iter().all(|v| v.map(|s| &s.text) == vals[0].map(|s| &s.text));
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            cell(ui, label_w, &mut |ui| {
                ui.add(egui::Label::new(RichText::new(label).size(11.0).color(ws.muted)).truncate());
            });
            for v in &vals {
                // A value is never cut: it wraps in its column.
                ui.allocate_ui_with_layout(egui::vec2(col_w, 18.0), egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true), |ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing.x = 3.0;
                    match v {
                        None => {
                            ui.label(widgets::mono("—", 11.5, ws.muted));
                        }
                        Some(s) => {
                            let top = best.is_some() && s.num.is_some_and(|x| best.is_some_and(|b| (x - b).abs() < 1e-9));
                            let color = if top {
                                ws.accent
                            } else if same {
                                ws.muted
                            } else {
                                ws.text
                            };
                            let r = ui.add(egui::Label::new(widgets::mono(&s.text, 11.5, color)).wrap());
                            if top {
                                ui.label(icons::icon(icons::STAR, 10.0, ws.accent)).on_hover_text(lang.tr("Best of these"));
                                r.on_hover_text(lang.tr("Best of these"));
                            }
                        }
                    }
                });
            }
        });
    }
    if clear {
        c.compare.clear();
    } else if let Some(i) = drop {
        c.compare.remove(i);
    }
}


/// The fields of a custom item on its card: its name and category, then
/// its kind's parameters (two to a line), what is missing under them.
/// Returns the spec when something changed.
/// `focus`: the name field takes the keys, its text selected (the item
/// was just made).
#[allow(clippy::too_many_arguments)]
pub(crate) fn custom_form(ui: &mut egui::Ui, tag: &str, spec: &items::custom::CustomSpec, cats: &[String], file: &str, lang: &Language, header: bool, focus: bool) -> Option<items::custom::CustomSpec> {
    use items::custom::{check_field, fields, FieldKind};
    let ws = theme::ws(ui);
    let mut s = spec.clone();
    let mut changed = false;
    if header {
        ui.horizontal(|ui| {
        ui.label(icons::icon(icons::PENCIL_SIMPLE, 13.0, ws.accent));
        ui.label(RichText::new(lang.tr("Your custom item")).font(widgets::bold(12.5)).color(ws.text));
        ui.label(RichText::new(lang.tr("Saved with the character; Add buys it as any item")).size(11.0).color(ws.muted));
        });
    }
    // Rows of label and field, two to a line, labels on one line each.
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let label_w = 96.0;
    let field_w = ((ui.available_width() - 2.0 * label_w - 30.0) / 2.0).clamp(90.0, 200.0);
    let caption = |ui: &mut egui::Ui, t: &str| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(label_w, 24.0), Sense::hover());
        ui.painter().text(egui::pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, t, FontId::proportional(11.5), ws.muted);
    };
    ui.horizontal(|ui| {
        caption(ui, &lang.tr("Name"));
        let r = widgets::text_field_with_id(ui, egui::Id::new(("ws_custom_name", tag)), &mut s.name, &lang.tr("Name"), field_w);
        if focus {
            widgets::focus_select_all(ui.ctx(), r.id, s.name.chars().count());
        }
        changed |= r.changed();
        ui.add_space(10.0);
        caption(ui, &lang.tr(if tag == "quality" { "Type" } else { "Category" }));
        let shown = if s.category.is_empty() { lang.tr("None") } else { lang.data_name(file, "", &s.category) };
        crate::combo::Combo::from_id_salt(("ws_custom_cat", tag)).selected_text(shown).width(field_w).show_ui(ui, |ui| {
            for cat in cats {
                if crate::combo::selectable_label(ui, s.category == *cat, lang.data_name(file, "", cat)).clicked() {
                    s.category = cat.clone();
                    changed = true;
                }
            }
        });
    });
    let (notes, short): (Vec<&items::custom::Field>, Vec<&items::custom::Field>) = fields(tag).iter().partition(|f| f.kind == FieldKind::Note);
    for pair in short.chunks(2) {
        ui.horizontal(|ui| {
            for (j, fl) in pair.iter().copied().enumerate() {
                if j == 1 {
                    ui.add_space(10.0);
                }
                caption(ui, &lang.tr(fl.label));
                let mut v = s.get(fl.key).to_owned();
                let bad = check_field(fl, &v).is_some();
                match fl.kind {
                    // Several: a check box each (at least one stays on).
                    FieldKind::Several(opts) => {
                        let on: Vec<&str> = v.split('/').filter(|x| !x.is_empty()).collect();
                        let mut now: Vec<&str> = on.clone();
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for o in opts.iter().copied() {
                                let is = on.contains(&o);
                                if widgets::check_box(ui, is, &lang.tr(o)).clicked() {
                                    if is && now.len() > 1 {
                                        now.retain(|x| *x != o);
                                    } else if !is {
                                        now.push(o);
                                    }
                                }
                            }
                        });
                        now.sort_by_key(|x| opts.iter().position(|o| o == x));
                        v = now.join("/");
                    }
                    FieldKind::Choice(opts) => {
                        let items: Vec<(&str, &str)> = opts.iter().map(|o| (*o, "")).collect();
                        let at = opts.iter().position(|o| *o == v).unwrap_or(0);
                        if let Some(i) = widgets::segmented(ui, &items, at, 22.0) {
                            v = opts[i].to_owned();
                        }
                    }
                    _ => {
                        let r = widgets::text_field(ui, &mut v, fl.default, field_w);
                        let r = if fl.hint.is_empty() { r } else { r.on_hover_text(lang.tr(fl.hint)) };
                        if bad {
                            ui.painter().rect_stroke(r.rect.expand(1.0), CornerRadius::same(5), egui::Stroke::new(1.0_f32, ws.error), egui::StrokeKind::Outside);
                        }
                    }
                }
                if v != s.get(fl.key) {
                    s.set(fl.key, v);
                    changed = true;
                }
            }
        });
    }
    // A description: its own lines, the width of the form.
    for fl in notes {
        ui.horizontal_top(|ui| {
            caption(ui, &lang.tr(fl.label));
            let mut v = s.get(fl.key).to_owned();
            let w = (ui.available_width() - 4.0).max(200.0);
            let r = ui.add(egui::TextEdit::multiline(&mut v).desired_rows(3).desired_width(w).hint_text(lang.tr(fl.hint)));
            if r.changed() {
                s.set(fl.key, v);
                changed = true;
            }
        });
    }
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    for p in items::custom::problems(tag, &s) {
        widgets::icon_line(ui, icons::WARNING, &lang.tr(&p), ws.warning, ws.text);
    }
    ui.add_space(4.0);
    changed.then_some(s)
}

// ---------------------------------------------------------------------------
// Records: what the catalog reads of them
// ---------------------------------------------------------------------------

/// The extra columns of gear and the like (header, data field); the
/// catalog shows slots and capacity at the rating shown.
fn item_columns(tag: &str) -> &'static [(&'static str, &'static str)] {
    match tag {
        "gear" => &[("Rating", "rating"), ("Cap", "capacity"), ("Avail", "avail"), ("Cost", "cost")],
        "cyberware" | "bioware" => &[("Ess", "ess"), ("Cap", "capacity"), ("Avail", "avail"), ("Cost", "cost")],
        "armor" | "armormod" => &[("Armor", "armor"), ("Cap", "armorcapacity"), ("Avail", "avail"), ("Cost", "cost")],
        "weapon" => &[("DV", "damage"), ("AP", "ap"), ("Avail", "avail"), ("Cost", "cost")],
        "accessory" => &[("Mount", "mount"), ("Avail", "avail"), ("Cost", "cost")],
        "mod" => &[("Slots", "slots"), ("Avail", "avail"), ("Cost", "cost")],
        "weaponmount" => &[("Slots", "slots"), ("Avail", "avail"), ("Cost", "cost")],
        "vehicle" => &[("Handl", "handling"), ("Speed", "speed"), ("Accel", "accel"), ("Body", "body"), ("Armor", "armor"), ("Pilot", "pilot"), ("Sensor", "sensor"), ("Seats", "seats"), ("Avail", "avail"), ("Cost", "cost")],
        "lifestyle" => &[("Cost", "cost")],
        "lifestylequality" => &[("LP", "lp"), ("Cost", "cost")],
        _ => &[],
    }
}

/// Kinds that must go inside another item: (parent container, parent tag).
pub fn parent_of(tag: &str) -> Option<(&'static str, &'static str)> {
    match tag {
        "armormod" => Some(("armors", "armor")),
        "accessory" => Some(("weapons", "weapon")),
        "lifestylequality" => Some(("lifestyles", "lifestyle")),
        "mod" | "weaponmount" => Some(("vehicles", "vehicle")),
        _ => None,
    }
}

/// already taken, and (while creating, `max_avail` > 0) availability at
/// the default rating above the limit.
pub(crate) fn unavailable_reasons(tag: &str, r: Record<'_>, check: &Check<'_>, max_avail: i32) -> Vec<String> {
    let ch = check.ch;
    let mut why = requirements::unmet(r.el(), check);
    if tag == "quality" && requirements::remaining_quality_slots(r.el(), ch) == Some(0) {
        why.push("already taken".into());
    }
    if !ch.created && max_avail > 0 {
        let a = Availability::parse(&r.get("avail"), rating_default(r), 0, &expr::NoAttributes);
        if !a.add_to_parent && a.value > max_avail {
            why.push(format!("availability {a} is above {max_avail}"));
        }
    }
    why
}

/// The highest rating a record allows (`<rating>`), 0 when it has none.
pub(crate) fn rating_max(r: Record<'_>) -> i32 {
    // Armor mods say `maxrating` (no `rating`).
    let t = match r.get("rating") {
        t if t.trim().is_empty() => r.get("maxrating"),
        t => t,
    };
    if t.trim().is_empty() {
        return 0;
    }
    expr::parse_plain(&t).map(|v| v as i32).unwrap_or(6)
}

pub(crate) fn rating_default(r: Record<'_>) -> i32 {
    let max = rating_max(r);
    if max == 0 {
        0
    } else {
        r.el().get_i32("minrating").unwrap_or(1).clamp(0, max).max(1)
    }
}

/// Cost at the chosen rating and quantity, when it is a plain expression.
pub(crate) fn preview_cost(r: Record<'_>, p: &Purchase) -> Option<f64> {
    let raw = r.get("cost");
    if raw.trim().is_empty() || raw.contains("Variable") || raw.contains("Parent") || raw.contains("Gear") {
        return None;
    }
    let min = r.el().get_i32("minrating").unwrap_or(0).to_string();
    let s = expr::fixed_values(raw.trim(), p.rating).replace("MinRating", &min).replace("Rating", &p.rating.to_string());
    let v = if expr::needs_evaluation(&s) { expr::evaluate_num(&s).ok()? } else { expr::parse_plain(&s)? };
    Some(v * p.qty() * if p.cost_multiplier > 0.0 { p.cost_multiplier } else { 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values that decide a purchase are numbers at the rating, not
    /// formulas: every armor's armor ("+2" too), every mod's slots
    /// ("Rating * 3", FixedValues), at its lowest and highest rating.
    #[test]
    fn kind_stats_are_worked_out() {
        let store = chummer_core::data::DataStore::discover().unwrap();
        let lang = Language::default();
        let mut varies = Vec::new();
        for tag in ["armor", "armormod", "mod", "weaponmount", "gear", "cyberware", "accessory", "weapon", "vehicle"] {
            let kind = items::kind(tag).unwrap();
            let doc = store.doc(kind.file).unwrap();
            for r in data::records(&doc, kind.data_container, kind.data_item) {
                let max = rating_max(r).max(1);
                for rating in [r.el().get_i32("minrating").unwrap_or(1).clamp(1, max), max] {
                    let stats = kind_stats(tag, r, rating, &lang);
                    for st in &stats {
                        if st.text == lang.tr("By vehicle") {
                            varies.push(r.name());
                            continue;
                        }
                        if matches!(st.key, "slots" | "capacity" | "takes" | "armor" | "armoradd") {
                            assert!(st.num.is_some(), "{tag} {} R{rating}: {} {:?}", r.name(), st.label, st.text);
                            assert!(!st.text.contains("Rating") && !st.text.contains('('), "{tag} {} R{rating}: {:?}", r.name(), st.text);
                        }
                    }
                    let raw = r.get("armor");
                    let raw = raw.trim().trim_start_matches('+');
                    if matches!(tag, "armor" | "armormod") && !raw.is_empty() && raw != "0" && !raw.contains("Rating") {
                        assert!(stats.iter().any(|s| s.key.starts_with("armor")), "{tag} {} R{rating}: armor {raw:?} not shown", r.name());
                    }
                }
            }
        }
    }

    /// Adding into a sensor: "Installed" counts what is in that sensor,
    /// not the same function in the character's other sensors.
    #[test]
    fn installed_counts_the_target_only() {
        let store = chummer_core::data::DataStore::discover().unwrap();
        let doc = store.doc("gear.xml").unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Barrett.chum5");
        let mut ch = Character::load(&path).unwrap();
        let rec = |n: &str| data::find(&doc, "gears", "gear", n).unwrap();
        let mut sensors = Vec::new();
        for _ in 0..3 {
            let s = items::add("gear", &mut ch, &store, rec("Sensor Array"), &Purchase { rating: 2, ..Default::default() }).unwrap();
            items::add("gear", &mut ch, &store, rec("Laser Range Finder"), &Purchase { parent: Some(s.clone()), ..Default::default() }).unwrap();
            sensors.push(s);
        }
        let key = rec("Laser Range Finder").id().to_lowercase();
        let all = owned_items(&ch, &chummer_core::sections::GEAR, None);
        assert_eq!(all.get(&key).map(Vec::len), Some(3));
        let one = owned_items(&ch, &chummer_core::sections::GEAR, Some(&sensors[1]));
        assert_eq!(one.get(&key).map(Vec::len), Some(1));
    }
}
