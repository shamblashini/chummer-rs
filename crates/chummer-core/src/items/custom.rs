//! Custom items: a record the player makes, with the parameters of its
//! kind (a weapon's damage and modes, a vehicle's stats and mod slots, a
//! mod's slots...). It is bought as a data record is: priced, rated,
//! checked against what it goes into (a vehicle mod takes the vehicle's
//! slots), and saved whole, so it needs no data file. Its source is
//! "Custom", which keeps record lookups by name from mistaking it for a
//! data record of the same name.

use serde::{Deserialize, Serialize};

use crate::xml::Element;

/// The source code a custom item carries.
pub const SOURCE: &str = "Custom";

/// What the player gave for a custom item.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSpec {
    pub name: String,
    pub category: String,
    /// The kind's fields ([`fields`]) by key, as typed.
    pub values: Vec<(String, String)>,
}

impl CustomSpec {
    pub fn get(&self, key: &str) -> &str {
        self.values.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str())
    }

    pub fn set(&mut self, key: &str, v: impl Into<String>) {
        let v = v.into();
        match self.values.iter_mut().find(|(k, _)| k == key) {
            Some(x) => x.1 = v,
            None => self.values.push((key.to_owned(), v)),
        }
    }
}

/// How a field is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// A whole number.
    Int,
    /// A number or an expression of Rating ("Rating * 500").
    Expr,
    /// Short text ("8P", "SA/BF", "15(c)", "4/3").
    Text,
    /// Availability: a number and R or F ("6R"), or with Rating.
    Avail,
    /// One of these.
    Choice(&'static [&'static str]),
    /// One or more of these, joined by "/" ("Top/Under": an accessory
    /// that fits either mount, picked when it is bought).
    Several(&'static [&'static str]),
    /// Free text over several lines (a description).
    Note,
}

/// One parameter of a custom item: the data field it fills, its label,
/// how it is typed and what it starts as.
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub default: &'static str,
    pub hint: &'static str,
}

const fn f(key: &'static str, label: &'static str, kind: FieldKind, default: &'static str, hint: &'static str) -> Field {
    Field { key, label, kind, default, hint }
}

const COST: Field = f("cost", "Cost", FieldKind::Expr, "0", "Nuyen; with a rating, e.g. Rating * 500");
const AVAIL: Field = f("avail", "Availability", FieldKind::Avail, "0", "e.g. 4, 6R, 12F or Rating * 2");
const MOUNTS: &[&str] = &["Top", "Under", "Barrel", "Stock", "Side", "Internal"];

use FieldKind::{Choice, Expr, Int, Note, Text};

const GEAR: &[Field] = &[
    f("rating", "Highest rating", Int, "0", "0: no rating"),
    COST,
    AVAIL,
    f("capacity", "Capacity", Text, "", "Holding items: how many fit (empty: no limit). Else what it holds, or [n]: what it takes in another item"),
    f("holds", "Holds items", Choice(&["No", "Yes"]), "No", "A bag, a rig or a case: gear goes inside it"),
];
const WEAPON: &[Field] = &[
    f("type", "Type", Choice(&["Ranged", "Melee"]), "Ranged", ""),
    f("damage", "Damage", Text, "6P", "e.g. 8P, (STR+2)P, 10S(e)"),
    f("ap", "AP", Text, "0", "e.g. -2"),
    f("accuracy", "Accuracy", Int, "5", ""),
    f("mode", "Modes", Text, "SA", "e.g. SA, SA/BF, BF/FA; melee: 0"),
    f("rc", "Recoil comp.", Int, "0", ""),
    f("ammo", "Ammo", Text, "10(c)", "e.g. 15(c), 4(m), 100(belt)"),
    f("reach", "Reach", Int, "0", "Melee"),
    f("conceal", "Concealability", Int, "0", ""),
    COST,
    AVAIL,
];
const ACCESSORY: &[Field] = &[f("mount", "Mounts", FieldKind::Several(MOUNTS), "Top", "The mounts it fits; with several, one is picked when it is bought"), f("rc", "Recoil comp.", Int, "0", ""), f("accuracy", "Accuracy", Int, "0", "Added to the weapon's"), f("rating", "Highest rating", Int, "0", "0: no rating"), COST, AVAIL];
const ARMOR: &[Field] = &[f("armor", "Armor", Int, "6", ""), f("armorcapacity", "Capacity", Int, "6", "For armor mods"), f("rating", "Highest rating", Int, "0", "0: no rating"), COST, AVAIL];
const ARMORMOD: &[Field] = &[f("armor", "Armor", Int, "0", "Added to the armor's"), f("maxrating", "Highest rating", Int, "1", ""), f("armorcapacity", "Capacity", Text, "[1]", "What it takes, e.g. [2] or [Rating]"), COST, AVAIL];
const WARE: &[Field] = &[f("ess", "Essence", Expr, "0.1", "e.g. 0.2 or Rating * 0.1"), f("capacity", "Capacity", Text, "0", "What it holds, or [n]: what it takes in another item"), f("rating", "Highest rating", Int, "0", "0: no rating"), COST, AVAIL];
const VEHICLE: &[Field] = &[
    f("handling", "Handling", Text, "4/4", "On road / off road"),
    f("speed", "Speed", Int, "3", ""),
    f("accel", "Acceleration", Int, "2", ""),
    f("body", "Body", Int, "10", ""),
    f("armor", "Armor", Int, "6", ""),
    f("pilot", "Pilot", Int, "1", ""),
    f("sensor", "Sensor", Int, "2", ""),
    f("seats", "Seats", Int, "4", ""),
    f("modslots", "Mod slots", Int, "", "Empty: as many as its Body"),
    COST,
    AVAIL,
];
const QUALITY: &[Field] = &[
    f("karma", "Karma", Int, "5", "What it costs (a negative quality: what it gives)"),
    f("nuyen", "Nuyen", Int, "0", "Nuyen it gives at creation (negative: takes)"),
    f("notes", "Description", Note, "", "What it does, for the table"),
];
const MOD: &[Field] = &[f("rating", "Highest rating", Int, "0", "0: no rating"), f("slots", "Slots", Expr, "1", "It takes; e.g. 2 or Rating"), COST, AVAIL];

/// The parameters a custom item of kind `tag` has (empty: the kind has
/// no custom items).
pub fn fields(tag: &str) -> &'static [Field] {
    match tag {
        "gear" => GEAR,
        "weapon" => WEAPON,
        "accessory" => ACCESSORY,
        "armor" => ARMOR,
        "armormod" => ARMORMOD,
        "cyberware" | "bioware" => WARE,
        "vehicle" => VEHICLE,
        "mod" => MOD,
        "quality" => QUALITY,
        _ => &[],
    }
}

/// Kinds that have custom items.
pub fn has_custom(tag: &str) -> bool {
    !fields(tag).is_empty()
}

/// A spec with every field at its default.
pub fn blank(tag: &str, name: &str, category: &str) -> CustomSpec {
    CustomSpec { name: name.to_owned(), category: category.to_owned(), values: fields(tag).iter().map(|f| (f.key.to_owned(), f.default.to_owned())).collect() }
}

/// What is wrong with value `v` for field `f`, if anything.
pub fn check_field(fl: &Field, v: &str) -> Option<String> {
    let v = v.trim();
    if fl.kind == FieldKind::Note {
        return (v.chars().count() > 2000 || v.contains(['<', '>', '&'])).then(|| format!("{}: up to 2000 letters, no < > &", fl.label));
    }
    if v.chars().count() > 60 {
        return Some(format!("{}: too long", fl.label));
    }
    let expr_ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || " .+-*/()".contains(c) || c.is_ascii_alphabetic()) && s.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).all(|w| w == "Rating");
    match fl.kind {
        FieldKind::Int if v.is_empty() => None,
        FieldKind::Int => match v.parse::<i64>() {
            Ok(n) if (-1000..=1_000_000).contains(&n) => None,
            _ => Some(format!("{}: a whole number", fl.label)),
        },
        FieldKind::Expr if expr_ok(v) => None,
        FieldKind::Expr => Some(format!("{}: a number, or one with Rating", fl.label)),
        FieldKind::Avail => {
            let core = v.trim_end_matches(['R', 'F']);
            if expr_ok(if core.is_empty() { "x" } else { core }) && !core.is_empty() { None } else { Some(format!("{}: e.g. 4, 6R, 12F", fl.label)) }
        }
        FieldKind::Text => (!v.chars().all(|c| !c.is_control() && c != '<' && c != '>' && c != '&')).then(|| format!("{}: no < > &", fl.label)),
        FieldKind::Choice(opts) => (!opts.contains(&v)).then(|| format!("{}: one of {}", fl.label, opts.join(", "))),
        FieldKind::Several(opts) => (v.is_empty() || !v.split('/').all(|x| opts.contains(&x))).then(|| format!("{}: at least one of {}", fl.label, opts.join(", "))),
        FieldKind::Note => None,
    }
}

/// A field's value in the spec; a choice it does not have (made before
/// the field was added, as "Holds items") is the field's default.
fn value_of<'a>(spec: &'a CustomSpec, fl: &Field) -> &'a str {
    match (spec.get(fl.key), fl.kind) {
        ("", FieldKind::Choice(_) | FieldKind::Several(_)) => fl.default,
        (v, _) => v,
    }
}

/// What is wrong with the spec, line by line (empty: it can be made).
pub fn problems(tag: &str, spec: &CustomSpec) -> Vec<String> {
    let mut out = Vec::new();
    let name = spec.name.trim();
    if name.is_empty() {
        out.push("A name".to_owned());
    } else if name.chars().count() > 80 || name.contains(['<', '>', '&']) {
        out.push("Name: up to 80 letters, no < > &".to_owned());
    }
    if spec.category.chars().count() > 80 || spec.category.contains(['<', '>', '&']) {
        out.push("Category: up to 80 letters, no < > &".to_owned());
    }
    for fl in fields(tag) {
        if let Some(p) = check_field(fl, value_of(spec, fl)) {
            out.push(p);
        }
    }
    out
}

/// The data record for the spec, as the kind's data file would have it
/// (element `data_item`). Err: what is wrong.
pub fn record(tag: &str, data_item: &str, spec: &CustomSpec) -> Result<Element, String> {
    if !has_custom(tag) {
        return Err(format!("no custom {tag}"));
    }
    let p = problems(tag, spec);
    if !p.is_empty() {
        return Err(p.join("; "));
    }
    let mut e = Element::new(data_item);
    e.push(Element::with_text("id", super::new_guid()));
    e.push(Element::with_text("name", spec.name.trim()));
    e.push(Element::with_text("category", spec.category.trim()));
    // A quality: its karma (a negative one's given back, so below 0), the
    // nuyen it gives at creation as its bonus, its description.
    if tag == "quality" {
        let k = spec.get("karma").trim().parse::<i32>().unwrap_or(0).abs();
        e.push(Element::with_text("karma", if spec.category == "Negative" { -k } else { k }.to_string()));
        let mut bonus = Element::new("bonus");
        let n = spec.get("nuyen").trim().parse::<i64>().unwrap_or(0);
        if n != 0 {
            bonus.push(Element::with_text("nuyenamt", n.to_string()));
        }
        e.push(bonus);
        e.push(Element::with_text("notes", spec.get("notes").trim()));
        e.push(Element::with_text("source", SOURCE));
        e.push(Element::with_text("page", "0"));
        return Ok(e);
    }
    for fl in fields(tag) {
        let v = value_of(spec, fl).trim();
        if fl.key == "holds" {
            // A container: `holdsitems` (`edit::holds_items`).
            if v == "Yes" {
                e.push(Element::with_text("holdsitems", "True"));
            }
        } else if !v.is_empty() {
            e.push(Element::with_text(fl.key, v));
        }
    }
    e.push(Element::with_text("source", SOURCE));
    e.push(Element::with_text("page", "0"));
    // Mod slots as given: a drone counts `modslots`, other vehicles
    // their Body (at least 4) and the slots added on top.
    if tag == "vehicle" {
        if let Ok(n) = spec.get("modslots").trim().parse::<i32>() {
            let body = spec.get("body").trim().parse::<i32>().unwrap_or(0).max(4);
            let mut m = Element::new("mods");
            m.push(Element::with_text("addslots", (n - body).to_string()));
            e.push(m);
        }
    }
    // A gun takes accessories on its usual mounts.
    if tag == "weapon" && spec.get("type") != "Melee" {
        let mut m = Element::new("accessorymounts");
        for x in ["Barrel", "Top", "Under", "Stock", "Side"] {
            m.push(Element::with_text("mount", x));
        }
        e.push(m);
    }
    Ok(e)
}

/// Whether a saved item (or record) is a custom one.
pub fn is_custom(e: &Element) -> bool {
    e.get("source") == SOURCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_negative_quality_gives_karma_and_nuyen() {
        let mut s = blank("quality", "Owes the Yakuza", "Negative");
        s.set("karma", "8");
        s.set("nuyen", "10000");
        s.set("notes", "They want it back.");
        let e = record("quality", "quality", &s).unwrap();
        assert_eq!(e.get("karma"), "-8");
        assert_eq!(e.path("bonus/nuyenamt").map(|n| n.text()), Some("10000".to_owned()));
        assert_eq!(e.get("notes"), "They want it back.");
    }

    #[test]
    fn a_custom_record_has_the_kinds_fields() {
        let mut s = blank("mod", "Cargo Rack", "Body");
        s.set("slots", "Rating");
        s.set("rating", "3");
        s.set("cost", "Rating * 400");
        let e = record("mod", "mod", &s).unwrap();
        assert_eq!(e.get("slots"), "Rating");
        assert_eq!(e.get("cost"), "Rating * 400");
        assert_eq!(e.get("source"), SOURCE);
        assert!(is_custom(&e));
    }

    #[test]
    fn a_spec_made_before_a_choice_existed_still_makes_its_record() {
        // Gear specs before "Holds items" (in campaign logs) have no `holds`.
        let mut s = blank("gear", "Toolbox", "Tools");
        s.values.retain(|(k, _)| k != "holds");
        let e = record("gear", "gear", &s).unwrap();
        assert!(e.child("holdsitems").is_none());
    }

    #[test]
    fn bad_values_are_refused() {
        let mut s = blank("weapon", "", "Heavy Pistols");
        s.set("accuracy", "five");
        s.set("cost", "Rating; drop");
        let p = problems("weapon", &s);
        assert!(p.iter().any(|x| x.contains("name")) || p.iter().any(|x| x == "A name"));
        assert!(p.iter().any(|x| x.starts_with("Accuracy")));
        assert!(p.iter().any(|x| x.starts_with("Cost")));
        assert!(record("weapon", "weapon", &s).is_err());
    }
}
