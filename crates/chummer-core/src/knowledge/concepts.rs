//! The game's rules the app points at: an action, a test or a term the
//! app shows ("Full defense", a soak roll, "Limit"), tied to the rule's
//! record in the game data's lists (`actions.xml`, `references.xml`).
//!
//! Only names, record ids and pages are here (the game data has them).
//! The text is in the knowledge base: the user's own, imported from their
//! books, or the campaign's ([`Concept::key`]).

use super::record_key;
use crate::sources::SourceRef;

/// A rule the app can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Concept {
    /// The app's name for it (stable; used by the app's code).
    pub id: &'static str,
    /// The rule's record: its list and id.
    pub file: &'static str,
    pub record: &'static str,
    /// Its name in the game data.
    pub title: &'static str,
    pub book: &'static str,
    pub page: i32,
}

impl Concept {
    /// The key of its knowledge-base entry.
    pub fn key(&self) -> String {
        record_key(self.file, self.record)
    }

    pub fn source(&self) -> SourceRef {
        SourceRef { book: self.book.to_owned(), page: self.page }
    }
}

const fn act(id: &'static str, record: &'static str, title: &'static str, page: i32) -> Concept {
    Concept { id, file: "actions.xml", record, title, book: "SR5", page }
}

const fn rule(id: &'static str, record: &'static str, title: &'static str, page: i32) -> Concept {
    Concept { id, file: "references.xml", record, title, book: "SR5", page }
}

/// Every rule the app points at.
pub const CONCEPTS: &[Concept] = &[
    act("full_defense", "3f40af85-650f-4398-8224-a0cb29415c1d", "Full Defense", 168),
    act("take_aim", "79bebc25-3190-4731-8282-b90786f14c16", "Take Aim", 166),
    act("dodge", "ae815225-2e93-45ba-8423-3110e32696c1", "Dodge", 168),
    act("block", "072fb7bd-0e7b-4f81-a2d6-5356f398dd5a", "Block", 168),
    act("parry", "04b1143e-eb33-4333-9539-c38f953cca9e", "Parry", 168),
    act("hit_the_dirt", "7bb2cf75-bdd3-4773-a890-d542bd5a4512", "Hit the Dirt", 168),
    act("suppressive_fire", "259c030b-ba8e-4f18-a02e-6f89f6cc932a", "Suppressive Fire", 179),
    rule("ranged_defense", "51F29BCE-5087-4364-AD82-8C6407FA4126", "Ranged Defense", 188),
    rule("melee_defense", "9E1C6293-A331-4776-A0B6-7C832D7D395A", "Melee Defense", 188),
    rule("soak", "156111AC-B3C8-455B-92A3-B6A5B6BB920A", "Damage", 169),
    rule("biofeedback", "D7C08008-7268-47E2-AB29-31D02EBAFF8E", "Biofeedback Damage", 229),
    rule("edge", "BD5E7260-2674-483D-B25E-F1880C305287", "Edge", 56),
    rule("edge_effects", "EEF91475-9269-48CC-89EA-38F6C5491845", "Edge Effects", 56),
    rule("initiative", "D83F82ED-57BD-48A1-9C46-CA3D93BDE9F9", "Initiative", 159),
    rule("initiative_score", "A5D18354-17D4-4102-9295-03E6D125CB67", "Initiative Score", 159),
    rule("initiative_passes", "EFEAB27C-2290-46C5-AD1B-0C3D4AD54013", "Initiative Passes", 159),
    rule("wound_modifiers", "03B04C9D-0F0D-4B90-A349-FB9367DDC760", "Wound Modifiers", 169),
    rule("spellcasting", "9D6E69A6-4DA5-4EBF-8BE2-731B80BD98B9", "Spellcasting", 281),
    rule("drain", "1F8DF83E-EB12-4272-9F32-128C164AE9BF", "Drain", 278),
    rule("fading", "EF2FD565-6FF5-4EE9-930C-B67F2BEBCBE6", "Fading", 251),
    rule("surprise", "66BD0A37-ED89-4B29-B07A-F9A6A7A34208", "Surprise", 192),
    rule("composure", "0B5E5682-F681-48C7-B412-E8637D5BA734", "Composure", 152),
    rule("judge_intentions", "410A23CC-5D9C-4EA1-9B9F-0D03CB3E79BE", "Judge Intentions", 152),
    rule("memory", "5F7F2D93-4636-4665-9F8F-5EB59341649B", "Memory", 152),
    rule("lifting", "85386BE7-BE98-4375-ADFB-1B1B7A155EB7", "Lifting/Carrying", 152),
    rule("reload", "BBA80538-7903-41A5-A8F6-D98AF65A6FAE", "Reload Firearm", 167),
    rule("firing_modes", "AB8DE1E2-18C1-4914-B044-931E050BF39F", "Firing Modes", 178),
    rule("recoil", "732A86F5-70C1-4DB6-B8D6-CF555B932C27", "Recoil", 175),
    rule("called_shots", "EF058870-85A5-4D90-9862-DA79E12831E6", "Called Shots", 195),
    rule("cover", "EB5E8202-E324-4915-A2E8-BB0BB4B2D07E", "Cover", 190),
    rule("hits_thresholds", "6786B750-C157-4714-8E9A-5CCFC559959F", "Hits & Thresholds", 44),
    rule("limits", "D0142BA4-5F34-4B84-8C33-34AB00A3A9B1", "Tests and Limits", 46),
    rule("glitches", "F62541A0-20A2-4410-84F1-76F60F44AFC4", "Glitches", 45),
    rule("buying_hits", "F1C4515C-EE37-46E1-89DF-E434A140FF37", "Buying Hits", 45),
    rule("opposed_tests", "1BC5DD9C-B2FD-4E17-8F06-621CEC4B3CFB", "Opposed Tests", 47),
    rule("extended_tests", "622E657A-9E31-419D-82AA-77FA8796ED5D", "Extended Tests", 48),
    rule("teamwork_tests", "20A15517-155F-4488-923E-E6A819766398", "Teamwork Tests", 49),
    rule("defaulting", "99BF6D7E-B481-451A-A4C4-D6DB9126C064", "Defaulting", 130),
    rule("noise", "5F01F3B5-7822-4093-ACE5-18C781431532", "Noise", 230),
    rule("overwatch", "472A35D1-3B58-458E-87B9-B23DE22D08C3", "Overwatch Score and Convergence", 231),
];

/// The concept of the app's name `id`.
pub fn concept(id: &str) -> Option<&'static Concept> {
    CONCEPTS.iter().find(|c| c.id == id)
}

/// Game terms in rule texts and hints, lower case, with their concept:
/// longer terms first (so "critical glitch" is one term, not "glitch").
pub const GLOSSARY: &[(&str, &str)] = &[
    ("overwatch score", "overwatch"),
    ("initiative score", "initiative_score"),
    ("initiative passes", "initiative_passes"),
    ("initiative pass", "initiative_passes"),
    ("wound modifiers", "wound_modifiers"),
    ("wound modifier", "wound_modifiers"),
    ("critical glitch", "glitches"),
    ("opposed test", "opposed_tests"),
    ("extended test", "extended_tests"),
    ("teamwork test", "teamwork_tests"),
    ("buying hits", "buying_hits"),
    ("net hits", "hits_thresholds"),
    ("threshold", "hits_thresholds"),
    ("glitches", "glitches"),
    ("glitch", "glitches"),
    ("limits", "limits"),
    ("limit", "limits"),
    ("defaulting", "defaulting"),
    ("recoil", "recoil"),
    ("drain", "drain"),
    ("fading", "fading"),
    ("noise", "noise"),
    ("edge", "edge"),
];

/// The rules a roll is about, from its label (the words before " · ",
/// in English or as `tr` gives them) and whether Edge was used on it:
/// soak, defense, initiative … and Edge's rule.
pub fn for_roll(label: &str, edge: bool, tr: impl Fn(&str) -> String) -> Vec<&'static Concept> {
    let head = label.split(['\u{b7}', '\u{1f}']).next().unwrap_or_default().trim().to_lowercase();
    let is = |en: &str| head == en.to_lowercase() || head == tr(en).to_lowercase();
    let mut out: Vec<&'static Concept> = Vec::new();
    let by: &[(&str, &str)] = &[
        ("Soak", "soak"),
        ("Damage resistance", "soak"),
        ("Defense", "ranged_defense"),
        ("Suppression", "suppressive_fire"),
        ("Initiative", "initiative"),
        ("Drain", "drain"),
        ("Fading", "fading"),
        ("Biofeedback", "biofeedback"),
        ("Composure", "composure"),
        ("Judge Intentions", "judge_intentions"),
        ("Memory", "memory"),
        ("Lift/Carry", "lifting"),
    ];
    for (en, id) in by {
        if is(en) {
            out.extend(concept(id));
        }
    }
    if edge {
        out.extend(concept("edge_effects"));
    }
    out.dedup_by_key(|c| c.id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concepts_are_records_of_the_game_data() {
        let store = crate::data::DataStore::discover().expect("resources/data");
        for c in CONCEPTS {
            let (container, item) = if c.file == "actions.xml" { ("actions", "action") } else { ("rules", "rule") };
            let doc = store.doc(c.file).unwrap();
            let r = crate::data::records(&doc, container, item).into_iter().find(|r| r.id().eq_ignore_ascii_case(c.record));
            let r = r.unwrap_or_else(|| panic!("{}: no record {}", c.id, c.record));
            assert_eq!(r.name(), c.title, "{}", c.id);
            assert_eq!(crate::sources::SourceRef::of(r.el()).map(|s| (s.book, s.page)), Some((c.book.to_owned(), c.page)), "{}", c.id);
        }
        for (_, id) in GLOSSARY {
            assert!(concept(id).is_some(), "{id}");
        }
    }

    #[test]
    fn rolls_find_their_rules() {
        let en = |s: &str| s.to_owned();
        let ids = |v: Vec<&Concept>| v.iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(ids(for_roll("Soak \u{b7} Ganger", false, en)), ["soak"]);
        assert_eq!(ids(for_roll("Defense \u{b7} Ganger", true, en)), ["ranged_defense", "edge_effects"]);
        assert_eq!(ids(for_roll("Pistols \u{b7} Ares Predator V", false, en)), Vec::<&str>::new());
        assert_eq!(ids(for_roll("Abwehr \u{b7} X", false, |s| if s == "Defense" { "Abwehr".into() } else { s.into() })), ["ranged_defense"]);
    }
}
