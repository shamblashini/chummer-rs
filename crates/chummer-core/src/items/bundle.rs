//! An item on its own, away from any character: what is moved between the
//! GM's stash and the characters. A bundle holds the item with all that
//! is in it, what came with it elsewhere on the character (a weapon a
//! piece of ware adds, the rounds loaded in a gun, qualities and ware a
//! bonus granted) and every improvement they make, so it arrives as it
//! was.
//!
//! [`belongings`] is also how the player's view of a character finds
//! everything that must go with a hidden thing ([`crate::hidden`]).

use std::collections::HashSet;

use crate::character::Character;
use crate::data::DataStore;
use crate::improvement::Improvement;
use crate::xml::{Element, Node};

use super::{cyberware, edit, new_guid, place};

const ROOT: &str = "itembundle";

/// The suffixes an item's improvements add to its guid
/// (`Cyberware.Create`, `RefreshWirelessBonuses`).
const SUFFIXES: [&str; 4] = ["", "pair", "wireless", "wirelesspair"];

/// The guid an improvement's source name starts with, lowercase, when it
/// is one of `guids`.
fn source_guid<'a>(source: &str, guids: &'a HashSet<String>) -> Option<&'a String> {
    let s = source.to_ascii_lowercase();
    SUFFIXES.iter().find_map(|x| s.strip_suffix(x).and_then(|g| guids.get(g)))
}

/// What belongs to some things a character has.
#[derive(Debug, Clone, Default)]
pub struct Belongings {
    /// The guids of the things, of all they hold and of what came with
    /// them, lowercase.
    pub guids: HashSet<String>,
    /// The top-level elements, as (container, guid lowercase).
    pub tops: Vec<(String, String)>,
}

impl Belongings {
    /// Whether an improvement comes from one of them.
    pub fn makes(&self, i: &Improvement) -> bool {
        source_guid(&i.source_name, &self.guids).is_some()
    }

    fn is_top(&self, container: &str, e: &Element) -> bool {
        let g = e.get("guid").to_ascii_lowercase();
        self.tops.iter().any(|(c, t)| c == container && *t == g)
    }
}

/// The containers whose elements a bonus, a piece of ware or a clip can
/// have put on the character.
const GRANTED: [&str; 8] = ["cyberwares", "qualities", "limitmodifiers", "mentorspirits", "weapons", "gears", "armors", "vehicles"];

/// Everything that belongs to the top-level things `roots` (container,
/// guid): what is in them, what came with them, the rounds in their
/// clips.
pub fn belongings(ch: &Character, roots: &[(String, String)]) -> Belongings {
    fn inside(e: &Element, guids: &mut HashSet<String>, clips: &mut Vec<String>) {
        for c in e.elements() {
            if c.name == "guid" {
                let g = c.text().trim().to_ascii_lowercase();
                if !g.is_empty() {
                    guids.insert(g);
                }
            } else if c.name == "clip" {
                clips.push(c.get("id").to_ascii_lowercase());
            } else {
                inside(c, guids, clips);
            }
        }
    }
    let mut out = Belongings::default();
    let mut todo: Vec<(String, String)> = roots.iter().map(|(c, g)| (c.clone(), g.to_ascii_lowercase())).collect();
    while let Some((container, guid)) = todo.pop() {
        if out.tops.iter().any(|(c, g)| *c == container && *g == guid) {
            continue;
        }
        let Some(e) = ch.doc.child(&container).and_then(|c| c.elements().find(|e| e.get_eq_ignore_case("guid", &guid))) else { continue };
        let mut here = HashSet::new();
        let mut clips = Vec::new();
        inside(e, &mut here, &mut clips);
        out.tops.push((container, guid));
        // What their bonuses put on the character.
        let granted: Vec<String> = ch
            .improvements
            .list
            .iter()
            .filter(|i| matches!(i.kind.as_str(), "FreeWare" | "SpecificQuality" | "LimitModifier" | "MentorSpirit" | "Paragon") && source_guid(&i.source_name, &here).is_some())
            .map(|i| i.improved_name.to_ascii_lowercase())
            .filter(|g| g.len() == 36)
            .collect();
        here.extend(granted);
        let clips: Vec<String> = clips.into_iter().filter(|c| c != crate::play::ammo::EMPTY_GUID).collect();
        for c in GRANTED {
            for e in ch.doc.child(c).into_iter().flat_map(Element::elements) {
                let g = e.get("guid").to_ascii_lowercase();
                let parent = e.get("parentid").to_ascii_lowercase();
                if !g.is_empty() && (here.contains(&g) || (!parent.is_empty() && here.contains(&parent)) || (c == "gears" && clips.contains(&g))) {
                    todo.push((c.to_owned(), g));
                }
            }
        }
        out.guids.extend(here);
    }
    out
}

/// The top-level list an item that can be moved is in.
fn movable(ch: &Character, guid: &str) -> Result<(&'static str, Element), String> {
    let e = edit::find(ch, guid).ok_or("that item isn't there any more")?;
    let name = e.get("name");
    let container = place::top_container(edit::tag_of(e)).ok_or_else(|| format!("{name} can't change hands"))?;
    if !ch.doc.child(container).is_some_and(|c| c.elements().any(|t| t.get_eq_ignore_case("guid", guid))) {
        return Err(format!("{name} is part of another item: take it out first"));
    }
    if super::linked::is_placed(e) {
        return Err(format!("{name} is part of another item: take it out first"));
    }
    if edit::is_included(ch, guid) || !e.get("parentid").is_empty() {
        return Err(format!("{name} comes with another item"));
    }
    Ok((container, e.clone()))
}

/// Whether the top-level item `guid` can be moved to another character.
pub fn can_move(ch: &Character, guid: &str) -> bool {
    movable(ch, guid).is_ok()
}

/// What an item keeps only on the character it is on: its place in the
/// lists, its use as the active commlink or home node, its dock.
fn loose(container: &str, e: &mut Element) {
    if container != "cyberwares" {
        if let Some(l) = e.child_mut("location") {
            l.set_text("");
        }
    }
    for k in ["dock", "deployed", crate::hidden::MARK] {
        e.remove_children(k);
    }
    fn unuse(e: &mut Element) {
        for k in ["active", "homenode"] {
            if let Some(a) = e.child_mut(k) {
                a.set_text("False");
            }
        }
        for c in e.elements_mut() {
            unuse(c);
        }
    }
    unuse(e);
}

/// The item `guid` as a bundle; the character is not changed.
pub fn pack(ch: &Character, guid: &str) -> Result<String, String> {
    let (container, _) = movable(ch, guid)?;
    let all = belongings(ch, &[(container.to_owned(), guid.to_owned())]);
    let mut root = Element::new(ROOT);
    root.set_attr("main", guid);
    // The item first, then what came with it.
    for (c, g) in &all.tops {
        let Some(e) = ch.doc.child(c).and_then(|l| l.elements().find(|e| e.get_eq_ignore_case("guid", g))) else { continue };
        let mut e = e.clone();
        loose(c, &mut e);
        root.child_or_insert(c).push(e);
    }
    let imps = root.child_or_insert("improvements");
    for i in ch.improvements.list.iter().filter(|i| all.makes(i)) {
        // (The bonus of a pair is the character's: worked out again.)
        if !i.source_name.to_ascii_lowercase().ends_with("pair") {
            imps.push(i.to_xml());
        }
    }
    Ok(root.to_xml_string())
}

/// Takes the item `guid` off the character, with all [`pack`] packs.
pub fn take(ch: &mut Character, guid: &str) -> Result<Element, String> {
    let (container, e) = movable(ch, guid)?;
    let all = belongings(ch, &[(container.to_owned(), guid.to_owned())]);
    drop_all(ch, &all);
    // Nothing on the character refers to it any more.
    for l in ch.doc.child_mut("loadouts").into_iter().flat_map(Element::elements_mut) {
        l.children.retain(|n| !matches!(n, Node::Element(x) if all.guids.contains(&x.text().trim().to_ascii_lowercase())));
    }
    for v in ch.doc.child_mut("vehicles").into_iter().flat_map(Element::elements_mut) {
        if all.guids.contains(&v.get("dock").to_ascii_lowercase()) {
            v.remove_children("dock");
        }
    }
    ch.dirty = true;
    Ok(e)
}

/// Removes the things and their improvements.
pub fn drop_all(ch: &mut Character, all: &Belongings) {
    for (c, _) in &all.tops {
        if let Some(l) = ch.doc.child_mut(c) {
            l.children.retain(|n| !matches!(n, Node::Element(e) if all.is_top(c, e)));
        }
    }
    ch.improvements.list.retain(|i| !all.makes(i));
}

/// A bundle read back.
struct Unpacked {
    main: String,
    /// (container, item)
    items: Vec<(String, Element)>,
    improvements: Vec<Improvement>,
}

fn unpack(bundle: &str) -> Result<Unpacked, String> {
    let root = crate::xml::parse(bundle).map_err(|e| format!("not an item: {e}"))?;
    if root.name != ROOT {
        return Err("not an item".into());
    }
    let main = root.attr("main").unwrap_or_default().to_owned();
    let mut items = Vec::new();
    let mut improvements = Vec::new();
    for c in root.elements() {
        if c.name == "improvements" {
            improvements.extend(c.children_named("improvement").map(Improvement::from_xml));
        } else if GRANTED.contains(&c.name.as_str()) {
            items.extend(c.elements().map(|e| (c.name.clone(), e.clone())));
        } else {
            return Err("not an item".into());
        }
    }
    if !items.iter().any(|(_, e)| e.get_eq_ignore_case("guid", &main)) {
        return Err("not an item".into());
    }
    Ok(Unpacked { main, items, improvements })
}

/// The packed item's guid, lowercase.
pub fn main(bundle: &str) -> Option<String> {
    crate::xml::parse(bundle).ok().filter(|r| r.name == ROOT)?.attr("main").map(str::to_ascii_lowercase)
}

/// Every guid in the bundle, lowercase.
pub fn guids(bundle: &str) -> Vec<String> {
    fn walk(e: &Element, out: &mut Vec<String>) {
        for c in e.elements() {
            match c.name.as_str() {
                "guid" => out.push(c.text().trim().to_ascii_lowercase()),
                "improvements" => {}
                _ => walk(c, out),
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(root) = crate::xml::parse(bundle) {
        walk(&root, &mut out);
    }
    out.retain(|g| !g.is_empty());
    out
}

/// The packed item's name.
pub fn name(bundle: &str) -> String {
    unpack(bundle).ok().and_then(|u| u.items.iter().find(|(_, e)| e.get_eq_ignore_case("guid", &u.main)).map(|(_, e)| shown_name(e))).unwrap_or_default()
}

/// An item's own name, else what it is.
pub fn shown_name(e: &Element) -> String {
    let own = edit::custom_name_field(edit::tag_of(e)).map(|f| e.get(f)).unwrap_or_default();
    if own.trim().is_empty() { e.get("name") } else { own }
}

/// Puts a packed item on the character, for nothing: at creation it does
/// not count against the budget, in career mode the ledger notes it at
/// 0¥. Guids the character has already are made new, everywhere in the
/// bundle. Returns the item's guid.
pub fn unpack_onto(ch: &mut Character, store: &DataStore, bundle: &str) -> Result<String, String> {
    let mut u = unpack(bundle)?;
    // Guids in use (`command::apply` knows them): new ones.
    fn guids(e: &Element, out: &mut Vec<String>) {
        for c in e.elements() {
            if c.name == "guid" {
                out.push(c.text().trim().to_owned());
            } else {
                guids(c, out);
            }
        }
    }
    let mut all = Vec::new();
    u.items.iter().for_each(|(_, e)| guids(e, &mut all));
    let renamed: Vec<(String, String)> = all.into_iter().filter(|g| !g.is_empty() && !crate::dice::claim_guid(g)).map(|g| (g.to_ascii_lowercase(), new_guid())).collect();
    if !renamed.is_empty() {
        let new = |s: &str| -> Option<String> {
            let low = s.trim().to_ascii_lowercase();
            renamed.iter().find_map(|(old, new)| low.strip_prefix(old.as_str()).filter(|r| SUFFIXES.contains(r)).map(|_| format!("{new}{}", &s.trim()[old.len()..])))
        };
        fn rename(e: &mut Element, new: &dyn Fn(&str) -> Option<String>) {
            if e.elements().next().is_none() {
                if let Some(t) = new(&e.text_ref()) {
                    e.set_text(t);
                }
                return;
            }
            for c in e.elements_mut() {
                rename(c, new);
            }
        }
        for (_, e) in &mut u.items {
            rename(e, &new);
        }
        for i in &mut u.improvements {
            for f in [&mut i.source_name, &mut i.improved_name, &mut i.unique_name] {
                if let Some(t) = new(f) {
                    *f = t;
                }
            }
        }
        if let Some(t) = new(&u.main) {
            u.main = t;
        }
    }
    if !ch.created {
        for (_, e) in &mut u.items {
            free(e);
        }
    }
    let (container, main) = u.items.iter().find(|(_, e)| e.get_eq_ignore_case("guid", &u.main)).cloned().ok_or("not an item")?;
    // The bonus of a pair, if the other one is there.
    let pair = if container == "cyberwares" { cyberware::pair_bonus(ch, store, &main) } else { None };
    for (c, e) in u.items {
        ch.items_mut(&c).push(e);
    }
    ch.improvements.list.extend(u.improvements);
    if let Some(o) = pair {
        super::place_added(ch, store, &o.added);
        super::apply_outcome(ch, &o);
    }
    if ch.created {
        crate::career::record_free_item(ch, edit::tag_of(&main), None, &u.main).map_err(|e| e.to_string())?;
    }
    ch.dirty = true;
    Ok(u.main)
}

/// What the GM's stash is: a character that can hold any item, buys
/// without limits, and is nobody.
pub fn stash(engine: &crate::engine::Engine) -> Result<Character, String> {
    let karma = crate::chargen::creation_presets(engine).into_iter().find(|p| p.build_method() == "Karma").ok_or("no Karma build settings preset")?;
    let spec = crate::chargen::NewCharacter {
        settings_id: karma.key(),
        metatype: "Human".into(),
        metavariant: None,
        priorities: crate::chargen::Priorities(['E'; 5]),
        talent: String::new(),
        talent_skills: Vec::new(),
        name: "Stash".into(),
    };
    let mut ch = crate::chargen::create(engine, &spec)?;
    ch.doc.set_child_text("ignorerules", "True");
    ch.doc.set_child_text("alias", "Stash");
    ch.created = true;
    ch.improvements.career = true;
    ch.nuyen = STASH_NUYEN;
    // It comes with nothing of its own.
    for c in ["weapons", "gears", "armors", "cyberwares", "vehicles", "expenses"] {
        ch.doc.child_or_insert(c).children.clear();
    }
    Ok(ch)
}

/// What the stash buys with: more than anything costs.
pub const STASH_NUYEN: f64 = 1_000_000_000.0;

/// Marks the item and all it holds as added for nothing, its prices kept
/// for what it is worth ([`edit::at_list_prices`]).
fn free(e: &mut Element) {
    if edit::is_item(e) && !e.get_bool("addedfree").unwrap_or(false) {
        let cost = e.get("cost");
        if !cost.is_empty() {
            e.set_child_text("listcost", cost);
            e.set_child_text("cost", "0");
            e.set_child_text("addedfree", "True");
        }
    }
    for c in e.elements_mut() {
        free(c);
    }
}
