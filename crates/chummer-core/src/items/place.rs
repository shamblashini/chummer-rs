//! Where an item may go: inside another item, at the top level of its
//! list, or in a location. One rule for buying into a place (the
//! Workspace catalog's fit check) and for moving an owned item there
//! ([`move_item`], `Command::MoveItem`).
//!
//! The rules are the ones the selection dialogs apply when an item is
//! bought into a parent:
//!
//! - the kinds an item takes ([`edit::child_kinds`]); gear only into gear
//!   that is a container ([`edit::is_gear_container`]);
//! - gear: the parent's `addoncategory` list (`SelectGear`), or its
//!   `allowgear` categories in ware and accessories;
//! - ware: `requireparent` or a `[n]` capacity and no `mountsto` to go
//!   into ware, no `requireparent` at the top level, the parent's
//!   `allowsubsystems` categories (`SelectCyberware`);
//! - `required/parentdetails` and `forbidden/parentdetails` of the item,
//!   checked against the parent (`ProcessFilterOperationNode`);
//! - accessories: a free mount on the weapon (`SelectWeaponAccessory`);
//!   underbarrel weapons from "Underbarrel Weapons"; weapons in a mount
//!   from its `weaponmountcategories`;
//! - free capacity, with the item's capacity evaluated at its rating,
//!   when the settings enforce capacity (`EnforceCapacity`).
//!
//! Chummer itself only re-parents gear by drag and drop
//! (`MoveGearParent`, `MoveVehicleGearParent`, which check cycles only)
//! and moves top-level armor, weapons and vehicles between locations;
//! chummer-rs moves every kind under the purchase rules
//! (docs/deviations.md).

use serde::{Deserialize, Serialize};

use crate::character::Character;
use crate::data::{DataStore, Record};
use crate::xml::{Element, Node};

use super::edit::{self, find, tag_of};
use super::{linked, weapon};

/// Where an item goes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Dest {
    /// Inside the item with this guid.
    Item(String),
    /// At the top level of its list, in no location.
    Top,
    /// At the top level, in the location with this guid.
    Location(String),
}

/// Why an item cannot go somewhere. [`Misfit::template`] gives an
/// English sentence with `{0}` = the item and `{1}` = the place, for
/// translation; [`Misfit::message`] fills it in.
#[derive(Debug, Clone, PartialEq)]
pub enum Misfit {
    /// The item or the place is not there.
    Missing,
    /// Into itself or something inside it.
    Itself,
    /// Data-included in its parent (`IncludedInParent`).
    Included,
    /// Into another section (gear of a vehicle into an armor…).
    OtherList,
    /// The place does not take this kind of item.
    Kind,
    /// The place takes only these categories.
    Category(Vec<String>),
    /// The item's `parentdetails` rule.
    Required,
    /// Kinds that only exist inside another item.
    NeedsParent,
    /// No free mount on the weapon.
    NoMount,
    /// Not enough free capacity: used, total, needed; `slots`: a
    /// vehicle's mod slots.
    Full { used: f64, total: f64, need: f64, slots: bool },
    /// Not enough mod slots in a vehicle's Rigger 5 category.
    FullCategory { used: f64, total: f64, need: f64, category: &'static str },
    /// The kind has no locations, or that location is gone.
    NoLocation,
    /// The place has one, and takes no more.
    Already,
    /// The place lacks what it needs: any of these.
    Needs(Vec<String>),
    /// The place has this, which rules it out.
    Excluded(String),
}

impl Misfit {
    /// The sentence and its extra arguments (after the item and place).
    pub fn template(&self) -> (&'static str, Vec<String>) {
        let n = crate::improvement::fmt_num;
        match self {
            Misfit::Missing => ("That item is no longer there.", vec![]),
            Misfit::Itself => ("{0} can't go inside itself.", vec![]),
            Misfit::Included => ("{0} comes with its parent item and can't be moved on its own.", vec![]),
            Misfit::OtherList => ("{0} can only be moved within its own list.", vec![]),
            Misfit::Kind | Misfit::Required => ("{0} can't be installed in {1}.", vec![]),
            Misfit::Category(c) => ("{1} only takes {2}.", vec![c.join(", ")]),
            Misfit::NeedsParent => ("{0} has to be installed in another item.", vec![]),
            Misfit::NoMount => ("{1} has no free mount for {0}.", vec![]),
            Misfit::Full { used, total, need, slots: true } => ("{1} is full ({2}/{3} mod slots used; {0} needs {4}).", vec![n(*used), n(*total), n(*need)]),
            Misfit::FullCategory { used, total, need, category } => ("{1} has no room in {5} ({2}/{3} mod slots used; {0} needs {4}).", vec![n(*used), n(*total), n(*need), (*category).to_owned()]),
            Misfit::Full { used, total, need, slots: false } => ("{1} is full ({2}/{3} capacity used; {0} needs {4}).", vec![n(*used), n(*total), n(*need)]),
            Misfit::NoLocation => ("{0} can't be put in a location.", vec![]),
            Misfit::Already => ("{1} already has {0}.", vec![]),
            Misfit::Needs(what) => ("{0} needs one of these: {2}.", vec![what.join(", ")]),
            Misfit::Excluded(what) => ("{0} doesn't go with {2}.", vec![what.clone()]),
        }
    }

    /// The English message for item `item` and place `place`.
    pub fn message(&self, item: &str, place: &str) -> String {
        let (t, extra) = self.template();
        let mut s = t.replace("{0}", item).replace("{1}", place);
        for (i, a) in extra.iter().enumerate() {
            s = s.replace(&format!("{{{}}}", i + 2), a);
        }
        s
    }
}

/// What is being placed: an owned item, or a data record being bought.
#[derive(Debug, Clone, Copy)]
pub enum Candidate<'a> {
    Owned(&'a str),
    /// A record of kind `tag` (`items::KINDS`) at `rating`.
    Record { tag: &'a str, rec: &'a Element, rating: i32 },
}

/// The top-level container items of kind `tag` live in.
pub fn top_container(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "gear" => "gears",
        "cyberware" | "bioware" => "cyberwares",
        "armor" => "armors",
        "weapon" => "weapons",
        "vehicle" => "vehicles",
        _ => return None,
    })
}

/// Containers whose items [`root_container`] looks through.
const ROOTS: &[&str] = &["gears", "cyberwares", "armors", "weapons", "vehicles", "lifestyles"];

/// The top-level container (of [`ROOTS`]) the item is in, at any depth.
pub fn root_container(ch: &Character, guid: &str) -> Option<&'static str> {
    // With an item index (`edit::with_index`): the list on its path (guids
    // are unique in a character).
    if let Some(top) = edit::indexed_top(&ch.doc, guid) {
        if let Some(r) = ROOTS.iter().copied().find(|r| *r == top.name) {
            return Some(r);
        }
    }
    fn holds(e: &Element, guid: &str) -> bool {
        e.get_eq_ignore_case("guid", guid) || e.elements().any(|c| holds(c, guid))
    }
    ROOTS.iter().copied().find(|c| ch.doc.child(c).is_some_and(|c| c.elements().any(|e| holds(e, guid))))
}

/// The child list an item of kind `tag` goes into inside `parent`.
fn child_list(parent: &Element, tag: &str) -> Option<&'static str> {
    Some(match (parent.name.as_str(), tag) {
        ("gear", "gear") => "children",
        ("cyberware", "cyberware" | "bioware") => "children",
        ("cyberware" | "armor" | "armormod" | "accessory" | "vehicle", "gear") => "gears",
        ("armor", "armormod") => "armormods",
        ("weapon", "accessory") => "accessories",
        ("weapon", "weapon") => "underbarrel",
        ("weaponmount" | "mod", "weapon") => "weapons",
        ("vehicle", "mod") => "mods",
        ("vehicle", "weaponmount") => "weaponmounts",
        ("lifestyle", "lifestylequality") => "lifestylequalities",
        _ => return None,
    })
}

/// A comma list of a saved field, trimmed, without empties.
fn list(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_owned()).filter(|x| !x.is_empty()).collect()
}

/// The data element of an owned item (else the saved one).
fn data_of(store: &DataStore, e: &Element) -> Element {
    edit::with_record(store, e, |r| r.el().clone()).unwrap_or_else(|| e.clone())
}

/// `ProcessFilterOperationNode` for `parentdetails` and `weapondetails`:
/// children are ANDed (or ORed); `OR`/`AND`/`NOR`/`NAND` nest, `NONE`
/// holds when there is no parent, `@NOT` inverts; a field compares with
/// `==` (default), `!=`, `contains`, `exists` or the number comparisons
/// (`greaterthan`, `lessthanequals`…) against the parent's field of that
/// name, any of them matching (all with `checktype="all"`). A field with
/// fields inside (`accessorymounts/mount`) is matched against the
/// parent's field of that name the same way.
pub fn filter_matches(parent: Option<&Element>, op: &Element, or: bool) -> bool {
    let mut any = false;
    for c in op.elements() {
        let invert = c.attr("NOT").is_some();
        let r = match c.name.to_ascii_uppercase().as_str() {
            "OR" => filter_matches(parent, c, true) != invert,
            "NOR" => filter_matches(parent, c, true) == invert,
            "AND" => filter_matches(parent, c, false) != invert,
            "NAND" => filter_matches(parent, c, false) == invert,
            "NONE" => parent.is_none() != invert,
            _ => match parent {
                None => invert,
                Some(p) => {
                    let operation = c.attr("operation").unwrap_or("==").to_ascii_lowercase();
                    let targets: Vec<&Element> = p.children_named(&c.name).collect();
                    if operation == "exists" {
                        !targets.is_empty() != invert
                    } else {
                        let all = c.attr("checktype") == Some("all");
                        let one = |t: &Element| -> bool {
                            if t.elements().next().is_some() && c.elements().next().is_some() {
                                return filter_matches(Some(t), c, c.attr("OR").is_some()) != invert;
                            }
                            field_matches(t.text().trim(), c.text().trim(), &operation) != invert
                        };
                        if all { targets.iter().all(|t| one(t)) } else { targets.iter().any(|t| one(t)) }
                    }
                }
            },
        };
        if or && r {
            return true;
        }
        if !or && !r {
            return false;
        }
        any = true;
    }
    !or || !any
}

/// One field of [`filter_matches`]: the parent's text `have` against the
/// filter's `want` under `operation` (lower case). Empty matches empty
/// only, and only for `==`.
fn field_matches(have: &str, want: &str, operation: &str) -> bool {
    if have.is_empty() || want.is_empty() {
        return have.is_empty() == want.is_empty() && matches!(operation, "==" | "equals");
    }
    let num = |s: &str| s.trim_start_matches('+').parse::<i64>().ok();
    let cmp = |f: fn(i64, i64) -> bool| num(have).zip(num(want)).is_some_and(|(a, b)| f(a, b));
    match operation {
        "!=" | "<>" | "doesnotequal" | "notequals" => !have.eq_ignore_ascii_case(want),
        "contains" | "like" => have.to_lowercase().contains(&want.to_lowercase()),
        "greaterthan" | ">" => cmp(|a, b| a > b),
        "greaterthanequals" | "greaterthanorequals" | "greaterthanequalto" | "greaterthanorequalto" | ">=" => cmp(|a, b| a >= b),
        // Chummer: "less than" is "not at least", so a value that is not
        // a number counts as less.
        "lessthan" => !cmp(|a, b| a >= b),
        "lessthanequals" | "lessthanequalto" | "lessthanorequals" | "lessthanorequalto" => !cmp(|a, b| a > b),
        _ => have.eq_ignore_ascii_case(want),
    }
}

/// The `required` / `forbidden` `parentdetails` of a data element against
/// a parent (its data element), as `SelectCyberware` / `SelectGear` test
/// them.
fn parent_rules_ok(data: &Element, parent: Option<&Element>) -> bool {
    details_ok(data, "parentdetails", parent)
}

/// The `required` / `forbidden` `<key>` filters of a data element
/// (`parentdetails`, `weapondetails`) against `parent`'s data element.
pub fn details_ok(data: &Element, key: &str, parent: Option<&Element>) -> bool {
    if let Some(f) = data.child("forbidden").and_then(|f| f.child(key)) {
        if filter_matches(parent, f, false) {
            return false;
        }
    }
    if let Some(r) = data.child("required").and_then(|r| r.child(key)) {
        if !filter_matches(parent, r, false) {
            return false;
        }
    }
    true
}

/// What an item uses of its parent's capacity: `[n]` of `capacity`
/// (`armorcapacity` in armor and armor mods) at `rating`; vehicle mods
/// their slots.
pub fn need_in(parent: &Element, item: &Element, tag: &str, rating: i32) -> f64 {
    match (parent.name.as_str(), tag) {
        ("vehicle", "mod" | "weaponmount") => super::armor::rating_value(&item.get("slots"), rating).max(0.0),
        ("armor" | "armormod", _) => edit::parse_capacity(&item.get("armorcapacity"), rating).1,
        _ => {
            if item.get_bool("addtoparentcapacity").unwrap_or(false) || item.child("addtoparentcapacity").is_some_and(|c| c.text().trim().is_empty()) {
                return 0.0;
            }
            let need = edit::parse_capacity(&item.get("capacity"), rating).1;
            // A bag or rig counts each item (`edit::capacity`).
            if edit::holds_items(parent) { need.max(1.0) } else { need }
        }
    }
}

/// The settings' "Enforce capacity" (`EnforceCapacity`, on unless the
/// settings say otherwise).
pub fn enforces_capacity(ch: &Character, engine: &crate::engine::Engine) -> bool {
    engine.settings().resolve_for(ch).is_none_or(|s| s.flag("enforcecapacity"))
}

/// Whether `cand` can go to `dest`. `enforce`: refuse what does not fit
/// the free capacity ([`enforces_capacity`]).
pub fn check(ch: &Character, store: &DataStore, cand: Candidate<'_>, dest: &Dest, enforce: bool) -> Result<(), Misfit> {
    check_in(ch, store, cand, dest, enforce, None)
}

/// [`check`] with the vehicle rules (a vehicle's room by Rigger 5
/// category, [`Host::with_rules`]).
pub fn check_in(ch: &Character, store: &DataStore, cand: Candidate<'_>, dest: &Dest, enforce: bool, rules: Option<&super::vehicle::VehicleRules>) -> Result<(), Misfit> {
    // The data record of an owned item is looked up (and copied) only
    // when a check needs it.
    let (tag, rec, item, rating): (String, Option<&Element>, Option<&Element>, i32) = match cand {
        Candidate::Owned(g) => {
            let e = find(ch, g).ok_or(Misfit::Missing)?;
            if edit::is_included(ch, g) {
                return Err(Misfit::Included);
            }
            (tag_of(e).to_owned(), None, Some(e), e.get_i32("rating").unwrap_or(0))
        }
        Candidate::Record { tag, rec, rating } => (tag.to_owned(), Some(rec), None, rating),
    };
    let owned = match cand {
        Candidate::Owned(g) => Some(g),
        Candidate::Record { .. } => None,
    };
    // The record, else the saved item when it has none (`data_of`).
    let needs_parent = || {
        matches!(tag.as_str(), "armormod" | "accessory" | "mod" | "weaponmount" | "lifestylequality")
            || match (rec, item) {
                (Some(r), _) => r.child("requireparent").is_some(),
                (None, Some(e)) => edit::with_record(store, e, |r| r.el().child("requireparent").is_some()).unwrap_or_else(|| e.child("requireparent").is_some()),
                (None, None) => false,
            }
    };
    match dest {
        Dest::Top | Dest::Location(_) => {
            let Some(container) = top_container(&tag) else { return Err(Misfit::NeedsParent) };
            if needs_parent() {
                return Err(Misfit::NeedsParent);
            }
            if let Some(g) = owned {
                let from = root_container(ch, g);
                if from != Some(container) && !gear_crosses(store, item, &tag, from, Some(container)) {
                    return Err(Misfit::OtherList);
                }
            }
            if let Dest::Location(l) = dest {
                let lc = match tag.as_str() {
                    "gear" => "gearlocations",
                    "armor" => "armorlocations",
                    "weapon" => "weaponlocations",
                    "vehicle" => "vehiclelocations",
                    _ => return Err(Misfit::NoLocation),
                };
                let known = ch.doc.child(lc).is_some_and(|c| c.children_named("location").any(|e| e.get_eq_ignore_case("guid", l)));
                if !known {
                    return Err(Misfit::NoLocation);
                }
            }
            Ok(())
        }
        Dest::Item(pg) => {
            let host = Host::of(ch, store, pg).ok_or(Misfit::Missing)?;
            let host = match rules {
                Some(r) => host.with_rules(r),
                None => host,
            };
            let mut here = false;
            if let Some(g) = owned {
                let mut inside = Vec::new();
                edit::subtree_guids(item.expect("owned"), &mut inside);
                if inside.iter().any(|x| x.eq_ignore_ascii_case(pg)) {
                    return Err(Misfit::Itself);
                }
                let from = root_container(ch, g);
                let into_ware = tag == "weapon" && host.tag == "cyberware" && from == Some("weapons");
                if from != host.root && !into_ware && !gear_crosses(store, item, &tag, from, host.root) {
                    return Err(Misfit::OtherList);
                }
                here = edit::parent(ch, g).is_some_and(|p| p.get_eq_ignore_case("guid", pg)) || item.is_some_and(|w| linked::is_placed(w) && w.get_eq_ignore_case("parentid", pg));
            }
            let owned_data;
            let data = match (rec, item) {
                (Some(r), _) => r,
                (None, Some(e)) => {
                    owned_data = data_of(store, e);
                    &owned_data
                }
                (None, None) => unreachable!("an owned item or a record"),
            };
            host.takes(&tag, data, item, rating, enforce, here)
        }
    }
}

/// Gear moves between the character's gear and a vehicle's
/// (`Gear.MoveToVehicle` and back: ammunition for a mounted weapon, a
/// toolkit stowed in a car), when nothing in it grants a bonus (those
/// would follow the character or the vehicle differently).
fn gear_crosses(store: &DataStore, item: Option<&Element>, tag: &str, from: Option<&str>, to: Option<&str>) -> bool {
    if tag != "gear" || !matches!((from, to), (Some("gears"), Some("vehicles")) | (Some("vehicles"), Some("gears"))) {
        return false;
    }
    fn plain(store: &DataStore, e: &Element) -> bool {
        let d = data_of(store, e);
        d.child("bonus").is_none() && d.child("wirelessbonus").is_none() && e.child("children").is_none_or(|c| c.children_named("gear").all(|k| plain(store, k)))
    }
    item.is_some_and(|e| plain(store, e))
}

/// A parent item with what the checks need from it, looked up once (the
/// catalog checks every record it lists against its target).
#[derive(Debug, Clone)]
pub struct Host {
    pub el: Element,
    tag: String,
    kinds: Vec<&'static str>,
    cats: Vec<String>,
    /// Gear allowed by name (`allowgear/gearname`), besides `cats`.
    names: Vec<String>,
    data: Element,
    /// (used, total).
    pub capacity: Option<(f64, f64)>,
    /// A vehicle under Rigger 5: each mod category's room
    /// ([`Host::with_rules`]); `capacity` is then not checked for mods.
    pub categories: Option<Vec<super::vehicle::CategorySlots>>,
    root: Option<&'static str>,
}

/// A kind of item an owned item takes inside it: what its "Add …"
/// commands offer and the Workspace catalog sells when it is the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// The kind (`items::KINDS`).
    pub tag: &'static str,
    /// Its English name here ("Vehicle mod", "Underbarrel weapon").
    pub label: &'static str,
    /// The categories it takes; empty = any. Gear: the parent's
    /// `addoncategory` (gear, armor) or `allowgear` (ware, accessories);
    /// ware: the parent's subsystems; weapons: "Underbarrel Weapons" on a
    /// weapon, the mount's `weaponmountcategories`.
    pub categories: Vec<String>,
}

/// The category of the nanoware that lives in a hard nanohive.
const NANOWARE: &str = "Hard Nanoware";

/// The kinds an owned item takes inside it, most natural first (a
/// vehicle: mods, weapon mounts, gear; a weapon: accessories, an
/// underbarrel weapon; armor: mods, gear; ware: ware, gear). Gear only
/// into gear that is a container ([`edit::is_gear_container`]); a full
/// weapon mount takes nothing. The same list the purchase rules
/// ([`Host::takes`]) check against.
pub fn accepts(ch: &Character, store: &DataStore, guid: &str) -> Vec<Accepted> {
    let Some(el) = find(ch, guid) else { return Vec::new() };
    let tag = tag_of(el);
    let mut out: Vec<Accepted> = edit::child_kinds(ch, guid).into_iter().map(|k| Accepted { tag: k.tag, label: k.label, categories: Vec::new() }).collect();
    if tag == "vehicle" {
        let at = out.iter().position(|a| a.tag == "mod").map_or(0, |i| i + 1);
        out.insert(at, Accepted { tag: "weaponmount", label: "Weapon mount", categories: Vec::new() });
    }
    // Saved ware and accessories may not carry their data's `allowgear`.
    if matches!(el.name.as_str(), "cyberware" | "accessory") && !out.iter().any(|a| a.tag == "gear") && data_of(store, el).child("allowgear").is_some() {
        out.push(Accepted { tag: "gear", label: "Gear", categories: Vec::new() });
    }
    // Ware around a weapon: one, until it has it.
    let weapons = linked::categories(store, el);
    if !weapons.is_empty() && linked::weapons_of(&ch.doc, guid).is_empty() {
        out.insert(0, Accepted { tag: "weapon", label: "Weapon", categories: Vec::new() });
    }
    // A nanohive's "gear" is nanoware, which is ware.
    if el.name == "cyberware" && gear_categories(ch, store, el, guid) == [NANOWARE] {
        out.retain(|a| a.tag != "gear");
        out.push(Accepted { tag: "cyberware", label: "Cyberware", categories: vec![NANOWARE.into()] });
        return out;
    }
    if tag == "gear" && !edit::is_gear_container(ch, store, guid) && gear_names(store, el).is_empty() {
        out.retain(|a| a.tag != "gear");
    }
    for a in out.iter_mut() {
        a.categories = match (tag, a.tag) {
            (_, "gear") => gear_categories(ch, store, el, guid),
            (_, "cyberware" | "bioware") => list(&el.get("subsystems")),
            ("weapon", "weapon") => vec!["Underbarrel Weapons".into()],
            ("armor", "armormod") => armor_mod_categories(el, &data_of(store, el)),
            ("cyberware" | "bioware", "weapon") => weapons.clone(),
            (_, "weapon") => list(&el.get("weaponmountcategories")),
            _ => Vec::new(),
        };
    }
    out
}

/// The armor mod categories an armor takes (`SelectArmorMod`'s allowed
/// categories): General, the armor's category and name and its
/// `addmodcategory` list, or only its `forcemodcategory`. A Ballistic
/// Mask's "Customized" option is offered on masks, not on every jacket.
pub fn armor_mod_categories(armor: &Element, data: &Element) -> Vec<String> {
    let of = |k: &str| -> Vec<String> { data.children_named(k).map(|c| c.text().trim().to_owned()).filter(|c| !c.is_empty()).collect() };
    let forced = of("forcemodcategory");
    if !forced.is_empty() {
        return forced;
    }
    let mut out = vec!["General".to_owned()];
    let field = |k: &str| Some(data.get(k)).filter(|v| !v.is_empty()).unwrap_or_else(|| armor.get(k));
    for c in [field("category"), field("name")].into_iter().chain(of("addmodcategory")) {
        if !c.is_empty() && !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// The gear categories an item takes: `addoncategory` of gear and armor
/// (`SelectGear`'s allowed categories), `allowgear/gearcategory` of ware
/// and weapon accessories (`CyberwareGearAdd`, the accessory's "Add
/// Gear"). Empty when any category may.
fn gear_categories(ch: &Character, store: &DataStore, el: &Element, guid: &str) -> Vec<String> {
    match el.name.as_str() {
        "cyberware" | "accessory" => {
            let of = |e: &Element| -> Vec<String> { e.child("allowgear").map(|a| a.children_named("gearcategory").map(|c| c.text().trim().to_owned()).filter(|c| !c.is_empty()).collect()).unwrap_or_default() };
            let saved = of(el);
            if saved.is_empty() { of(&data_of(store, el)) } else { saved }
        }
        // A bag or rig: anything.
        _ if edit::holds_items(el) => Vec::new(),
        _ => {
            let cats = edit::addon_categories(ch, store, guid);
            // A commlink or deck without a list: what runs on it.
            if cats.is_empty() && edit::is_matrix_host(el) && !edit::holds_items(el) {
                return edit::MATRIX_CONTENTS.iter().map(|c| (*c).to_owned()).collect();
            }
            // Gear that holds gear only because its data put some in it (a
            // program's plug-ins, a commlink's built-in parts), with no
            // list and no room: more of the kinds it holds, not a medkit.
            // Room (capacity) or "Holds items" make a real container.
            if cats.is_empty() && el.name == "gear" && edit::capacity(ch, guid).is_none() {
                let mut held: Vec<String> = el.child("children").into_iter().flat_map(|c| c.children_named("gear")).map(|g| g.get("category")).filter(|c| !c.is_empty()).collect();
                held.sort();
                held.dedup();
                return held;
            }
            cats
        }
    }
}

/// `allowgear/gearcategory` of a record.
fn gear_kinds(data: &Element) -> Vec<String> {
    data.child("allowgear").map(|a| a.children_named("gearcategory").map(|c| c.text().trim().to_owned()).collect()).unwrap_or_default()
}

/// Gear an item allows by name (`allowgear/gearname` of ware and weapon
/// accessories, e.g. Built-in Medkit: the medkits; `allowgear/name` of
/// gear: an instrument's synthlinks).
fn gear_names(store: &DataStore, el: &Element) -> Vec<String> {
    if el.name == "gear" {
        return data_of(store, el).child("allowgear").map(|a| a.children_named("name").map(|c| c.text().trim().to_owned()).filter(|c| !c.is_empty()).collect()).unwrap_or_default();
    }
    if !matches!(el.name.as_str(), "cyberware" | "accessory") {
        return Vec::new();
    }
    let of = |e: &Element| -> Vec<String> { e.child("allowgear").map(|a| a.children_named("gearname").map(|c| c.text().trim().to_owned()).filter(|c| !c.is_empty()).collect()).unwrap_or_default() };
    let saved = of(el);
    if saved.is_empty() { of(&data_of(store, el)) } else { saved }
}

impl Host {
    pub fn of(ch: &Character, store: &DataStore, guid: &str) -> Option<Host> {
        let el = find(ch, guid)?.clone();
        let tag = tag_of(&el).to_owned();
        let accepted = accepts(ch, store, guid);
        let kinds = accepted.iter().map(|a| a.tag).collect();
        let cats = accepted.into_iter().find(|a| a.tag == "gear").map(|a| a.categories).unwrap_or_default();
        let names = gear_names(store, &el);
        Some(Host { tag, kinds, cats, names, data: data_of(store, &el), capacity: edit::capacity(ch, guid), categories: None, root: root_container(ch, guid), el })
    }

    /// A vehicle's room as the settings count it ([`super::vehicle::room`]):
    /// by Rigger 5 category, or one total.
    pub fn with_rules(mut self, rules: &super::vehicle::VehicleRules) -> Host {
        if self.tag == "vehicle" {
            match super::vehicle::room(&self.el, rules) {
                super::vehicle::Room::Slots { used, total } => self.capacity = Some((f64::from(used), f64::from(total))),
                super::vehicle::Room::Categories(c) => self.categories = Some(c),
            }
        }
        self
    }

    /// The room an item of kind `tag` would take in, and what it needs
    /// there at `rating`: (used, total, need, the Rigger 5 category).
    /// `None` when nothing limits it.
    pub fn room_for(&self, tag: &str, data: &Element, item: Option<&Element>, rating: i32) -> Option<(f64, f64, f64, Option<&'static str>)> {
        let need = need_in(&self.el, item.unwrap_or(data), tag, rating);
        if let (Some(cats), true) = (&self.categories, matches!(tag, "mod" | "weaponmount")) {
            let cat = super::vehicle::slot_category(tag, item.unwrap_or(data))?;
            let c = cats.iter().find(|c| c.category == cat)?;
            return Some((f64::from(c.used), f64::from(c.total), need, Some(cat)));
        }
        let (used, total) = self.capacity?;
        Some((used, total, need, None))
    }

    /// Whether it takes an item of kind `tag` with data element `data`
    /// (and saved element `item`, when owned) at `rating`. `here`: the
    /// item is in it already (no capacity check).
    pub fn takes(&self, tag: &str, data: &Element, item: Option<&Element>, rating: i32, enforce: bool, here: bool) -> Result<(), Misfit> {
        let ptag = self.tag.as_str();
        // A full weapon mount no longer lists weapons; the one already in
        // it may stay.
        if !self.kinds.contains(&tag) && !(here && ptag == "weaponmount") {
            return Err(Misfit::Kind);
        }
        let category = data.get("category");
        match tag {
            "gear" => {
                // On armor: what fits its capacity (`[n]` of armorcapacity:
                // holsters, a commlink on the sleeve) or a custom item
                // (`SelectGear.ShowArmorCapacityOnly`), not a medkit.
                if ptag == "armor" && !data.get("armorcapacity").contains('[') && category != "Custom" && !super::custom::is_custom(data) {
                    return Err(Misfit::Kind);
                }
                let restricted = !self.cats.is_empty() || !self.names.is_empty();
                let by_cat = self.cats.iter().any(|c| c.eq_ignore_ascii_case(&category));
                let by_name = self.names.iter().any(|n| *n == data.get("name"));
                if restricted && !by_cat && !by_name {
                    let mut allowed = self.cats.clone();
                    allowed.extend(self.names.iter().cloned());
                    return Err(Misfit::Category(allowed));
                }
            }
            "cyberware" if category == NANOWARE && gear_kinds(&self.data).iter().any(|c| c == NANOWARE) => {}
            "cyberware" | "bioware" => {
                if !(data.child("requireparent").is_some() || data.get("capacity").contains('[')) || data.child("mountsto").is_some() {
                    return Err(Misfit::Kind);
                }
                let subs = list(&self.el.get("subsystems"));
                if !subs.is_empty() && !subs.iter().any(|c| c.eq_ignore_ascii_case(&category)) {
                    return Err(Misfit::Category(subs));
                }
            }
            "accessory" => {
                // What the weapon must be (`weapondetails`: a bayonet on a
                // rifle-sized weapon, a stock on what has a stock mount),
                // then a free mount for it.
                if !details_ok(data, "weapondetails", Some(&self.data)) {
                    return Err(Misfit::Required);
                }
                if !here && weapon::mount_options(&self.el, Record(data)).is_empty() {
                    return Err(Misfit::NoMount);
                }
            }
            "armormod" => {
                let cats = armor_mod_categories(&self.el, &self.data);
                if !category.is_empty() && !cats.iter().any(|c| c.eq_ignore_ascii_case(&category)) {
                    return Err(Misfit::Category(cats));
                }
            }
            "lifestylequality" => super::lifestyle::quality_fits(&self.el, data, here)?,
            "weapon" if ptag == "weapon" => {
                if !category.eq_ignore_ascii_case("Underbarrel Weapons") {
                    return Err(Misfit::Category(vec!["Underbarrel Weapons".into()]));
                }
                if !details_ok(data, "weapondetails", Some(&self.data)) {
                    return Err(Misfit::Required);
                }
                // It takes its mount (Under), which must be free.
                let mount = data.get("mount");
                if !here && !mount.is_empty() && !matches!(mount.as_str(), "None" | "Internal") && !mount.split('/').any(|m| weapon::free_mounts(&self.el).iter().any(|f| f == m)) {
                    return Err(Misfit::NoMount);
                }
            }
            "weapon" if self.el.name == "cyberware" => {
                let cats = list(&self.data.get("weaponcategories"));
                // `weaponfilter`: a gun, not one that is an implant already.
                if !cats.iter().any(|c| c.eq_ignore_ascii_case(&category)) || (item.is_none() && (data.get_bool("cyberware").unwrap_or(false) || data.child("hide").is_some())) {
                    return Err(Misfit::Category(cats));
                }
            }
            "weapon" => {
                let cats = list(&self.el.get("weaponmountcategories"));
                if !cats.is_empty() && !cats.iter().any(|c| c.eq_ignore_ascii_case(&category)) {
                    return Err(Misfit::Category(cats));
                }
            }
            _ => {}
        }
        if !parent_rules_ok(data, Some(&self.data)) {
            return Err(Misfit::Required);
        }
        if here {
            return Ok(());
        }
        if enforce {
            if let Some((used, total, need, category)) = self.room_for(tag, data, item, rating) {
                if need > 0.0 && used + need > total + 1e-9 {
                    return Err(match category {
                        Some(category) => Misfit::FullCategory { used, total, need, category },
                        None => Misfit::Full { used, total, need, slots: self.tag == "vehicle" },
                    });
                }
            }
        }
        Ok(())
    }
}

/// The item's place now, as a [`Dest`].
pub fn current(ch: &Character, guid: &str) -> Option<Dest> {
    let e = find(ch, guid)?;
    if linked::is_placed(e) {
        return Some(Dest::Item(e.get("parentid")));
    }
    if let Some(p) = edit::parent(ch, guid) {
        return Some(Dest::Item(p.get("guid")));
    }
    let l = e.get("location");
    Some(if l.is_empty() || !edit::has_location(ch, guid) { Dest::Top } else { Dest::Location(l) })
}

/// Take an item out of the document, keeping its improvements. An
/// `<underbarrel>` left empty goes too.
fn take(doc: &mut Element, guid: &str) -> Option<Element> {
    let at = doc.children.iter().position(|n| matches!(n, Node::Element(c) if edit::is_item(c) && c.get_eq_ignore_case("guid", guid)));
    if let Some(i) = at {
        if let Node::Element(e) = doc.children.remove(i) {
            return Some(e);
        }
    }
    let mut found = None;
    for c in doc.elements_mut() {
        if let Some(e) = take(c, guid) {
            found = Some(e);
            break;
        }
    }
    // The wrapper the item sat in, if it is an underbarrel left empty.
    if found.is_some() {
        doc.children.retain(|n| !matches!(n, Node::Element(u) if u.name == "underbarrel" && u.elements().next().is_none()));
    }
    found
}

/// Whether every item above `guid` is equipped (so its improvements are
/// on when it is).
fn ancestors_on(ch: &Character, guid: &str) -> bool {
    let mut cur = guid.to_owned();
    for _ in 0..32 {
        match edit::parent(ch, &cur) {
            Some(p) => {
                if !edit::is_equipped(p) {
                    return false;
                }
                cur = p.get("guid");
            }
            None => return true,
        }
    }
    true
}

/// Set a ware and the ware inside it to `grade` and, when it picks a
/// side, `side` (`SelectCyberware` forces the parent's grade and side on
/// what is bought into it).
fn follow_parent_ware(store: &DataStore, w: &mut Element, grade: &str, side: &str) {
    if w.name != "cyberware" {
        return;
    }
    let data = data_of(store, w);
    if data.get("forcegrade").is_empty() && !grade.is_empty() {
        w.set_child_text("grade", grade);
    }
    if !side.is_empty() && data.child("selectside").is_some() {
        w.set_child_text("location", side);
    }
    if let Some(kids) = w.child_mut("children") {
        for k in kids.elements_mut() {
            follow_parent_ware(store, k, grade, side);
        }
    }
}

/// Move an owned item to `dest` under the purchase rules ([`check`]).
/// Its guid stays, so the improvements it made stay with it; when the
/// move puts it under an unequipped item (or takes it out of one), its
/// improvements are switched off (or on) as equipping would. Costs,
/// essence and capacity are computed from the tree, so they follow by
/// themselves. Returns false when it is already there.
pub fn move_item(ch: &mut Character, store: &DataStore, guid: &str, dest: &Dest, enforce: bool) -> Result<bool, Misfit> {
    check(ch, store, Candidate::Owned(guid), dest, enforce)?;
    let here = current(ch, guid);
    if here.as_ref() == Some(dest) {
        return Ok(false);
    }
    let was_on = ancestors_on(ch, guid);
    let old_parent = edit::parent(ch, guid).map(|p| p.get("guid"));
    let mut el = take(&mut ch.doc, guid).ok_or(Misfit::Missing)?;
    let tag = tag_of(&el).to_owned();
    if linked::is_placed(&el) {
        linked::release(&mut el);
    }
    // A weapon's `parentid` naming the item it sat in follows it.
    if el.name == "weapon" {
        let pid = el.get("parentid");
        if !pid.is_empty() && old_parent.as_deref().is_some_and(|o| o.eq_ignore_ascii_case(&pid)) {
            let new = match dest {
                Dest::Item(p) => p.clone(),
                _ => String::new(),
            };
            el.set_child_text("parentid", new);
        }
    }
    match dest {
        Dest::Item(pg) => {
            let parent = edit::find(ch, pg).cloned().ok_or(Misfit::Missing)?;
            if tag == "weapon" && parent.name == "cyberware" {
                linked::put(store, &mut el, &parent);
                ch.items_mut("weapons").push(el);
                linked::grant(ch, store, pg);
                ch.dirty = true;
                return Ok(true);
            }
            let list = child_list(&parent, &tag).ok_or(Misfit::Kind)?;
            if el.child("location").is_some() && el.name != "cyberware" {
                el.set_child_text("location", "");
            }
            match el.name.as_str() {
                "accessory" => {
                    let data = data_of(store, &el);
                    // Mounts of the new weapon, without this accessory.
                    let mut w = parent.clone();
                    if let Some(a) = w.child_mut("accessories") {
                        a.children.retain(|n| !matches!(n, Node::Element(x) if x.get_eq_ignore_case("guid", guid)));
                    }
                    let options = weapon::mount_options(&w, Record(&data));
                    let mount = el.get("mount");
                    let mount = if options.contains(&mount) { mount } else { options.into_iter().next().unwrap_or_else(|| "None".into()) };
                    el.set_child_text("mount", &mount);
                    let extra = el.get("extramount");
                    if !extra.is_empty() && extra != "None" {
                        let free: Vec<String> = edit::free_mounts(ch, pg);
                        if !free.contains(&extra) || extra == mount {
                            el.set_child_text("extramount", "None");
                        }
                    }
                }
                "cyberware" if parent.name == "cyberware" => follow_parent_ware(store, &mut el, &parent.get("grade"), &parent.get("location")),
                _ => {}
            }
            let p = super::find_by_guid_mut(&mut ch.doc, pg).ok_or(Misfit::Missing)?;
            p.child_or_insert(list).push(el);
        }
        Dest::Top | Dest::Location(_) => {
            let container = top_container(&tag).ok_or(Misfit::NeedsParent)?;
            let loc = match dest {
                Dest::Location(l) => l.clone(),
                _ => String::new(),
            };
            if matches!(el.name.as_str(), "gear" | "armor" | "weapon" | "vehicle") {
                el.set_child_text("location", loc);
            }
            ch.items_mut(container).push(el);
        }
    }
    ch.dirty = true;
    let now_on = ancestors_on(ch, guid);
    let own_on = find(ch, guid).is_some_and(edit::is_equipped);
    if was_on != now_on && own_on {
        edit::set_tree_enabled(ch, guid, now_on);
        if now_on {
            let mut guids = Vec::new();
            if let Some(e) = find(ch, guid) {
                edit::subtree_guids(e, &mut guids);
            }
            for g in guids {
                edit::refresh_wireless(ch, store, &g);
            }
        }
    }
    Ok(true)
}

/// The display name of the place for messages: the parent's name, the
/// location's name, or "the top level".
pub fn place_name(ch: &Character, dest: &Dest) -> String {
    match dest {
        Dest::Item(g) => find(ch, g).map(|e| e.get("name")).unwrap_or_else(|| "that item".into()),
        Dest::Top => "the top level".into(),
        Dest::Location(l) => ["gearlocations", "armorlocations", "weaponlocations", "vehiclelocations"]
            .iter()
            .filter_map(|c| ch.doc.child(c))
            .flat_map(|c| c.children_named("location"))
            .find(|e| e.get_eq_ignore_case("guid", l))
            .map(|e| e.get("name"))
            .unwrap_or_else(|| "that location".into()),
    }
}

// ---------------------------------------------------------------------------
// Places: where a thing is kept, character-wide
// ---------------------------------------------------------------------------

/// A place a top-level item (or gear stowed in a vehicle) can be kept.
/// The file stays Chummer5a's: a location is one of the item's own list
/// (`gearlocations`, `weaponlocations`, …); a name known elsewhere (another
/// list's location, a lifestyle) becomes one in its list when picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A named place: a location in some list, or a lifestyle's name.
    Named { name: String, home: bool },
    /// Stowed in a vehicle (gear only; it reloads mounted weapons there).
    Vehicle { guid: String, name: String },
}

impl Place {
    pub fn label(&self) -> &str {
        match self {
            Place::Named { name, .. } | Place::Vehicle { name, .. } => name,
        }
    }
}

const LOCATION_LISTS: [&str; 4] = ["gearlocations", "armorlocations", "weaponlocations", "vehiclelocations"];

/// Whether the item has a place to choose: a top-level item of a kind
/// with locations, or gear stowed in a vehicle.
pub fn has_place(ch: &Character, guid: &str) -> bool {
    edit::has_location(ch, guid) || stowed_in(ch, guid).is_some()
}

/// The vehicle gear `guid` sits in directly.
fn stowed_in(ch: &Character, guid: &str) -> Option<String> {
    let e = find(ch, guid)?;
    let p = edit::parent(ch, guid)?;
    (e.name == "gear" && p.name == "vehicle").then(|| p.get("guid"))
}

/// Every place the item may be kept, for a picker: the locations of every
/// list and the lifestyles' names (one entry per name), then the vehicles
/// it can be stowed in (plain gear).
pub fn places(ch: &Character, store: &DataStore, guid: &str) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for c in LOCATION_LISTS {
        for l in ch.doc.child(c).into_iter().flat_map(|c| c.children_named("location")) {
            let name = l.get("name");
            if !name.trim().is_empty() && seen.insert(name.to_lowercase()) {
                out.push(Place::Named { name, home: false });
            }
        }
    }
    for l in ch.items("lifestyles", "lifestyle") {
        let name = l.get("name");
        if !name.trim().is_empty() && seen.insert(name.to_lowercase()) {
            out.push(Place::Named { name, home: true });
        }
    }
    if find(ch, guid).is_some_and(|e| e.name == "gear") {
        for v in ch.items("vehicles", "vehicle") {
            let vg = v.get("guid");
            let here = stowed_in(ch, guid).is_some_and(|s| s.eq_ignore_ascii_case(&vg));
            if here || check(ch, store, Candidate::Owned(guid), &Dest::Item(vg.clone()), false).is_ok() {
                let custom = v.get("vehiclename");
                out.push(Place::Vehicle { name: if custom.is_empty() { v.get("name") } else { custom }, guid: vg });
            }
        }
    }
    out
}

/// Where the item is kept now; `None` when nowhere in particular.
pub fn place_of(ch: &Character, guid: &str) -> Option<Place> {
    if let Some(v) = stowed_in(ch, guid) {
        let e = find(ch, &v)?;
        let custom = e.get("vehiclename");
        return Some(Place::Vehicle { name: if custom.is_empty() { e.get("name") } else { custom }, guid: v });
    }
    let l = find(ch, guid)?.get("location");
    if l.is_empty() || !edit::has_location(ch, guid) {
        return None;
    }
    // A guid, or (older files) the name itself.
    let name = LOCATION_LISTS.iter().filter_map(|c| ch.doc.child(c)).flat_map(|c| c.children_named("location")).find(|e| e.get_eq_ignore_case("guid", &l)).map(|e| e.get("name")).unwrap_or(l);
    Some(Place::Named { name, home: false })
}

/// The commands that put the item in `to` (`None`: nowhere in
/// particular): out of a vehicle first when it is in one; then into the
/// vehicle, or the location of that name in the item's own list (made
/// when it has none yet).
pub fn place_commands(ch: &Character, guid: &str, to: Option<&Place>) -> Vec<crate::command::Command> {
    use crate::command::Command;
    let mut out = Vec::new();
    let g = guid.to_owned();
    let in_vehicle = stowed_in(ch, guid);
    match to {
        Some(Place::Vehicle { guid: v, .. }) => {
            if in_vehicle.as_deref().is_none_or(|x| !x.eq_ignore_ascii_case(v)) {
                out.push(Command::MoveItem { item: g, to: Dest::Item(v.clone()) });
            }
        }
        Some(Place::Named { name, .. }) => {
            let list = find(ch, guid).and_then(|e| edit::locations_container(&e.name));
            let existing = list.and_then(|l| ch.doc.child(l)).and_then(|c| c.children_named("location").find(|l| l.get("name").eq_ignore_ascii_case(name)).map(|l| l.get("guid")));
            match (existing, in_vehicle.is_some()) {
                (Some(loc), true) => out.push(Command::MoveItem { item: g, to: Dest::Location(loc) }),
                (Some(loc), false) => out.push(Command::SetItemText { guid: g, field: "location".into(), value: loc }),
                (None, true) => {
                    out.push(Command::MoveItem { item: g.clone(), to: Dest::Top });
                    out.push(Command::AddItemLocation { guid: g, name: name.clone() });
                }
                (None, false) => out.push(Command::AddItemLocation { guid: g, name: name.clone() }),
            }
        }
        None => {
            if in_vehicle.is_some() {
                out.push(Command::MoveItem { item: g, to: Dest::Top });
            } else {
                out.push(Command::SetItemText { guid: g, field: "location".into(), value: String::new() });
            }
        }
    }
    out
}
