//! Everything a character can roll at the table, with its dice: the one
//! list the chat's commands, the GM's roll requests and the quick rolls
//! share. The numbers come from the code that works each out for its own
//! page (the sheet, `combat::plan`, `items::weapon`, `play::rigging`,
//! `items::magic`, `calc::spell_defense`); nothing is worked out twice.
//!
//! A target has a key (`attr:AGI`, `skill:Pistols`, `test:defense`); a
//! request names it by key and label, and the player's app finds it on
//! its own character ([`find`]).

use crate::calc::Sheet;
use crate::campaign::damage::{Attack, Defender, Incoming};
use crate::character::Character;
use crate::combat::plan;

/// How a target is rolled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum How {
    /// Dice for hits.
    #[default]
    Pool,
    /// Damage resistance: takes a damage code, and shows the damage left.
    Soak,
    /// Score + this many d6 (`pool` is the score).
    Initiative(i32),
}

/// The initiatives a character can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Init {
    Physical,
    Astral,
    Cold,
    Hot,
}

impl Init {
    pub fn key(self) -> &'static str {
        match self {
            Init::Physical => "init:physical",
            Init::Astral => "init:astral",
            Init::Cold => "init:cold",
            Init::Hot => "init:hot",
        }
    }

    /// Which one, beside the word Initiative.
    pub fn label(self) -> &'static str {
        match self {
            Init::Physical => "Physical",
            Init::Astral => "Astral",
            Init::Cold => "Cold-sim",
            Init::Hot => "Hot-sim",
        }
    }

    pub fn from_key(key: &str) -> Option<Init> {
        [Init::Physical, Init::Astral, Init::Cold, Init::Hot].into_iter().find(|i| i.key().eq_ignore_ascii_case(key))
    }
}

/// The initiatives the character has, with score and dice: physical,
/// astral (awakened), Matrix (with a device).
pub fn initiatives(ch: &Character, s: &Sheet) -> Vec<(Init, i32, i32)> {
    let mut out = vec![(Init::Physical, s.initiative, s.initiative_dice)];
    if s.attr("MAG") > 0 {
        out.push((Init::Astral, s.astral_initiative, s.astral_initiative_dice));
    }
    if crate::play::matrix::shown_device(ch).is_some() || ch.is_ai() {
        out.push((Init::Cold, s.matrix_cold_initiative, s.matrix_cold_dice));
        out.push((Init::Hot, s.matrix_hot_initiative, s.matrix_hot_dice));
    }
    out
}

/// One thing to roll.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RollTarget {
    /// `attr:AGI`, `skill:Pistols`, `test:defense`.
    pub key: String,
    /// "Agility", "Pistols", "Defense".
    pub label: String,
    /// Other words that find it ("resist", "AGI").
    pub aka: &'static [&'static str],
    /// "Tests", "Weapons", "Skills", "Attributes"...
    pub group: &'static str,
    /// The dice, with the modifiers that count for it.
    pub pool: i32,
    /// The limit on hits, when one applies.
    pub limit: Option<i32>,
    pub how: How,
    /// What it is worked out from, or what else to know ("8P AP -2").
    pub note: String,
}

/// The attributes, by code and name.
pub static ATTRIBUTES: [(&str, &str); 11] = [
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

/// The tests every character has: key, name, other words.
const TESTS: [(&str, &str, &[&str]); 11] = [
    ("defense", "Defense", &[]),
    ("defense-dodge", "Defense: Dodge", &["dodge"]),
    ("defense-block", "Defense: Block", &["block"]),
    ("defense-parry", "Defense: Parry", &["parry"]),
    ("defense-full", "Full defense", &["defense: full"]),
    ("soak", "Damage Resistance", &["soak", "resist damage"]),
    ("surprise", "Surprise", &[]),
    ("composure", "Composure", &[]),
    ("judge", "Judge Intentions", &[]),
    ("memory", "Memory", &[]),
    ("lift", "Lift/Carry", &["lift", "carry"]),
];

/// Resisting spells: the row of [`crate::calc::spell_defense`], the key,
/// the name, and whether it resists damage (wounds then do not count).
const RESIST: [(&str, &str, &str, bool); 16] = [
    ("Label_SpellDefenseIndirect", "indirect", "Resist indirect spell", true),
    ("Label_SpellDefenseDirectSoakMana", "direct-mana", "Resist direct mana spell", true),
    ("Label_SpellDefenseDirectSoakPhysical", "direct-physical", "Resist direct physical spell", true),
    ("Label_SpellDefenseDetection", "detection", "Resist detection spell", false),
    ("Label_SpellDefenseDecAttBOD", "decrease-bod", "Resist Decrease Body", false),
    ("Label_SpellDefenseDecAttAGI", "decrease-agi", "Resist Decrease Agility", false),
    ("Label_SpellDefenseDecAttREA", "decrease-rea", "Resist Decrease Reaction", false),
    ("Label_SpellDefenseDecAttSTR", "decrease-str", "Resist Decrease Strength", false),
    ("Label_SpellDefenseDecAttCHA", "decrease-cha", "Resist Decrease Charisma", false),
    ("Label_SpellDefenseDecAttINT", "decrease-int", "Resist Decrease Intuition", false),
    ("Label_SpellDefenseDecAttLOG", "decrease-log", "Resist Decrease Logic", false),
    ("Label_SpellDefenseDecAttWIL", "decrease-wil", "Resist Decrease Willpower", false),
    ("Label_SpellDefenseIllusionMana", "illusion-mana", "Resist mana illusion", false),
    ("Label_SpellDefenseIllusionPhysical", "illusion-physical", "Resist physical illusion", false),
    ("Label_SpellDefenseManipMental", "manipulation-mental", "Resist mental manipulation", false),
    ("Label_SpellDefenseManipPhysical", "manipulation-physical", "Resist physical manipulation", false),
];

/// The defender's side of an attack: Body (an A.I.'s home node), armor,
/// and the sustained spells' dice (wounds do not count; SR5 p. 169, 281).
pub fn defender(ch: &Character, sheet: &Sheet) -> Defender {
    Defender { body: crate::calc::soak_body(ch, sheet), armor: sheet.armor, bonus: sheet.sustain_modifier }
}

/// Resisting `a`: the dice, the kind of damage after armor.
pub fn soak(ch: &Character, sheet: &Sheet, a: Attack) -> Incoming {
    crate::campaign::damage::incoming(a, defender(ch, sheet))
}

fn limit_of(sheet: &Sheet, attribute: &str) -> Option<i32> {
    match attribute {
        "AGI" | "BOD" | "REA" | "STR" => Some(sheet.limit_physical),
        "LOG" | "INT" | "WIL" => Some(sheet.limit_mental),
        "CHA" => Some(sheet.limit_social),
        _ => None,
    }
}

/// Everything the character can roll, the tests first.
pub fn targets(ch: &Character, sheet: &Sheet) -> Vec<RollTarget> {
    let mut out = tests(ch, sheet);
    weapons(ch, sheet, &mut out);
    let (skills, knowledge): (Vec<_>, Vec<_>) = skills(sheet).into_iter().partition(|t| t.group == "Skills");
    out.extend(skills);
    others(ch, sheet, &mut out);
    out.extend(knowledge);
    out
}

/// The tests and attributes everyone has, without a character (no dice):
/// what can be asked for before anyone is loaded.
pub fn common() -> Vec<RollTarget> {
    let how = |k: &str| if k == "soak" { How::Soak } else { How::Pool };
    let tests = TESTS.iter().map(|(k, label, aka)| RollTarget { key: format!("test:{k}"), label: (*label).into(), aka, group: "Tests", how: how(k), ..Default::default() });
    let init = RollTarget { key: Init::Physical.key().into(), label: "Initiative".into(), aka: &["init"], group: "Tests", how: How::Initiative(1), ..Default::default() };
    let attributes = ATTRIBUTES.iter().map(|(c, name)| RollTarget { key: format!("attr:{c}"), label: (*name).into(), aka: std::slice::from_ref(c), group: "Attributes", ..Default::default() });
    std::iter::once(init).chain(tests).chain(attributes).collect()
}

/// The rolls made most at the table: Defense, Soak, Composure, Judge
/// Intentions, then the `n` trained skills with the biggest pools, each
/// followed by its specialisations.
pub fn quick(ch: &Character, sheet: &Sheet, n: usize) -> Vec<RollTarget> {
    let tests = tests(ch, sheet);
    let mut out: Vec<RollTarget> = ["test:defense", "test:soak", "test:composure", "test:judge"].iter().filter_map(|k| find(&tests, k, "").cloned()).collect();
    let mut best: Vec<_> = sheet.skills.iter().filter(|s| s.rating > 0 && !s.disabled).collect();
    best.sort_by(|a, b| b.pool.cmp(&a.pool).then(a.name.cmp(&b.name)));
    let all = skills(sheet);
    for s in best.into_iter().take(n) {
        let key = format!("skill:{}", s.name);
        out.extend(all.iter().filter(|t| t.key == key || t.key.strip_prefix(&key).is_some_and(|x| x.starts_with('/'))).cloned());
    }
    out
}

fn tests(ch: &Character, sheet: &Sheet) -> Vec<RollTarget> {
    // Wounds and sustained spells (skill pools hold them already).
    let wound = sheet.dice_modifier();
    let mut out = Vec::new();
    let test = |key: &str, pool: i32| {
        let (k, label, aka) = TESTS.iter().find(|t| t.0 == key).copied().unwrap_or(("", "", &[]));
        RollTarget { key: format!("test:{k}"), label: label.into(), aka, group: "Tests", pool: pool.max(0), ..Default::default() }
    };
    let inits = initiatives(ch, sheet);
    for (kind, score, dice) in &inits {
        let t = RollTarget { key: kind.key().into(), group: "Tests", pool: *score, how: How::Initiative(*dice), ..Default::default() };
        out.push(match kind {
            Init::Physical => RollTarget { label: "Initiative".into(), aka: &["init", "physical initiative"], ..t },
            k => RollTarget { label: format!("{} initiative", k.label()), aka: if *k == Init::Hot { &["matrix initiative", "vr initiative"] } else { &[] }, ..t },
        });
    }
    for c in plan::choices(true) {
        let (f, limit) = plan::defense(sheet, &plan::DefenseCtx { melee: true, ..Default::default() }, c, &Default::default());
        let key = match c {
            plan::Choice::Normal => "defense",
            plan::Choice::Dodge => "defense-dodge",
            plan::Choice::Block => "defense-block",
            plan::Choice::Parry => "defense-parry",
            plan::Choice::FullDefense => "defense-full",
        };
        out.push(RollTarget { limit: limit.map(|l| l.total()), ..test(key, f.total()) });
    }
    out.push(RollTarget { how: How::Soak, note: format!("Body + armor {}", sheet.armor), ..test("soak", soak(ch, sheet, Attack::default()).soak_pool) });
    let seis = crate::play::biodrone::implants(ch).seis_dice();
    out.push(test("surprise", sheet.attr("REA") + sheet.attr("INT") + ch.improvements.val_int("Surprise", None) + seis + wound));
    out.push(test("composure", sheet.composure + wound));
    out.push(test("judge", sheet.judge_intentions + wound));
    out.push(test("memory", sheet.memory + wound));
    out.push(test("lift", sheet.lift_carry + wound));
    // Drain and fading, with the tradition's or the stream's attributes.
    let magic = crate::items::magic::summary::magic_summary_with(ch, sheet, crate::data::shared_store());
    for (key, label, expression, pool) in [("drain", "Drain", &magic.drain_expression, magic.drain_pool), ("fading", "Fading", &magic.fading_expression, magic.fading_pool)] {
        if !expression.trim().is_empty() {
            let from = expression.replace(['{', '}'], "");
            out.push(RollTarget { key: format!("test:{key}"), label: label.into(), aka: if key == "drain" { &["resist drain"] } else { &["resist fading"] }, group: "Tests", pool: (pool + wound).max(0), note: from, ..Default::default() });
        }
    }
    out
}

/// The attacks: the pool, the Accuracy, and the damage.
fn weapons(ch: &Character, sheet: &Sheet, out: &mut Vec<RollTarget>) {
    for w in ch.items("weapons", "weapon") {
        let st = crate::items::weapon::stats(ch, sheet, w);
        let custom = w.get("weaponname");
        let label = if custom.trim().is_empty() { w.get("name") } else { custom };
        let note = if matches!(st.ap.as_str(), "" | "-" | "0") { st.damage.clone() } else { format!("{} AP {}", st.damage, st.ap) };
        let t = RollTarget { key: format!("weapon:{}", w.get("guid")), label, group: "Weapons", pool: st.dice_pool.max(0), limit: Some(st.accuracy), note, ..Default::default() };
        // Two of the same are one choice.
        if !out.iter().any(|o| o.group == "Weapons" && (&o.label, o.pool, o.limit, &o.note) == (&t.label, t.pool, t.limit, &t.note)) {
            out.push(t);
        }
    }
}

/// The skills it can roll, each followed by its specialisations.
fn skills(sheet: &Sheet) -> Vec<RollTarget> {
    let mut out = Vec::new();
    for s in sheet.skills.iter().chain(&sheet.knowledge_skills).filter(|s| !s.disabled && (s.rating > 0 || s.default)) {
        let t = RollTarget { key: format!("skill:{}", s.name), label: s.name.clone(), group: if s.knowledge { "Knowledge" } else { "Skills" }, pool: s.pool.max(0), limit: limit_of(sheet, &s.attribute), ..Default::default() };
        let special: Vec<RollTarget> = s.specs.iter().filter(|_| s.spec_bonus > 0).map(|x| RollTarget { key: format!("{}/{x}", t.key), label: format!("{} ({x})", t.label), pool: (s.pool + s.spec_bonus).max(0), ..t.clone() }).collect();
        out.push(t);
        out.extend(special);
    }
    out
}

/// Attributes, magic and Matrix actions, resisting spells, vehicles.
fn others(ch: &Character, sheet: &Sheet, out: &mut Vec<RollTarget>) {
    let wound = sheet.dice_modifier();
    for (code, name) in &ATTRIBUTES {
        let v = sheet.attr(code);
        if v <= 0 && matches!(*code, "MAG" | "RES") {
            continue;
        }
        out.push(RollTarget { key: format!("attr:{code}"), label: (*name).to_owned(), aka: std::slice::from_ref(code), group: "Attributes", pool: (v + wound).max(0), ..Default::default() });
    }
    // Magic and Matrix actions whose dice the sheet gives.
    use crate::play::actions::{self, Context};
    let can = actions::can(ch);
    if can.magic || can.matrix {
        let learned = actions::techniques(ch);
        for a in actions::shared().iter().filter(|a| matches!(a.context, Context::Magic | Context::Matrix) && a.open_to(can, &learned)) {
            if let Some(pool) = a.pool(sheet) {
                if !out.iter().any(|t| t.label.eq_ignore_ascii_case(&a.name)) {
                    out.push(RollTarget { key: format!("action:{}", a.id), label: a.name.clone(), group: a.context.label(), pool, limit: a.limit_of(ch, sheet), ..Default::default() });
                }
            }
        }
    }
    if can.matrix {
        out.push(RollTarget { key: "test:biofeedback".into(), label: "Resist biofeedback".into(), group: "Matrix", pool: plan::feedback_pool(ch, sheet).total().max(0), ..Default::default() });
    }
    let rows = crate::calc::spell_defense(ch, sheet);
    for (row, key, label, damage) in RESIST {
        if let Some((_, v)) = rows.iter().find(|(r, _)| *r == row) {
            let pool = v + if damage { sheet.sustain_modifier } else { wound };
            out.push(RollTarget { key: format!("resist:{key}"), label: label.into(), aka: &["spell resistance"], group: "Resist spells", pool: pool.max(0), ..Default::default() });
        }
    }
    // Vehicles and drones, in their control modes (wounds already in).
    for d in &sheet.drones {
        let how = if d.test == crate::play::rigging::Test::Initiative { How::Initiative(d.init_dice) } else { How::Pool };
        out.push(RollTarget { key: d.key.clone(), label: d.label.clone(), group: "Drones", pool: d.dice, limit: d.limit, how, note: d.blocked.clone().unwrap_or_default(), ..Default::default() });
    }
}

/// The target a request names, among a character's: by key, else by what
/// it is called (a weapon's key is another character's; an older app's
/// keys).
pub fn find<'t>(targets: &'t [RollTarget], key: &str, label: &str) -> Option<&'t RollTarget> {
    let called = |t: &&RollTarget| t.label.eq_ignore_ascii_case(label) || t.aka.iter().any(|a| a.eq_ignore_ascii_case(label));
    targets.iter().find(|t| t.key.eq_ignore_ascii_case(key)).or_else(|| targets.iter().find(called)).or_else(|| (key == "test:perception").then(|| find(targets, "skill:Perception", "")).flatten())
}

/// Target `key` of one character ([`find`] in a fresh list).
pub fn resolve(ch: &Character, sheet: &Sheet, key: &str) -> Option<RollTarget> {
    find(&targets(ch, sheet), key, "").cloned()
}

/// The target as this character rolls it, also when it lacks it: a skill
/// it does not know and cannot default on rolls no dice, so the table
/// sees that.
pub fn find_any(targets: &[RollTarget], key: &str, label: &str) -> RollTarget {
    find(targets, key, label).cloned().unwrap_or_else(|| RollTarget { key: key.to_owned(), label: label.to_owned(), group: "Skills", ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str) -> Option<(Character, Sheet)> {
        let engine = crate::engine::Engine::load().ok()?;
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        let ch = Character::load(&p).unwrap();
        let sheet = engine.sheet(&ch);
        Some((ch, sheet))
    }

    #[test]
    fn a_characters_targets() {
        let Some((ch, sheet)) = load("Munin_Career.chum5") else { return };
        let t = targets(&ch, &sheet);
        let get = |k: &str| find(&t, k, "").unwrap_or_else(|| panic!("{k}: {t:?}"));
        assert_eq!(get("attr:AGI").pool, (sheet.attr("AGI") + sheet.dice_modifier()).max(0));
        assert_eq!(get("TEST:defense").label, "Defense");
        assert_eq!(get("test:soak").pool, sheet.attr("BOD") + sheet.armor + sheet.sustain_modifier);
        assert_eq!(get("test:soak").how, How::Soak);
        assert!(get("test:defense-full").pool > get("test:defense").pool);
        assert_eq!(get("test:defense-dodge").limit, Some(sheet.limit_physical));
        assert_eq!((get("init:physical").pool, get("init:physical").how), (sheet.initiative, How::Initiative(sheet.initiative_dice)));
        // Every weapon attack is the weapon card's.
        let w = t.iter().find(|x| x.group == "Weapons").expect("a weapon");
        let e = ch.items("weapons", "weapon").into_iter().find(|e| w.key == format!("weapon:{}", e.get("guid"))).unwrap();
        let st = crate::items::weapon::stats(&ch, &sheet, e);
        assert_eq!((w.pool, w.limit), (st.dice_pool, Some(st.accuracy)));
        // A specialisation is a choice of its own.
        if let Some(s) = sheet.skills.iter().find(|s| s.rating > 0 && s.spec_bonus > 0 && !s.specs.is_empty()) {
            let x = find(&t, "", &format!("{} ({})", s.name, s.specs[0])).unwrap();
            assert_eq!(x.pool, s.pool + s.spec_bonus);
        }
        for (i, a) in t.iter().enumerate() {
            assert!(!a.label.trim().is_empty() && !t[..i].iter().any(|b| b.key == a.key), "{a:?}");
        }
        assert!(find(&t, "skill:Underwater Basket Weaving", "Underwater Basket Weaving").is_none());
        assert_eq!(find_any(&t, "skill:Juggling", "Juggling").pool, 0);
        assert_eq!(find(&t, "weapon:someone-else's", &w.label).unwrap().key, w.key, "by name on another sheet");
    }

    /// Drain goes by the character's own tradition.
    #[test]
    fn drain_by_tradition() {
        let Some((ch, sheet)) = load("Soma (Career).chum5") else { return };
        let m = crate::items::magic::magic_summary(&ch, &sheet);
        let t = targets(&ch, &sheet);
        let drain = find(&t, "test:drain", "").map(|d| (d.pool, d.note.clone()));
        assert_eq!(drain, (!m.drain_expression.is_empty()).then(|| ((m.drain_pool + sheet.dice_modifier()).max(0), m.drain_expression.replace(['{', '}'], ""))));
    }
}
