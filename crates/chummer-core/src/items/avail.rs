//! An owned item's availability as Chummer totals it
//! (`TotalAvailTuple`): its own at its rating (ware with its grade), plus
//! what its children add (`+2` modifiers), the worst legality of all,
//! and `Availability` improvements for the item. The sheet, the
//! inventory and the details all use this.

use crate::character::Character;
use crate::data::DataStore;
use crate::expr::{Availability, NoAttributes};
use crate::xml::Element;

fn children<'a>(e: &'a Element, container: &str, item: &'a str) -> Vec<&'a Element> {
    e.child(container).map(|c| c.children_named(item).collect()).unwrap_or_default()
}

fn included(e: &Element) -> bool {
    e.get_bool("included").unwrap_or(false)
}

fn equipped(e: &Element) -> bool {
    e.get_bool("equipped").unwrap_or(true)
}

/// Own availability of a saved item at its rating, without children.
pub fn own(item: &Element) -> Availability {
    let raw = item.get("avail");
    if raw.trim().is_empty() {
        return Availability::default();
    }
    let rating = item.get_i32("rating").unwrap_or(0);
    let min = item.get_i32("minrating").unwrap_or(0);
    Availability::parse(&raw, rating, min, &NoAttributes)
}

/// `own` plus the children's modifiers, the worst legality, the item's
/// `Availability` improvements; at least 0.
pub fn total_of(ch: &Character, item: &Element, own: Availability, kids: &[Availability]) -> Availability {
    let mut a = own;
    for c in kids {
        if c.add_to_parent {
            a.value += c.value;
        }
        a.legality = a.legality.max(c.legality);
    }
    let id = [item.get("sourceid"), item.get("id")].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    if !id.is_empty() {
        a.value += crate::expr::standard_round(ch.improvements.val("Availability", Some(&id)));
    }
    a.value = a.value.max(0);
    a.add_to_parent = a.add_to_parent && !included(item);
    a
}

/// `Gear.TotalAvailTuple`.
pub fn gear(ch: &Character, item: &Element) -> Availability {
    let guid = item.get("guid");
    let kids: Vec<Availability> = children(item, "children", "gear").into_iter().filter(|k| !k.get("parentid").eq_ignore_ascii_case(&guid)).map(|k| gear(ch, k)).collect();
    let mut o = own(item);
    o.add_to_parent = o.add_to_parent && !item.get_bool("includedinparent").unwrap_or(false);
    total_of(ch, item, o, &kids)
}

/// `Weapon.TotalAvailTuple`: own plus underbarrel weapons and the
/// accessories fitted.
pub fn weapon(ch: &Character, w: &Element) -> Availability {
    let guid = w.get("guid");
    let mut kids = Vec::new();
    for u in children(w, "underbarrel", "weapon") {
        if !u.get("parentid").eq_ignore_ascii_case(&guid) {
            kids.push(weapon(ch, u));
        }
    }
    for a in children(w, "accessories", "accessory").into_iter().filter(|a| !included(a) && equipped(a)) {
        kids.push(accessory(ch, a));
    }
    total_of(ch, w, own(w), &kids)
}

/// `WeaponAccessory.TotalAvailTuple`: own plus its gear.
pub fn accessory(ch: &Character, a: &Element) -> Availability {
    let kids: Vec<Availability> = children(a, "gears", "gear").into_iter().map(|g| gear(ch, g)).collect();
    total_of(ch, a, own(a), &kids)
}

/// `ArmorMod.TotalAvailTuple`: own plus its gear.
pub fn armor_mod(ch: &Character, m: &Element) -> Availability {
    let kids: Vec<Availability> = children(m, "gears", "gear").into_iter().map(|g| gear(ch, g)).collect();
    total_of(ch, m, own(m), &kids)
}

/// `Armor.TotalAvailTuple`: own plus mods and gear.
pub fn armor(ch: &Character, a: &Element) -> Availability {
    let mut kids: Vec<Availability> = children(a, "armormods", "armormod").into_iter().filter(|m| !included(m)).map(|m| armor_mod(ch, m)).collect();
    kids.extend(children(a, "gears", "gear").into_iter().map(|g| gear(ch, g)));
    total_of(ch, a, own(a), &kids)
}

/// `Cyberware.TotalAvailTuple`: own (with grade) plus non-included
/// children and gear.
/// Without the data (`store` `None`) its grade is not counted.
pub fn ware(ch: &Character, store: Option<&DataStore>, item: &Element) -> Availability {
    let mut kids: Vec<Availability> = children(item, "children", "cyberware").into_iter().filter(|k| !included(k)).map(|k| ware(ch, store, k)).collect();
    kids.extend(children(item, "gears", "gear").into_iter().map(|g| gear(ch, g)));
    let o = store.map_or_else(|| own(item), |st| super::cyberware::availability(ch, st, item));
    total_of(ch, item, o, &kids)
}

/// `VehicleMod.TotalAvailTuple`: own plus its weapons.
pub fn vehicle_mod(ch: &Character, m: &Element) -> Availability {
    let kids: Vec<Availability> = children(m, "weapons", "weapon").into_iter().map(own).collect();
    total_of(ch, m, own(m), &kids)
}

/// `WeaponMount.TotalAvailTuple`: own plus its weapons and mods.
pub fn mount(ch: &Character, m: &Element) -> Availability {
    let mut kids: Vec<Availability> = children(m, "weapons", "weapon").into_iter().map(own).collect();
    kids.extend(children(m, "mods", "mod").into_iter().filter(|x| !included(x)).map(|x| vehicle_mod(ch, x)));
    total_of(ch, m, own(m), &kids)
}

/// `Vehicle.TotalAvailTuple`: own plus mods, weapon mounts and gear.
pub fn vehicle(ch: &Character, v: &Element) -> Availability {
    let mut kids: Vec<Availability> = children(v, "mods", "mod").into_iter().filter(|m| !included(m)).map(|m| vehicle_mod(ch, m)).collect();
    kids.extend(children(v, "weaponmounts", "weaponmount").into_iter().filter(|m| !included(m)).map(|m| mount(ch, m)));
    kids.extend(children(v, "gears", "gear").into_iter().map(|g| gear(ch, g)));
    total_of(ch, v, own(v), &kids)
}

/// The total of any owned item, by its kind (`None` for kinds without
/// an availability).
pub fn total(ch: &Character, store: Option<&DataStore>, e: &Element) -> Option<Availability> {
    Some(match e.name.as_str() {
        "gear" => gear(ch, e),
        "weapon" => weapon(ch, e),
        "accessory" => accessory(ch, e),
        "armor" => armor(ch, e),
        "armormod" => armor_mod(ch, e),
        "cyberware" => ware(ch, store, e),
        "vehicle" => vehicle(ch, e),
        "mod" => vehicle_mod(ch, e),
        "weaponmount" => mount(ch, e),
        "drug" => total_of(ch, e, own(e), &[]),
        _ => return None,
    })
}
