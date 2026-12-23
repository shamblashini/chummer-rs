//! Things a character has that its player does not know of.
//!
//! The GM hides a top-level thing with [`set`]: it gets a [`MARK`]
//! element that holds the words the player's breakdowns show for it (may
//! be empty). The full character keeps counting it. The player is given
//! [`view`]: the character without the thing and all that belongs to it,
//! where anonymous improvements stand for what it adds up to, so every
//! number is the true one.
//!
//! Nothing in the view may name a hidden thing: no name, guid or record
//! id. What stands in for it keeps only improvements of the kinds in
//! [`NUMBERS`], without their source; what those can't say (essence,
//! cyberlimbs, armor worn) is made up by corrections at the head of the
//! improvements list, worked out from the two sheets.

use std::collections::HashSet;

use crate::calc::Sheet;
use crate::character::Character;
use crate::engine::Engine;
use crate::improvement::Improvement;
use crate::items::bundle::{self, Belongings};
use crate::items::quality;
use crate::roll_targets::{self, How};
use crate::xml::{Element, Node};

/// The element that marks a hidden thing. Its text is what the player's
/// breakdowns show in its place.
pub const MARK: &str = "gmhidden";

/// `improvementsource` of what stands in for a hidden thing.
pub const UNKNOWN: &str = "Unknown";

/// The correction of the dice on all tests: a spell sustained out of the
/// player's sight ([`crate::play::sustain::modifier`]).
pub const ALL_DICE: &str = "AllDice";

/// What can be hidden: (list, element). Top-level things only: what a
/// thing holds is hidden with it.
pub const KINDS: [(&str, &str); 10] = [
    ("cyberwares", "cyberware"),
    ("qualities", "quality"),
    ("gears", "gear"),
    ("armors", "armor"),
    ("weapons", "weapon"),
    ("vehicles", "vehicle"),
    ("spells", "spell"),
    ("powers", "power"),
    ("martialarts", "martialart"),
    ("contacts", "contact"),
];

/// The improvements that only change a number and don't say what makes
/// them: these stand in the view, nameless. Any other kind is left out,
/// and [`check`] finds out whether that is missed.
const NUMBERS: [&str; 78] = [
    "AcidArmor", "AdeptPowerPoints", "Armor", "Attribute", "AttributeMaxClamp", "Attributelevel", "BasicBiowareEssCost",
    "BiowareEssCost", "BiowareEssCostNonRetroactive", "BiowareTotalEssMultiplier", "BiowareTotalEssMultiplierNonRetroactive",
    "CMOverflow", "CMThreshold", "CMThresholdOffset", "ColdArmor", "Composure", "ContactPoints", "CyberwareEssCost",
    "CyberwareEssCostNonRetroactive", "CyberwareTotalEssMultiplier", "CyberwareTotalEssMultiplierNonRetroactive", "DamageResistance",
    "DecreaseAGIResist", "DecreaseBODResist", "DecreaseCHAResist", "DecreaseINTResist", "DecreaseLOGResist", "DecreaseREAResist",
    "DecreaseSTRResist", "DecreaseWILResist", "DetectionSpellResist", "DirectManaSpellResist", "DirectPhysicalSpellResist",
    "Dodge", "DrainResistance", "ElectricityArmor", "EssenceMax", "EssencePenalty", "EssencePenaltyDEPOnlyT100",
    "EssencePenaltyMAGOnlyT100", "EssencePenaltyRESOnlyT100", "EssencePenaltyT100", "FadingResistance", "FallingArmor",
    "FatigueResist", "FireArmor", "FreeKnowledgeSkills", "FreeSpells", "IgnoreCMPenaltyPhysical", "IgnoreCMPenaltyStun",
    "Initiative", "InitiativeDice", "InitiativeDiceAdd", "JudgeIntentions", "JudgeIntentionsDefense", "JudgeIntentionsOffense",
    "LiftAndCarry", "ManaIllusionResist", "MatrixInitiative", "MatrixInitiativeDice", "Memory", "MentalLimit",
    "MentalManipulationResist", "PhysicalCM", "PhysicalCMRecovery", "PhysicalIllusionResist", "PhysicalLimit",
    "PhysicalManipulationResist", "Skill", "SocialLimit", "SpellResistance", "StunCM", "StunCMRecovery", "Surprise",
    "UnarmedAP", "UnarmedDV", "UnarmedDVPhysical", "UnarmedReach",
];

/// The unique names that carry a stacking rule; any other is a name.
const PRECEDENCE: [&str; 3] = ["precedence-1", "precedence0", "precedence1"];

fn marked(ch: &Character) -> Vec<(&'static str, &Element)> {
    KINDS.iter().flat_map(|(c, t)| ch.doc.child(c).into_iter().flat_map(|l| l.children_named(t)).filter(|e| e.child(MARK).is_some()).map(|e| (*c, e))).collect()
}

/// Whether anything is hidden from the player.
pub fn any(ch: &Character) -> bool {
    KINDS.iter().any(|(c, _)| ch.doc.child(c).is_some_and(|l| l.elements().any(|e| e.child(MARK).is_some())))
}

/// The words that stand for a hidden thing, when `e` is hidden.
pub fn hint(e: &Element) -> Option<String> {
    e.child(MARK).map(|m| m.text().trim().to_owned())
}

/// The thing `guid` of the list `container`.
pub fn thing<'a>(ch: &'a Character, container: &str, guid: &str) -> Option<&'a Element> {
    let (_, tag) = KINDS.iter().find(|(c, _)| *c == container)?;
    ch.doc.child(container)?.children_named(tag).find(|e| e.get_eq_ignore_case("guid", guid))
}

/// Its name, for the GM's lists.
pub fn name_of(ch: &Character, container: &str, guid: &str) -> String {
    thing(ch, container, guid).map(bundle::shown_name).filter(|n| !n.is_empty()).unwrap_or_else(|| "something".into())
}

/// Whether the thing can be hidden or revealed: in one of the lists, and
/// not part of something else there.
pub fn can_hide(ch: &Character, container: &str, guid: &str) -> Result<(), String> {
    let Some(e) = thing(ch, container, guid) else { return Err("only a whole item, quality, spell, power, martial art or contact can be hidden".into()) };
    let granted = ch.improvements.list.iter().any(|i| matches!(i.kind.as_str(), "FreeWare" | "SpecificQuality") && i.improved_name.eq_ignore_ascii_case(guid));
    if guid.trim().is_empty() || ch.doc.child(container).is_some_and(|l| l.elements().filter(|o| o.get_eq_ignore_case("guid", guid)).count() > 1) {
        return Err(format!("{} has no id of its own in this file", bundle::shown_name(e)));
    }
    if granted || !e.get("parentid").is_empty() {
        return Err(format!("{} comes with something else: hide that", bundle::shown_name(e)));
    }
    Ok(())
}

/// Hides the thing (`hint`: the words that stand for it) or reveals it
/// (`None`). True when that changed something. Refused when the player's
/// numbers could not stay the true ones.
pub fn set(ch: &mut Character, engine: &Engine, container: &str, guid: &str, hint: Option<&str>) -> Result<bool, String> {
    can_hide(ch, container, guid)?;
    let name = name_of(ch, container, guid);
    // All levels of a quality are one row.
    let guids = match thing(ch, container, guid) {
        Some(q) if container == "qualities" => quality::level_guids(ch, q),
        _ => vec![guid.to_owned()],
    };
    let hint = hint.map(|h| h.trim().chars().take(80).collect::<String>());
    let mut changed = false;
    for e in ch.items_mut(container).elements_mut().filter(|e| guids.iter().any(|g| e.get_eq_ignore_case("guid", g))) {
        if self::hint(e) == hint {
            continue;
        }
        changed = true;
        e.remove_children(MARK);
        if let Some(h) = &hint {
            e.push(Element::with_text(MARK, h.clone()));
        }
    }
    if changed && hint.is_some() {
        if let Some(v) = view(ch, engine) {
            check(ch, &v.ch, engine).map_err(|what| format!("{name} can't be hidden: the player would see another {what}"))?;
        }
    }
    ch.dirty |= changed;
    Ok(changed)
}

/// The names and ids of what is hidden, lowercase: none may be in
/// anything sent to the player.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Secrets {
    /// Guids of the hidden things and all they hold.
    pub guids: HashSet<String>,
    /// Names that nothing the player sees has.
    pub names: Vec<String>,
}

impl Secrets {
    /// Whether `text` names something hidden.
    pub fn in_text(&self, text: &str) -> bool {
        if self.guids.is_empty() {
            return false;
        }
        let low = text.to_lowercase();
        // Whole words: "axe" is not in "relaxed".
        let word = |n: &str| {
            low.match_indices(n).any(|(at, _)| {
                let part = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                !part(low[..at].chars().next_back()) && !part(low[at + n.len()..].chars().next())
            })
        };
        self.names.iter().any(|n| word(n)) || self.guids.iter().any(|g| low.contains(g.as_str()))
    }

    pub fn is_empty(&self) -> bool {
        self.guids.is_empty()
    }

    /// `text` with what it says of something hidden taken out.
    fn blank(&self, text: &str) -> String {
        if self.is_guid(text) {
            return String::new();
        }
        let mut out = text.to_owned();
        for w in self.guids.iter().chain(&self.names) {
            // (By letters as they are in `out`: lowercase may be longer.)
            let mut from = 0;
            while let Some((at, len)) = out[from..].char_indices().find_map(|(i, _)| {
                let rest = &out[from + i..];
                let mut left = w.as_str();
                for (k, c) in rest.char_indices() {
                    if left.is_empty() {
                        return Some((from + i, k));
                    }
                    let low: String = c.to_lowercase().collect();
                    left = left.strip_prefix(low.as_str())?;
                }
                left.is_empty().then_some((from + i, rest.len()))
            }) {
                out.replace_range(at..at + len, UNKNOWN);
                from = at + UNKNOWN.len();
            }
        }
        out
    }

    /// Takes what it says of something hidden out of `what`. False when
    /// that can't be done: it must not be shown.
    pub fn scrub<T: serde::Serialize + serde::de::DeserializeOwned>(&self, what: &mut T) -> bool {
        fn named(v: &serde_json::Value, s: &Secrets, at: &str, out: &mut Vec<String>) {
            match v {
                serde_json::Value::String(t) if s.in_text(t) => out.push(at.to_owned()),
                serde_json::Value::Array(l) => l.iter().enumerate().for_each(|(i, v)| named(v, s, &format!("{at}/{i}"), out)),
                serde_json::Value::Object(m) => m.iter().for_each(|(k, v)| named(v, s, &format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")), out)),
                _ => {}
            }
        }
        let Ok(mut v) = serde_json::to_value(&*what) else { return false };
        let mut at = Vec::new();
        named(&v, self, "", &mut at);
        for p in at {
            let Some(text) = v.pointer(&p).and_then(|t| t.as_str()).map(str::to_owned) else { return false };
            *v.pointer_mut(&p).expect("just read") = self.blank(&text).into();
            match serde_json::from_value(v.clone()) {
                Ok(t) => *what = t,
                Err(_) if self.guids.iter().any(|g| text.to_lowercase().contains(g.as_str())) => return false,
                // (No name but one of our own words, such as a side.)
                Err(_) => *v.pointer_mut(&p).expect("just read") = text.into(),
            }
        }
        true
    }

    /// Whether `t` is the guid of something hidden (with what an
    /// improvement's source adds to it).
    fn is_guid(&self, t: &str) -> bool {
        let low = t.trim().to_ascii_lowercase();
        low.len() >= 36 && self.guids.iter().any(|g| low.starts_with(g.as_str()))
    }

    /// Whether `ch` still names any of it: its guid, or its name in the
    /// ledger.
    fn left_in(&self, ch: &Character) -> bool {
        ch.doc.elements().any(|l| self.refer(l)) || ch.improvements.list.iter().any(|i| self.names_guid(i)) || ch.doc.child("expenses").into_iter().flat_map(Element::elements).any(|e| self.in_text(&e.get("reason")))
    }

    fn names_guid(&self, i: &Improvement) -> bool {
        [&i.source_name, &i.improved_name, &i.unique_name].iter().any(|t| self.is_guid(t))
    }

    /// Whether a value in `e` is the guid of something hidden.
    fn refer(&self, e: &Element) -> bool {
        if e.elements().next().is_none() { self.is_guid(&e.text_ref()) } else { e.elements().any(|c| self.refer(c)) }
    }

    /// Adds `other`'s, and forgets what `seen` (the player's character)
    /// has: a thing once hidden and gone since stays secret, one that was
    /// revealed does not.
    pub fn update(&mut self, other: Option<&Secrets>, seen: &Character) {
        if let Some(o) = other {
            self.guids.extend(o.guids.iter().cloned());
            self.names.extend(o.names.iter().cloned());
            self.names.sort();
            self.names.dedup();
        }
        if self.is_empty() {
            return;
        }
        fn known(e: &Element, guids: &mut HashSet<String>) {
            for c in e.elements() {
                if c.name == "guid" {
                    guids.remove(&c.text().trim().to_ascii_lowercase());
                } else {
                    known(c, guids);
                }
            }
        }
        known(&seen.doc, &mut self.guids);
        let mut names = HashSet::new();
        names_in(&seen.doc, &mut names);
        self.names.retain(|n| !names.contains(n));
    }
}

/// The player's view of a character.
#[derive(Debug, Clone)]
pub struct View {
    pub ch: Character,
    /// For each improvement of the view, its place in the full list
    /// (`None`: a correction).
    pub improvements: Vec<Option<usize>>,
    pub secrets: Secrets,
}

impl View {
    /// The full list's place of the view's improvement `index`, when it
    /// is one the player knows.
    pub fn full_index(&self, index: usize) -> Option<usize> {
        let at = (*self.improvements.get(index)?)?;
        (self.ch.improvements.list.get(index)?.source != UNKNOWN).then_some(at)
    }
}

fn names_in(e: &Element, out: &mut HashSet<String>) {
    for c in e.elements() {
        if matches!(c.name.as_str(), "name" | "weaponname" | "gearname" | "vehiclename" | "armorname" | "extra") && c.elements().next().is_none() {
            let n = c.text().trim().to_lowercase();
            if n.chars().count() > 2 {
                out.insert(n);
            }
        } else if !matches!(c.name.as_str(), "improvements" | "expenses") {
            names_in(c, out);
        }
    }
}

/// The names and ids of what `ch` hides; `seen` is the view.
fn secrets(ch: &Character, all: &Belongings, seen: &Character) -> Secrets {
    let mut names = HashSet::new();
    for (c, g) in &all.tops {
        if let Some(e) = ch.doc.child(c).and_then(|l| l.elements().find(|e| e.get_eq_ignore_case("guid", g))) {
            names_in(e, &mut names);
        }
    }
    let mut known = HashSet::new();
    names_in(&seen.doc, &mut known);
    // Skills and attributes are the player's own words.
    known.extend(seen.knowledge_skills.iter().map(|k| k.name.to_lowercase()));
    let mut names: Vec<String> = names.into_iter().filter(|n| !known.contains(n)).collect();
    names.sort();
    Secrets { guids: all.guids.clone(), names }
}

/// An improvement the player's breakdowns call "Unknown", or `hint`.
fn stand_in(kind: &str, name: &str, hint: &str) -> Improvement {
    Improvement { kind: kind.into(), improved_name: name.into(), source: UNKNOWN.into(), custom_name: hint.into(), rating: 1, enabled: true, ..Default::default() }
}

/// [`view`] of a character that hid something before (`past`): what is
/// gone since may still be named in it, such as by a loadout.
pub fn view_after(ch: &Character, engine: &Engine, past: &Secrets) -> Option<View> {
    let now = view(ch, engine);
    if past.is_empty() {
        return now;
    }
    let mut old = past.clone();
    old.update(None, ch);
    if old.is_empty() || !old.left_in(now.as_ref().map_or(ch, |v| &v.ch)) {
        return now;
    }
    let mut v = now.unwrap_or_else(|| View { ch: ch.clone(), improvements: (0..ch.improvements.list.len()).map(Some).collect(), secrets: Secrets::default() });
    let gone: Vec<bool> = v.ch.improvements.list.iter().map(|i| old.names_guid(i)).collect();
    let mut at = 0..;
    v.ch.improvements.list.retain(|_| !gone[at.next().unwrap()]);
    at = 0..;
    v.improvements.retain(|_| !gone[at.next().unwrap()]);
    sweep(&mut v.ch, &old);
    Some(v)
}

/// Whether a character still names what it hid before.
pub fn names_past(ch: &Character, past: &Secrets) -> bool {
    if past.is_empty() {
        return false;
    }
    let mut old = past.clone();
    old.update(None, ch);
    !old.is_empty() && old.left_in(ch)
}

/// What the player may know of a character, when something is hidden
/// from them; `None` when nothing is.
pub fn view(ch: &Character, engine: &Engine) -> Option<View> {
    let roots: Vec<(String, String)> = marked(ch).into_iter().map(|(c, e)| (c.to_owned(), e.get("guid"))).collect();
    if roots.is_empty() {
        return None;
    }
    // Each hidden thing with what belongs to it, and its hint.
    let each: Vec<(Belongings, String)> = marked(ch).into_iter().zip(&roots).map(|((_, e), r)| (bundle::belongings(ch, std::slice::from_ref(r)), hint(e).unwrap_or_default())).collect();
    let all = bundle::belongings(ch, &roots);
    let mut v = ch.clone();
    for (c, _) in &all.tops {
        if let Some(l) = v.doc.child_mut(c) {
            l.children.retain(|n| !matches!(n, Node::Element(e) if all.guids.contains(&e.get("guid").to_ascii_lowercase())));
        }
    }
    // Their improvements, in place.
    let known: HashSet<&str> = ch.improvements.list.iter().filter(|i| !all.makes(i)).map(|i| i.unique_name.as_str()).collect();
    let mut unique: Vec<&str> = Vec::new();
    let mut list = Vec::new();
    let mut index = Vec::new();
    for (at, i) in ch.improvements.list.iter().enumerate() {
        if let Some((_, hint)) = each.iter().find(|(b, _)| b.makes(i)) {
            let mode = matches!(i.condition.trim(), "" | "career" | "create");
            if !i.enabled || !mode || !NUMBERS.contains(&i.kind.as_str()) || all.guids.contains(&i.improved_name.to_ascii_lowercase()) {
                continue;
            }
            let u = i.unique_name.as_str();
            let unique_name = if u.is_empty() || PRECEDENCE.contains(&u) || known.contains(u) {
                u.to_owned()
            } else {
                let n = unique.iter().position(|x| *x == u).unwrap_or_else(|| {
                    unique.push(u);
                    unique.len() - 1
                });
                format!("unknown{}", n + 1)
            };
            list.push(Improvement {
                min: i.min,
                max: i.max,
                aug: i.aug,
                aug_max: i.aug_max,
                val: i.val,
                rating: i.rating,
                exclude: i.exclude.clone(),
                condition: i.condition.clone(),
                add_to_rating: i.add_to_rating,
                custom: i.custom,
                unique_name,
                ..stand_in(&i.kind, &i.improved_name, hint)
            });
        } else if all.guids.contains(&i.improved_name.to_ascii_lowercase()) || all.guids.contains(&i.unique_name.to_ascii_lowercase()) {
            continue;
        } else {
            list.push(i.clone());
        }
        index.push(Some(at));
    }
    v.improvements.list = list;
    let secrets = secrets(ch, &all, &v);
    sweep(&mut v, &secrets);
    let fixes = corrections(ch, &v, engine, &each);
    let mut improvements = vec![None; fixes.0.len()];
    improvements.extend(index);
    v.improvements.list.splice(0..0, fixes.0);
    if fixes.1 != 0 {
        let start = v.doc.get_i32("buildkarma").unwrap_or_else(|| engine.settings().resolve_for(ch).map_or(25, |s| s.int("buildpoints", 25)));
        v.doc.set_child_text("buildkarma", (start - fixes.1).to_string());
    }
    Some(View { ch: v, improvements, secrets })
}

/// Takes out what refers to a hidden thing from the rest of the document.
fn sweep(v: &mut Character, secrets: &Secrets) {
    let refers = |t: &str| secrets.is_guid(t);
    fn blank(e: &mut Element, f: &dyn Fn(&str) -> bool) {
        if e.elements().next().is_none() {
            if f(&e.text_ref()) {
                e.set_text("");
            }
            return;
        }
        for c in e.elements_mut() {
            blank(c, f);
        }
    }
    for list in v.doc.elements_mut() {
        match list.name.as_str() {
            // The line that bought it names it.
            "expenses" => list.children.retain(|n| !matches!(n, Node::Element(e) if secrets.refer(e) || secrets.in_text(&e.get("reason")))),
            "foci" | "stackedfoci" | "sustainedobjects" | "limitmodifiers" | "critterpowers" => list.children.retain(|n| !matches!(n, Node::Element(e) if secrets.refer(e))),
            "loadouts" => {
                for l in list.elements_mut() {
                    l.children.retain(|n| !matches!(n, Node::Element(e) if refers(&e.text_ref())));
                }
            }
            _ => blank(list, &refers),
        }
    }
}

/// A player goes back to an older version, `state` (one the server
/// rebuilt, or the player's own view of it): what is hidden now stays, as
/// it is in `now`; what was hidden then and is not now is as it is now.
/// What was hidden before (`past`) and is gone does not come back, not
/// even from before it was hidden.
pub fn keep(state: &mut Character, now: &Character, past: &Secrets, engine: &Engine) {
    state.improvements.list.retain(|i| i.source != UNKNOWN);
    state.doc.remove_children("buildkarma");
    if let Some(k) = now.doc.child("buildkarma") {
        state.doc.push(k.clone());
    }
    let roots: Vec<(String, String)> = marked(now).into_iter().map(|(c, e)| (c.to_owned(), e.get("guid"))).collect();
    let then: Vec<(String, String)> = marked(state).into_iter().map(|(c, e)| (c.to_owned(), e.get("guid"))).collect();
    let (known, gone): (Vec<_>, Vec<_>) = then.into_iter().partition(|(c, g)| thing(now, c, g).is_some_and(|e| hint(e).is_none()));
    for (c, g) in known {
        for e in state.items_mut(&c).elements_mut().filter(|e| e.get_eq_ignore_case("guid", &g)) {
            e.remove_children(MARK);
        }
    }
    let lost = |c: &str, g: &str| past.is_guid(g) && thing(now, c, g).is_none();
    let lost: Vec<(String, String)> = KINDS.iter().flat_map(|(c, k)| state.items(c, k).into_iter().map(|e| (c.to_string(), e.get("guid")))).filter(|(c, g)| lost(c, g)).collect();
    let old: Vec<(String, String)> = gone.into_iter().chain(lost).chain(roots.iter().cloned()).collect();
    let old = bundle::belongings(state, &old);
    bundle::drop_all(state, &old);
    let all = bundle::belongings(now, &roots);
    // (What belongs to it and stood on its own then.)
    bundle::drop_all(state, &all);
    let secrets = secrets(now, &all, state);
    for (c, l) in KINDS.iter().map(|k| k.0).chain(["limitmodifiers", "mentorspirits"]).filter_map(|c| Some((c, now.doc.child(c)?))) {
        for e in l.elements().filter(|e| all.tops.iter().any(|(k, g)| k == c && e.get_eq_ignore_case("guid", g))) {
            state.items_mut(c).push(e.clone());
        }
    }
    state.improvements.list.extend(now.improvements.list.iter().filter(|i| all.makes(i)).cloned());
    for e in now.doc.child("expenses").into_iter().flat_map(Element::elements) {
        let had = state.doc.child("expenses").is_some_and(|l| l.elements().any(|o| o.get("guid") == e.get("guid")));
        if !had && (secrets.refer(e) || secrets.in_text(&e.get("reason"))) {
            state.items_mut("expenses").push(e.clone());
        }
    }
    let (store, rules) = (engine.store_for_character(state), engine.rules_for(state));
    crate::essence_loss::refresh(state, &store, &rules);
}

type Number = (fn(&Sheet) -> i32, &'static str, &'static str);

/// The sheet's numbers an improvement can correct, those others go by
/// first, with what a refusal calls them.
const SHEET: [Number; 19] = [
    (|s| s.physical_cm, "PhysicalCM", "Physical condition monitor"),
    (|s| s.stun_cm, "StunCM", "Stun condition monitor"),
    (|s| s.cm_threshold, "CMThreshold", "wound threshold"),
    (|s| s.cm_overflow, "CMOverflow", "overflow"),
    (|s| s.wound_modifier, "", "wound modifier"),
    (|s| s.sustain_modifier, ALL_DICE, "dice on all tests"),
    (|s| s.armor, "Armor", "Armor"),
    (|s| s.initiative, "Initiative", "Initiative"),
    (|s| s.initiative_dice, "InitiativeDice", "Initiative dice"),
    (|s| s.matrix_cold_initiative, "MatrixInitiative", "Matrix initiative"),
    (|s| s.matrix_cold_dice, "MatrixInitiativeDice", "Matrix initiative dice"),
    (|s| s.limit_physical, "PhysicalLimit", "Physical limit"),
    (|s| s.limit_mental, "MentalLimit", "Mental limit"),
    (|s| s.limit_social, "SocialLimit", "Social limit"),
    (|s| s.composure, "Composure", "Composure"),
    (|s| s.judge_intentions, "JudgeIntentions", "Judge Intentions"),
    (|s| s.lift_carry, "LiftAndCarry", "Lift/Carry"),
    (|s| s.memory, "Memory", "Memory"),
    (|s| s.knowledge_points, "FreeKnowledgeSkills", "knowledge points"),
];

/// What the stand-ins can't say: the improvements that make the view's
/// numbers the full character's, and (at creation) the karma to take off
/// the budget.
fn corrections(ch: &Character, v: &Character, engine: &Engine, each: &[(Belongings, String)]) -> (Vec<Improvement>, i32) {
    let store = engine.store_for_character(ch);
    let rules = engine.rules_for(ch);
    let full = engine.sheet(ch);
    let mut v = v.clone();
    let mut out: Vec<Improvement> = Vec::new();
    // Corrections go by one name when all that is hidden has it.
    let common = each.first().map(|(_, h)| h.clone()).filter(|h| each.iter().all(|(_, o)| o == h)).unwrap_or_default();
    let mut add = |v: &mut Character, i: Improvement| {
        v.improvements.list.push(i.clone());
        out.push(i);
    };

    // The essence of hidden ware, by hint.
    let mut ess: Vec<(&str, f64)> = Vec::new();
    for (b, hint) in each {
        let attrs = crate::calc::SheetAttributes(&full.attributes);
        let own: f64 = b.tops.iter().filter(|(c, _)| c == "cyberwares").filter_map(|(c, g)| ch.doc.child(c)?.elements().find(|e| e.get_eq_ignore_case("guid", g))).map(|e| crate::calc::ware_essence(ch, e, &attrs, Some(&store), &rules, None)).sum();
        if own != 0.0 {
            match ess.iter_mut().find(|(h, _)| h == hint) {
                Some((_, n)) => *n += own,
                None => ess.push((hint, own)),
            }
        }
    }
    let round = |x: f64| (x * 1e6).round() / 1e6;
    for (hint, n) in ess {
        if round(n) != 0.0 {
            add(&mut v, Improvement { val: -round(n), ..stand_in("EssencePenalty", "", hint) });
        }
    }
    // Attributes: worked out one step at a time, as cyberlimbs average;
    // Strength first (armor weighs on the others by it).
    let (strength, others): (Vec<_>, Vec<_>) = full.attributes.iter().partition(|a| a.name == "STR");
    for a in strength.into_iter().chain(others) {
        let mut d = 0i32;
        let mut have = crate::calc::attribute_values_with(&v, &a.name, &rules, Some(&store)).total;
        while have != a.total && d.abs() < 24 {
            let step = (a.total - have).signum();
            d += step;
            v.improvements.list.push(Improvement { aug: f64::from(d), ..stand_in("Attribute", &a.name, &common) });
            let next = crate::calc::attribute_values_with(&v, &a.name, &rules, Some(&store)).total;
            v.improvements.list.pop();
            // Overshot: the closest there is.
            if (a.total - next).signum() == -step {
                break;
            }
            have = next;
        }
        if d != 0 {
            add(&mut v, Improvement { aug: f64::from(d), ..stand_in("Attribute", &a.name, &common) });
        }
    }
    let mut now = engine.sheet(&v);
    if round(full.essence - now.essence) != 0.0 {
        add(&mut v, Improvement { val: round(full.essence - now.essence), ..stand_in("EssencePenalty", "", &common) });
        now = engine.sheet(&v);
    }
    for (get, kind, _) in SHEET {
        let d = get(&full) - get(&now);
        if d != 0 && !kind.is_empty() {
            add(&mut v, Improvement { val: f64::from(d), ..stand_in(kind, "", &common) });
            now = engine.sheet(&v);
        }
    }
    let mut skills = false;
    for (s, n) in full.skills.iter().zip(&now.skills).chain(full.knowledge_skills.iter().zip(&now.knowledge_skills)) {
        let d = s.pool - n.pool;
        if d != 0 {
            add(&mut v, Improvement { val: f64::from(d), ..stand_in("Skill", &s.name, &common) });
            skills = true;
        }
    }
    if skills {
        now = engine.sheet(&v);
    }
    // The player's own weapons (a smartlink is the character's).
    for w in v.items("weapons", "weapon").into_iter().map(|w| w.get("guid")).collect::<Vec<_>>() {
        let stats = |ch: &Character, s: &Sheet| ch.items("weapons", "weapon").into_iter().find(|e| e.get_eq("guid", &w)).map(|e| crate::items::weapon::stats(ch, s, e));
        let (Some(f), Some(n)) = (stats(ch, &full), stats(&v, &now)) else { continue };
        for (d, kind) in [(f.dice_pool - n.dice_pool, "WeaponSpecificDice"), (f.accuracy - n.accuracy, "WeaponSpecificAccuracy")] {
            if d != 0 {
                add(&mut v, Improvement { val: f64::from(d), ..stand_in(kind, &w, &common) });
            }
        }
    }
    if ch.is_adept() {
        let left = |ch: &Character, s: &Sheet| {
            let (total, used) = crate::items::magic::power_points(ch, s);
            total - used
        };
        let d = round(left(ch, &full) - left(&v, &now));
        if d != 0.0 {
            add(&mut v, Improvement { val: d, ..stand_in("AdeptPowerPoints", "", &common) });
        }
    }
    let mut karma = 0;
    let settings = engine.settings();
    if let Some(settings) = settings.resolve_for(ch).filter(|_| !ch.created) {
        let budget = |ch: &Character, s: &Sheet| crate::chargen::budget_with(ch, s, &rules, settings, Some(&store));
        let (f, n) = (budget(ch, &full), budget(&v, &engine.sheet(&v)));
        let d = round(f.nuyen_left() - n.nuyen_left());
        if d != 0.0 {
            add(&mut v, Improvement { val: d, ..stand_in("Nuyen", "", &common) });
        }
        karma = n.karma_left() - f.karma_left();
    }
    (out, karma)
}

/// Whether the view's numbers are the full character's; what is not.
pub fn check(ch: &Character, v: &Character, engine: &Engine) -> Result<(), String> {
    let (full, seen) = (engine.sheet(ch), engine.sheet(v));
    if (full.essence - seen.essence).abs() > 1e-4 {
        return Err("Essence".into());
    }
    for a in &full.attributes {
        if a.name != "ESS" && seen.attr_values(&a.name).is_none_or(|b| (a.total, a.total_max) != (b.total, b.total_max)) {
            return Err(a.name.clone());
        }
    }
    let targets = roll_targets::targets(ch, &full);
    let shown = roll_targets::targets(v, &seen);
    let matrix = shown.iter().any(|t| t.key == roll_targets::Init::Cold.key());
    for (get, kind, name) in SHEET {
        if get(&full) != get(&seen) && (matrix || !kind.starts_with("Matrix")) {
            return Err(name.into());
        }
    }
    for t in &shown {
        // The Matrix goes by the device they know of.
        if t.group == "Matrix" {
            continue;
        }
        let init = matches!(t.how, How::Initiative(_)) && !matrix && t.key.starts_with("init:");
        // (Two skills may have one name; of two weapons alike only one is
        // listed.)
        let mut same = targets.iter().filter(|f| f.key == t.key).peekable();
        if same.peek().is_none() && t.group == "Weapons" || init {
            continue;
        }
        if !same.any(|f| (f.pool, f.how, f.limit) == (t.pool, t.how, t.limit) && (t.group != "Weapons" || f.note == t.note)) {
            return Err(t.label.clone());
        }
    }
    if full.skills.len() != seen.skills.len() {
        return Err("list of skills".into());
    }
    for (s, n) in full.skills.iter().zip(&seen.skills) {
        if (n.pool, n.rating) != (s.pool, s.rating) {
            return Err(s.name.clone());
        }
    }
    Ok(())
}
