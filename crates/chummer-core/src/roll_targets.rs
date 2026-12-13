//! What a character can be asked to roll at the table, with its dice
//! pool: attributes, skills and the common tests (Defense, Soak,
//! Composure...). The GM's roll requests name a target by key
//! (`attr:AGI`, `skill:Pistols`, `test:defense`); the player's app works
//! the pool out from its own character ([`resolve`]).

use crate::calc::Sheet;

/// One thing to roll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollTarget {
    /// `attr:AGI`, `skill:Pistols`, `test:defense`.
    pub key: String,
    /// "Agility", "Pistols", "Defense".
    pub label: String,
    /// "Attributes", "Skills", "Tests".
    pub group: &'static str,
    /// The dice (with the wound modifier).
    pub pool: i32,
    /// The limit on hits, when one applies.
    pub limit: Option<i32>,
}

/// The attributes, by code and name.
pub const ATTRIBUTES: [(&str, &str); 11] = [
    ("BOD", "Body"),
    ("AGI", "Agility"),
    ("REA", "Reaction"),
    ("STR", "Strength"),
    ("CHA", "Charisma"),
    ("INT", "Intuition"),
    ("LOG", "Logic"),
    ("WIL", "Willpower"),
    ("EDG", "Edge"),
    ("MAG", "Magic"),
    ("RES", "Resonance"),
];

/// The common tests: key, name, the two attributes (and what is added).
const TESTS: [(&str, &str, &str, &str); 9] = [
    ("defense", "Defense", "REA", "INT"),
    ("soak", "Soak", "BOD", "+armor"),
    ("surprise", "Surprise", "REA", "INT"),
    ("composure", "Composure", "CHA", "WIL"),
    ("judge", "Judge Intentions", "CHA", "INT"),
    ("memory", "Memory", "LOG", "WIL"),
    ("lift", "Lift/Carry", "BOD", "STR"),
    ("perception", "Perception (untrained)", "INT", ""),
    ("drain", "Drain resistance (WIL+LOG)", "WIL", "LOG"),
];

fn limit_of(sheet: &Sheet, attribute: &str) -> Option<i32> {
    match attribute {
        "AGI" | "BOD" | "REA" | "STR" => Some(sheet.limit_physical),
        "LOG" | "INT" | "WIL" => Some(sheet.limit_mental),
        "CHA" => Some(sheet.limit_social),
        _ => None,
    }
}

/// Every target with its pool for a character.
pub fn targets(sheet: &Sheet) -> Vec<RollTarget> {
    let wound = sheet.wound_modifier.min(0);
    let mut out = Vec::new();
    for (code, name) in ATTRIBUTES {
        let v = sheet.attr(code);
        if v <= 0 && matches!(code, "MAG" | "RES") {
            continue;
        }
        out.push(RollTarget { key: format!("attr:{code}"), label: name.to_owned(), group: "Attributes", pool: (v + wound).max(0), limit: None });
    }
    for (key, name, a, b) in TESTS {
        let extra = match b {
            "+armor" => sheet.armor,
            "" => 0,
            b => sheet.attr(b),
        };
        let pool = sheet.attr(a) + extra + if key == "soak" { 0 } else { wound };
        out.push(RollTarget { key: format!("test:{key}"), label: name.to_owned(), group: "Tests", pool: pool.max(0), limit: None });
    }
    for s in sheet.skills.iter().chain(&sheet.knowledge_skills).filter(|s| !s.disabled && (s.rating > 0 || s.default)) {
        out.push(RollTarget { key: format!("skill:{}", s.name), label: s.name.clone(), group: if s.knowledge { "Knowledge" } else { "Skills" }, pool: (s.pool + wound).max(0), limit: limit_of(sheet, &s.attribute) });
    }
    out
}

/// The target `key` names, for this character.
pub fn resolve(sheet: &Sheet, key: &str) -> Option<RollTarget> {
    targets(sheet).into_iter().find(|t| t.key.eq_ignore_ascii_case(key))
}

/// The targets any character has (attributes and tests), without pools:
/// what the GM can ask for before looking at a sheet.
pub fn common() -> Vec<(String, String)> {
    ATTRIBUTES.iter().map(|(c, n)| (format!("attr:{c}"), (*n).to_owned())).chain(TESTS.iter().map(|(k, n, _, _)| (format!("test:{k}"), (*n).to_owned()))).collect()
}

/// A target's label from its key alone ("skill:Pistols" -> "Pistols").
pub fn label_of(key: &str) -> String {
    if let Some((_, n)) = common().into_iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
        return n;
    }
    key.split_once(':').map_or(key, |(_, n)| n).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_characters_targets() {
        let Ok(engine) = crate::engine::Engine::load() else { return };
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Munin_Career.chum5");
        let ch = crate::character::Character::load(&p).unwrap();
        let sheet = engine.sheet(&ch);
        let t = targets(&sheet);
        let agi = resolve(&sheet, "attr:AGI").unwrap();
        assert_eq!(agi.pool, (sheet.attr("AGI") + sheet.wound_modifier.min(0)).max(0));
        let def = resolve(&sheet, "TEST:defense").unwrap();
        assert_eq!(def.label, "Defense");
        assert!(t.iter().any(|x| x.group == "Skills"), "{t:?}");
        assert!(resolve(&sheet, "skill:Underwater Basket Weaving").is_none());
        assert_eq!(label_of("test:soak"), "Soak");
        assert_eq!(label_of("skill:Pistols"), "Pistols");
    }
}
