//! Loadouts: named sets of what is equipped ("Street", "Infiltration",
//! "Heavy"). A loadout lists the top-level gear, armor and weapons it
//! turns on and those it turns off; applying it sets their `equipped`, so
//! armor, encumbrance, carried weight and bonuses follow with no rule of
//! their own. Items it names neither way keep their state. While one is
//! active, equipping or unequipping an item changes that loadout too.
//! Where an item is kept stays its own place (`place::Place`).
//!
//! Saved on the character root (absent in older files: no loadouts):
//! `<loadouts active="guid"><loadout guid=".." name=".."><on>guid</on>
//! <off>guid</off></loadout></loadouts>`.

use crate::character::Character;
use crate::data::DataStore;
use crate::xml::Element;

use super::edit;

const ROOT: &str = "loadouts";
/// The lists whose top-level items a loadout covers.
pub const LISTS: [(&str, &str); 3] = [("gears", "gear"), ("armors", "armor"), ("weapons", "weapon")];

/// A loadout as the switcher shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loadout {
    pub guid: String,
    pub name: String,
}

/// The character's loadouts, in order.
pub fn list(ch: &Character) -> Vec<Loadout> {
    ch.doc.child(ROOT).into_iter().flat_map(|l| l.children_named("loadout")).map(|l| Loadout { guid: l.attr("guid").unwrap_or("").to_owned(), name: l.attr("name").unwrap_or("").to_owned() }).collect()
}

/// The active loadout's guid.
pub fn active(ch: &Character) -> Option<String> {
    ch.doc.child(ROOT).and_then(|l| l.attr("active")).filter(|a| !a.is_empty()).map(str::to_owned).filter(|a| list(ch).iter().any(|l| l.guid == *a))
}

fn find_mut<'a>(ch: &'a mut Character, guid: &str) -> Option<&'a mut Element> {
    ch.doc.child_mut(ROOT)?.elements_mut().find(|l| l.name == "loadout" && l.attr("guid") == Some(guid))
}

/// Whether `guid` is a top-level item a loadout covers.
fn covered(ch: &Character, guid: &str) -> bool {
    LISTS.iter().any(|(c, t)| ch.items(c, t).iter().any(|e| e.get_eq_ignore_case("guid", guid))) && edit::find(ch, guid).is_some_and(edit::can_equip)
}

/// What the active loadout says of item `guid`: on, off (at home), or
/// nothing.
pub fn state_of(ch: &Character, guid: &str) -> Option<bool> {
    let a = active(ch)?;
    let l = ch.doc.child(ROOT)?.children_named("loadout").find(|l| l.attr("guid") == Some(a.as_str()))?;
    let has = |k: &str| l.children_named(k).any(|e| e.text().trim().eq_ignore_ascii_case(guid));
    if has("on") {
        Some(true)
    } else if has("off") {
        Some(false)
    } else {
        None
    }
}

fn set_member(l: &mut Element, guid: &str, on: bool) {
    l.children.retain(|n| !matches!(n, crate::xml::Node::Element(e) if matches!(e.name.as_str(), "on" | "off") && e.text().trim().eq_ignore_ascii_case(guid)));
    l.push(Element::with_text(if on { "on" } else { "off" }, guid));
}

/// `SaveLoadout`: a new loadout of what is equipped now, made active.
/// Returns its guid.
pub fn save(ch: &mut Character, name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err("A loadout needs a name of up to 40 letters".into());
    }
    if list(ch).iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
        return Err(format!("There is a loadout named {name} already"));
    }
    let guid = super::new_guid();
    let mut l = Element::new("loadout");
    l.set_attr("guid", guid.clone());
    l.set_attr("name", name);
    for (c, t) in LISTS {
        for e in ch.items(c, t) {
            if edit::can_equip(e) {
                set_member(&mut l, &e.get("guid"), e.get_bool("equipped").unwrap_or(true));
            }
        }
    }
    let root = ch.doc.child_or_insert(ROOT);
    root.push(l);
    root.set_attr("active", guid.clone());
    ch.dirty = true;
    Ok(guid)
}

/// `ApplyLoadout`: equip and unequip as loadout `guid` says, and make it
/// the active one. Ok(false) when nothing changed.
pub fn apply(ch: &mut Character, store: &DataStore, guid: &str) -> Result<bool, String> {
    let l = ch.doc.child(ROOT).and_then(|r| r.children_named("loadout").find(|l| l.attr("guid") == Some(guid))).ok_or("no such loadout")?;
    let wants: Vec<(String, bool)> = l.elements().filter(|e| matches!(e.name.as_str(), "on" | "off")).map(|e| (e.text().trim().to_owned(), e.name == "on")).collect();
    let mut changed = active(ch).as_deref() != Some(guid);
    for (g, on) in wants {
        if covered(ch, &g) && edit::find(ch, &g).is_some_and(|e| e.get_bool("equipped").unwrap_or(true) != on) {
            changed |= edit::set_equipped(ch, store, &g, on);
        }
    }
    ch.doc.child_or_insert(ROOT).set_attr("active", guid);
    ch.dirty = true;
    Ok(changed)
}

/// After item `guid` was equipped or unequipped: the active loadout
/// remembers it.
pub fn note_equipped(ch: &mut Character, guid: &str, on: bool) {
    let Some(a) = active(ch) else { return };
    if !covered(ch, guid) {
        return;
    }
    if let Some(l) = find_mut(ch, &a) {
        set_member(l, guid, on);
    }
}

/// `RenameLoadout`.
pub fn rename(ch: &mut Character, guid: &str, name: &str) -> Result<bool, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err("A loadout needs a name of up to 40 letters".into());
    }
    if list(ch).iter().any(|l| l.guid != guid && l.name.eq_ignore_ascii_case(name)) {
        return Err(format!("There is a loadout named {name} already"));
    }
    let l = find_mut(ch, guid).ok_or("no such loadout")?;
    if l.attr("name") == Some(name) {
        return Ok(false);
    }
    l.set_attr("name", name);
    ch.dirty = true;
    Ok(true)
}

/// `RemoveLoadout`: the items keep their state.
pub fn remove(ch: &mut Character, guid: &str) -> Result<bool, String> {
    let root = ch.doc.child_mut(ROOT).ok_or("no such loadout")?;
    let before = root.children.len();
    root.children.retain(|n| !matches!(n, crate::xml::Node::Element(e) if e.name == "loadout" && e.attr("guid") == Some(guid)));
    if root.children.len() == before {
        return Err("no such loadout".into());
    }
    if root.attr("active") == Some(guid) {
        root.set_attr("active", "");
    }
    ch.dirty = true;
    Ok(true)
}
