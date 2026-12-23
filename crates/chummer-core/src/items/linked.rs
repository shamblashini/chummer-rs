//! Weapons that belong to another item but live in the weapon list, so
//! everything that reads the character's weapons finds them:
//!
//! - what gear and ware bring (`<addweapon>`: a cybergun, spurs, a
//!   throwing knife; `<addparentweaponaccessory>`: an implanted gun's
//!   laser sight), made by [`grant`];
//! - a weapon the player put into ware that takes one
//!   (`<weaponcategories>`: a Custom Heavy Pistol around an Ares
//!   Predator, Chrome Flesh p. 90; a gun in a cyber holster), by [`put`].
//!
//! Both have the item's guid as `parentid`; a weapon that was put there
//! also says `<placed>`, and comes out again ([`release`]).

use crate::character::Character;
use crate::data::{self, DataStore};
use crate::expr;
use crate::xml::{Element, Node};

use super::{edit, new_guid, weapon};

const PLACED: &str = "placed";
/// The accessory a real gun gets as an implant (Availability +4).
const IMPLANTED: &str = "Cyberimplanted";

/// A weapon the player put into ware ([`put`]).
pub fn is_placed(w: &Element) -> bool {
    w.name == "weapon" && w.get_bool(PLACED).unwrap_or(false)
}

/// The weapons linked to the item.
pub fn weapons_of<'a>(doc: &'a Element, item: &str) -> Vec<&'a Element> {
    doc.child("weapons").map(|c| c.children_named("weapon").filter(|w| !item.is_empty() && w.get_eq_ignore_case("parentid", item)).collect()).unwrap_or_default()
}

/// The weapon categories ware takes one weapon of; empty: none.
pub fn categories(store: &DataStore, ware: &Element) -> Vec<String> {
    if ware.name != "cyberware" {
        return Vec::new();
    }
    let of = |e: &Element| -> Vec<String> { e.get("weaponcategories").split(',').map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()).collect() };
    edit::with_record(store, ware, |r| of(r.el())).unwrap_or_else(|| of(ware))
}

/// Link weapon `w` (not in the document) to `ware`.
pub fn put(store: &DataStore, w: &mut Element, ware: &Element) {
    w.set_child_text("parentid", ware.get("guid"));
    w.set_child_text(PLACED, "True");
    if w.child("location").is_some() {
        w.set_child_text("location", "");
    }
    // Built into the body; a holster only holds it.
    if ware.get("category") != "Cyber Implant Weapon" {
        return;
    }
    w.set_child_text("cyberware", "True");
    let Ok(doc) = store.doc("weapons.xml") else { return };
    if let Some(rec) = data::find(&doc, "accessories", "accessory", IMPLANTED) {
        // Not `included`: its Availability counts.
        let mut a = accessory(rec, 0, &ware.get("guid"));
        a.set_child_text("included", "False");
        w.child_or_insert("accessories").push(a);
    }
}

/// Take the link off again: a weapon of its own.
pub fn release(w: &mut Element) {
    let own = w.get("guid");
    w.set_child_text("parentid", "");
    w.children.retain(|n| !matches!(n, Node::Element(e) if e.name == PLACED));
    if w.get_bool("cyberware").unwrap_or(false) {
        w.set_child_text("cyberware", "False");
    }
    // What the ware and the parts in it added.
    if let Some(a) = w.child_mut("accessories") {
        a.children.retain(|n| !matches!(n, Node::Element(e) if e.name == "accessory" && !e.get("parentid").is_empty() && !e.get_eq_ignore_case("parentid", &own)));
    }
}

/// An accessory another item brings: free, part of the weapon.
fn accessory(rec: data::Record<'_>, rating: i32, from: &str) -> Element {
    let mut a = weapon::accessory_element(rec, &new_guid(), "None", "None", rating, Some("0"));
    a.set_child_text("parentid", from);
    a.set_child_text("included", "True");
    a
}

/// `(name, rating)` of each `<key>` of an item's record.
fn named(store: &DataStore, e: &Element, key: &str) -> Vec<(String, i32)> {
    let rating = e.get_i32("rating").unwrap_or(0);
    let rated = |n: &Element| n.attr("rating").map_or(0, |s| expr::standard_round(super::armor::rating_value(&s.replace("{Rating}", &rating.to_string()), rating)));
    edit::with_record(store, e, |r| r.el().children_named(key).map(|n| (n.text().trim().to_owned(), rated(n))).collect()).unwrap_or_default()
}

/// The gear and ware on the character (not what is stowed in a vehicle)
/// whose record brings a weapon it does not have. Not a grenade loaded
/// into a launcher: that one is ammunition.
pub fn without_weapon<'a>(ch: &'a Character, store: &DataStore) -> Vec<&'a Element> {
    fn walk<'a>(e: &'a Element, store: &DataStore, linked: &[String], out: &mut Vec<&'a Element>) {
        if matches!(e.name.as_str(), "gear" | "cyberware") {
            let g = e.get("guid");
            if !linked.iter().any(|l| l.eq_ignore_ascii_case(&g)) && edit::with_record(store, e, |r| r.el().children_named("addweapon").any(|n| !n.text().trim().is_empty())).unwrap_or(false) {
                out.push(e);
            }
        }
        for c in e.elements() {
            walk(c, store, linked, out);
        }
    }
    let mut linked: Vec<String> = ch.items("weapons", "weapon").iter().map(|w| w.get("parentid")).filter(|p| !p.is_empty()).collect();
    linked.extend(crate::play::ammo::loaded_ids(&ch.doc));
    let mut out = Vec::new();
    for c in ["cyberwares", "gears"] {
        if let Some(c) = ch.doc.child(c) {
            walk(c, store, &linked, &mut out);
        }
    }
    out
}

/// Give the item `guid` and what is in it the weapons and weapon
/// accessories their records bring, where they lack them. Returns
/// whether anything was added.
pub fn grant(ch: &mut Character, store: &DataStore, guid: &str) -> bool {
    let Some(item) = edit::find(ch, guid) else { return false };
    let mut inside = Vec::new();
    edit::subtree_guids(item, &mut inside);
    let has = |g: &str| inside.iter().any(|x| x.eq_ignore_ascii_case(g));
    let mut added = false;
    let todo: Vec<(String, Vec<(String, i32)>)> = without_weapon(ch, store).into_iter().filter(|e| has(&e.get("guid"))).map(|e| (e.get("guid"), named(store, e, "addweapon"))).collect();
    for (g, weapons) in todo {
        for (name, rating) in weapons {
            let Some(w) = weapon::add_child_weapon(ch, store, &name, rating, &g) else { continue };
            if let Some(e) = super::find_by_guid_mut(&mut ch.doc, &g) {
                e.set_child_text("weaponguid", w);
            }
            added = true;
        }
    }
    let Ok(doc) = store.doc("weapons.xml") else { return added };
    for g in &inside {
        let Some(e) = edit::find(ch, g).filter(|e| e.name == "cyberware") else { continue };
        let names = named(store, e, "addparentweaponaccessory");
        if names.is_empty() {
            continue;
        }
        let Some(ware) = edit::parent(ch, g).map(|p| p.get("guid")) else { continue };
        let Some(weapon) = weapons_of(&ch.doc, &ware).first().map(|w| w.get("guid")) else { continue };
        let Some(w) = super::find_by_guid_mut(&mut ch.doc, &weapon) else { continue };
        let list = w.child_or_insert("accessories");
        if list.children_named("accessory").any(|a| a.get_eq_ignore_case("parentid", g)) {
            continue;
        }
        for (name, rating) in names {
            if let Some(rec) = data::find(&doc, "accessories", "accessory", &name) {
                list.push(accessory(rec, rating, g));
                added = true;
            }
        }
    }
    if added {
        ch.dirty = true;
    }
    added
}

/// The items `guids` go away: weapons put into them come out, and the
/// accessories they brought leave their weapons. (The weapons they
/// brought go with them: `edit::remove`.)
pub fn leave(ch: &mut Character, guids: &[String]) {
    let gone = |g: &str| !g.is_empty() && guids.iter().any(|x| x.eq_ignore_ascii_case(g));
    let Some(list) = ch.doc.child_mut("weapons") else { return };
    for w in list.elements_mut().filter(|w| w.name == "weapon") {
        if is_placed(w) && gone(&w.get("parentid")) {
            release(w);
        }
        let own = w.get("guid");
        if let Some(a) = w.child_mut("accessories") {
            a.children.retain(|n| !matches!(n, Node::Element(e) if e.name == "accessory" && !e.get_eq_ignore_case("parentid", &own) && gone(&e.get("parentid"))));
        }
    }
}
