//! Sustained spells. Each spell the character sustains costs −2 dice on
//! all tests, cumulative (SR5 p. 281); a spell a bonded sustaining focus
//! holds costs nothing, when the focus's category is the spell's and its
//! Force is at least the spell's (SR5 p. 320). With Focused
//! Concentration one more is free: the highest-Force spell the character
//! sustains itself with a Force at most the quality's rating (SR5 p. 74).
//!
//! Saved in `<sustainedobjects>` as Chummer5a's `SustainedObject`s:
//! `guid`, `linkedobject` (the spell's guid), `type` "Spell", `force`,
//! `nethits`, `self` (False when a focus holds it), and ours: `focus`
//! (the focus gear's guid) and `note` (on whom).

use crate::character::Character;
use crate::xml::Element;

/// Dice lost per spell the character sustains.
pub const PENALTY: i32 = 2;
/// Where the penalty is.
pub const CITE: &str = "SR5 p. 281";
/// Where a sustaining focus is.
pub const FOCUS_CITE: &str = "SR5 p. 320";
/// Where Focused Concentration is.
pub const CONCENTRATION_CITE: &str = "SR5 p. 74";
/// The quality that makes one spell free.
pub const CONCENTRATION: &str = "Focused Concentration";

const LIST: &str = "sustainedobjects";
const ITEM: &str = "sustainedobject";

/// One sustained spell.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sustained {
    pub guid: String,
    /// The spell's guid.
    pub spell: String,
    /// The spell's name (as saved).
    pub name: String,
    pub force: i32,
    /// The sustaining focus that holds it: (gear guid, name).
    pub focus: Option<(String, String)>,
    /// Focused Concentration makes it free.
    pub concentration: bool,
    /// On whom (the player's note).
    pub note: String,
}

impl Sustained {
    /// Whether it costs the character dice (not held by a focus, not the
    /// one Focused Concentration makes free).
    pub fn costs(&self) -> bool {
        self.focus.is_none() && !self.concentration
    }
}

/// The character's Focused Concentration rating (its levels; 0 without).
pub fn concentration(ch: &Character) -> i32 {
    ch.items("qualities", "quality").into_iter().filter(|q| q.get("name") == CONCENTRATION).count() as i32
}

/// The character's sustained spells (those whose spell it still knows).
pub fn list(ch: &Character) -> Vec<Sustained> {
    let Some(l) = ch.doc.child(LIST) else { return Vec::new() };
    let mut out: Vec<Sustained> = l
        .children_named(ITEM)
        .filter(|s| s.get("type").is_empty() || s.get("type").eq_ignore_ascii_case("Spell"))
        .filter_map(|s| {
            let spell = s.get("linkedobject");
            let el = spell_by_guid(ch, &spell)?;
            let focus = Some(s.get("focus")).filter(|f| !f.is_empty()).and_then(|f| gear_by_guid(ch, &f).map(|g| (f, g.get("name"))));
            Some(Sustained { guid: s.get("guid"), spell, name: el.get("name"), force: s.get_i32("force").unwrap_or(1), focus, concentration: false, note: s.get("note") })
        })
        .collect();
    // Focused Concentration: the highest-Force one it covers (the first
    // of equals), not on a focus.
    let rating = concentration(ch);
    if rating > 0 {
        let best = out.iter().enumerate().filter(|(_, s)| s.focus.is_none() && s.force <= rating).max_by(|(i, a), (j, b)| a.force.cmp(&b.force).then(j.cmp(i))).map(|(i, _)| i);
        if let Some(i) = best {
            out[i].concentration = true;
        }
    }
    out
}

/// The dice modifier the sustained spells give (0 or negative), with
/// what stands for those the player doesn't know of ([`crate::hidden`]).
pub fn modifier(ch: &Character) -> i32 {
    let unknown: f64 = ch.improvements.list.iter().filter(|i| i.source == crate::hidden::UNKNOWN && i.kind == crate::hidden::ALL_DICE).map(|i| i.val).sum();
    -PENALTY * list(ch).iter().filter(|s| s.costs()).count() as i32 + unknown as i32
}

/// The spells the character can sustain (duration Sustained).
pub fn sustainable(ch: &Character) -> Vec<&Element> {
    ch.items("spells", "spell").into_iter().filter(|s| s.get("duration").trim().eq_ignore_ascii_case("S")).collect()
}

/// The bonded sustaining foci that could hold `spell` at `force` and
/// hold nothing now: (gear guid, name, Force).
pub fn foci_for(ch: &Character, spell: &Element, force: i32) -> Vec<(String, String, i32)> {
    let busy: Vec<String> = list(ch).into_iter().filter_map(|s| s.focus.map(|(g, _)| g)).collect();
    let cat = spell.get("category");
    ch.items("gears", "gear")
        .into_iter()
        .filter(|g| g.get_bool("bonded").unwrap_or(false))
        .filter_map(|g| {
            let name = g.get("name");
            let of = name.strip_prefix("Sustaining Focus, ")?;
            let rating = g.get_i32("rating").unwrap_or(0);
            (of.eq_ignore_ascii_case(&cat) && rating >= force && !busy.contains(&g.get("guid"))).then(|| (g.get("guid"), name.clone(), rating))
        })
        .collect()
}

/// Start sustaining spell `spell` at `force`, held by `focus` (a gear
/// guid) or by the character. Returns the new entry's guid.
pub fn sustain(ch: &mut Character, spell: &str, force: i32, focus: Option<&str>) -> Result<String, String> {
    let el = spell_by_guid(ch, spell).ok_or_else(|| "The character does not know that spell".to_owned())?.clone();
    if !el.get("duration").trim().eq_ignore_ascii_case("S") {
        return Err(format!("{} is not a sustained spell", el.get("name")));
    }
    if !(1..=99).contains(&force) {
        return Err("The Force must be 1 or more".into());
    }
    if let Some(f) = focus {
        if !foci_for(ch, &el, force).iter().any(|(g, _, _)| g.eq_ignore_ascii_case(f)) {
            return Err("That sustaining focus cannot hold this spell (bonded, its category, a Force at least the spell's, and free)".into());
        }
    }
    let guid = crate::items::new_guid();
    let mut s = Element::new(ITEM);
    s.push(Element::with_text("guid", &guid));
    s.push(Element::with_text("type", "Spell"));
    s.push(Element::with_text("linkedobject", spell));
    s.push(Element::with_text("force", force.to_string()));
    s.push(Element::with_text("nethits", "0"));
    s.push(Element::with_text("self", crate::improvement::bool_str(focus.is_none())));
    s.push(Element::with_text("focus", focus.unwrap_or("")));
    ch.doc.child_or_insert(LIST).push(s);
    ch.dirty = true;
    Ok(guid)
}

/// Set entry `guid`'s note (on whom). False when there is none or it
/// is the same.
pub fn set_note(ch: &mut Character, guid: &str, note: &str) -> bool {
    let Some(l) = ch.doc.child_mut(LIST) else { return false };
    let Some(e) = l.elements_mut().find(|e| e.name == ITEM && e.get("guid").eq_ignore_ascii_case(guid)) else { return false };
    if e.get("note") == note {
        return false;
    }
    e.set_child_text("note", note);
    ch.dirty = true;
    true
}

/// Stop sustaining entry `guid`. False when there is none.
pub fn release(ch: &mut Character, guid: &str) -> bool {
    let Some(l) = ch.doc.child_mut(LIST) else { return false };
    let before = l.children.len();
    l.children.retain(|n| !matches!(n, crate::xml::Node::Element(e) if e.name == ITEM && e.get("guid").eq_ignore_ascii_case(guid)));
    let changed = before != l.children.len();
    ch.dirty |= changed;
    changed
}

fn spell_by_guid<'a>(ch: &'a Character, guid: &str) -> Option<&'a Element> {
    ch.items("spells", "spell").into_iter().find(|s| s.get("guid").eq_ignore_ascii_case(guid))
}

fn gear_by_guid<'a>(ch: &'a Character, guid: &str) -> Option<&'a Element> {
    crate::items::edit::find(ch, guid).filter(|g| g.name == "gear")
}
