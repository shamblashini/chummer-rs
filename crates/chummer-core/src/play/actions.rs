//! The book's actions (`actions.xml`) for "What can I do?": each with its
//! cost, where it belongs (combat, magic, the Matrix …), the game data's
//! one-line summary, and the dice pool when the app can work it out for a
//! character.

use crate::calc::Sheet;
use crate::character::Character;
use crate::data::{self, DataStore};
use crate::sources::SourceRef;
use crate::xml::Element;

/// What an action costs in a pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Cost {
    Free,
    Simple,
    Complex,
    Interrupt,
}

impl Cost {
    pub const ALL: [Cost; 4] = [Cost::Free, Cost::Simple, Cost::Complex, Cost::Interrupt];

    pub fn label(self) -> &'static str {
        match self {
            Cost::Free => "Free",
            Cost::Simple => "Simple",
            Cost::Complex => "Complex",
            Cost::Interrupt => "Interrupt",
        }
    }

    fn parse(s: &str) -> Option<Cost> {
        match s {
            "Free" => Some(Cost::Free),
            "Simple" => Some(Cost::Simple),
            "Complex" => Some(Cost::Complex),
            "Interrupt" => Some(Cost::Interrupt),
            _ => None,
        }
    }
}

/// Where an action belongs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Context {
    Combat,
    Movement,
    Social,
    Magic,
    Matrix,
    Rigging,
}

impl Context {
    pub const ALL: [Context; 6] = [Context::Combat, Context::Movement, Context::Social, Context::Magic, Context::Matrix, Context::Rigging];

    pub fn label(self) -> &'static str {
        match self {
            Context::Combat => "Combat",
            Context::Movement => "Movement",
            Context::Social => "Social",
            Context::Magic => "Magic",
            Context::Matrix => "Matrix",
            Context::Rigging => "Rigging",
        }
    }
}

/// One of the book's actions (its variants, "Cast Spell (Detection)" …,
/// are one action).
#[derive(Debug, Clone, PartialEq)]
pub struct BookAction {
    /// The first variant's record id (its rule's key).
    pub id: String,
    /// The name without the variant ("Cast Spell").
    pub name: String,
    pub variants: usize,
    pub cost: Cost,
    pub context: Context,
    /// What an Interrupt takes off the Initiative Score.
    pub initiative: Option<i32>,
    /// The game data's one-line summary.
    pub summary: String,
    /// The test, as the game data writes it ("{AGI} + {Throwing Weapons}
    /// v. {Action: Ranged Defense}").
    pub test: String,
    /// Its limit, the same way ("{Icon: Sleaze}", "{Spell: Force}").
    pub limit: String,
    pub source: Option<SourceRef>,
    /// Only for those who learned it (a martial-art technique).
    pub unlock: bool,
    /// Only for technomancers (sprites, complex forms).
    pub resonance: bool,
}

/// The name without what is in its last brackets.
fn base_name(name: &str) -> String {
    match name.find(" (") {
        Some(i) if name.ends_with(')') => name[..i].to_owned(),
        _ => name.to_owned(),
    }
}

fn context_of(e: &Element, name: &str, test: &str) -> Context {
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w) || test.contains(w));
    if e.get("category") == "Matrix" || has(&["{Icon", "{Computer}", "{Hacking}", "{Cybercombat}", "{Electronic Warfare}", "{Software}", "{RES}", "Sprite", "Complex Form"]) {
        Context::Matrix
    } else if has(&["Vehicle", "Rigger", "Ramming", "Target Lock", "Confuse Pilot", "Sensor", "{Pilot", "{Gunnery}"]) {
        Context::Rigging
    } else if has(&["{MAG}", "Spell", "Spirit", "Astral", "Assense", "Banish", "Summon", "Focus", "Dispelling", "Mana Barrier"]) {
        Context::Magic
    } else if ["Run", "Sprint", "Drop Prone", "Stand Up", "Kip-Up"].contains(&name) {
        Context::Movement
    } else if name.starts_with("Gesture") || name.starts_with("Speak") || name.starts_with("Playing Possum") || name.starts_with("Observe") {
        Context::Social
    } else {
        Context::Combat
    }
}

/// The game data's summary as words: "{Action: Throw Weapon (Grenade)}"
/// is "Throw Weapon (Grenade)".
fn plain(s: &str) -> String {
    let mut out = s.to_owned();
    // Innermost first ("{{Spell: Drain} + 3}").
    while let Some(j) = out.find('}') {
        let Some(i) = out[..j].rfind('{') else { break };
        let inner = out[i + 1..j].to_owned();
        out.replace_range(i..=j, inner.split_once(": ").map_or(&inner, |(_, v)| v));
    }
    out
}

/// Every action of the book a character can take in a pass, in the game
/// data's order (a host's IC and tests that take no action left out).
pub fn all(store: &DataStore) -> Vec<BookAction> {
    let Ok(doc) = store.doc("actions.xml") else { return Vec::new() };
    let mut out: Vec<BookAction> = Vec::new();
    for r in data::records(&doc, "actions", "action") {
        let e = r.el();
        let Some(cost) = Cost::parse(&e.get("type")) else { continue };
        let full = r.name();
        if full.ends_with(" IC") {
            continue;
        }
        let name = base_name(&full);
        if let Some(a) = out.iter_mut().find(|a| a.name == name && a.cost == cost) {
            a.variants += 1;
            continue;
        }
        let test = e.child("test").map(|t| t.get("dice")).filter(|d| d != "None").unwrap_or_default();
        let summary = plain(&e.child("test").map(|t| t.get("bonusstring")).unwrap_or_default());
        let context = context_of(e, &full, &test);
        out.push(BookAction {
            id: r.id(),
            initiative: e.get_i32("initiativecost").filter(|v| *v != 0).map(|v| v.abs()),
            resonance: full.contains("Sprite") || full.contains("Complex Form") || test.contains("{RES}"),
            unlock: e.child("requireunlock").is_some(),
            name,
            variants: 1,
            cost,
            context,
            summary,
            test,
            limit: e.child("test").map(|t| t.get("limit")).unwrap_or_default(),
            source: SourceRef::of(e),
        });
    }
    out
}

/// [`all`] of the shared data, read once.
pub fn shared() -> &'static [BookAction] {
    static ALL: std::sync::OnceLock<Vec<BookAction>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| data::shared_store().map(all).unwrap_or_default())
}

/// What a character can do at all: magic, the Matrix, rigging.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Can {
    pub magic: bool,
    /// A cyberdeck, an RCC or a living persona.
    pub matrix: bool,
    pub resonance: bool,
    /// A control rig or an RCC.
    pub rigging: bool,
}

pub fn can(ch: &Character) -> Can {
    let rig = super::rigging::rig(ch, false);
    let deck = super::matrix::shown_device(ch).is_some_and(|d| super::matrix::total(d, "Attack") > 0 || super::matrix::total(d, "Sleaze") > 0);
    Can { magic: ch.mag_enabled(), matrix: deck || rig.rcc.is_some() || ch.res_enabled(), resonance: ch.res_enabled(), rigging: rig.control_rig > 0 || rig.rcc.is_some() }
}

/// The martial-art techniques a character learned (lower case).
pub fn techniques(ch: &Character) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(e: &Element, out: &mut Vec<String>) {
        for c in e.elements() {
            if c.name == "technique" {
                out.push(c.get("name").to_lowercase());
            }
            walk(c, out);
        }
    }
    if let Some(m) = ch.doc.child("martialarts") {
        walk(m, &mut out);
    }
    out
}

impl BookAction {
    /// Whether the character can take it (`learned`: their techniques).
    pub fn open_to(&self, can: Can, learned: &[String]) -> bool {
        let fits = match self.context {
            Context::Magic => can.magic,
            Context::Matrix => can.matrix && (!self.resonance || can.resonance),
            Context::Rigging => can.rigging,
            _ => true,
        };
        fits && (!self.unlock || learned.contains(&self.name.to_lowercase()))
    }

    /// The dice pool of its test for a character: the attribute and the
    /// skill (or defaulting), the wound and sustaining modifiers. `None`
    /// when the app cannot tell (a weapon's skill, a spell, an icon …).
    pub fn pool(&self, sheet: &Sheet) -> Option<i32> {
        let own = self.test.split(" v. ").next().unwrap_or_default().trim();
        if own.is_empty() {
            return None;
        }
        let mut total = 0;
        let mut attr = 0;
        let mut skill: Option<&crate::calc::SkillValues> = None;
        let mut named_skill = false;
        for part in own.split('+').map(str::trim) {
            if let Ok(n) = part.parse::<i32>() {
                total += n;
                continue;
            }
            let inner = part.strip_prefix('{').and_then(|p| p.strip_suffix('}'))?;
            let inner = inner.strip_prefix("Spell: ").unwrap_or(inner);
            if inner.len() == 3 && inner.chars().all(|c| c.is_ascii_uppercase()) {
                attr += sheet.attr(inner);
            } else if inner.contains(':') || inner.contains('{') {
                return None;
            } else {
                named_skill = true;
                skill = Some(sheet.skills.iter().find(|s| !s.knowledge && s.name == inner)?);
            }
        }
        match skill {
            Some(s) if s.disabled => return None,
            // The sheet's pool with this attribute for its own (its
            // modifiers stay; wounds and sustained spells are added once).
            Some(s) if s.rating > 0 => total += attr + s.pool - sheet.attr(&s.attribute) - sheet.dice_modifier(),
            Some(s) if s.default => total += attr - 1,
            Some(_) => return None,
            None if named_skill => return None,
            None => total += attr,
        }
        Some((total + sheet.dice_modifier()).max(0))
    }

    /// The limit of its test: the character's own, or its device's Matrix
    /// attribute. `None` when it has none or it is chosen (a Force).
    pub fn limit_of(&self, ch: &Character, sheet: &Sheet) -> Option<i32> {
        match self.limit.trim_matches(['{', '}']) {
            "Physical" => Some(sheet.limit_physical),
            "Mental" => Some(sheet.limit_mental),
            "Social" => Some(sheet.limit_social),
            "Astral" => Some(sheet.limit_astral),
            l => {
                let of = l.strip_prefix("Icon: ")?;
                super::matrix::shown_device(ch).map(|d| super::matrix::total(d, of))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_books_actions() {
        let store = DataStore::discover().expect("resources/data");
        let all = all(&store);
        let find = |n: &str| all.iter().find(|a| a.name == n).unwrap_or_else(|| panic!("{n}"));
        assert_eq!(find("Cast Spell").variants, 17, "a spell type is a variant");
        assert_eq!(find("Cast Spell").context, Context::Magic);
        assert_eq!(find("Full Defense").cost, Cost::Interrupt);
        assert_eq!(find("Full Defense").initiative, Some(10));
        assert_eq!(find("Run").context, Context::Movement);
        assert_eq!(find("Brute Force").context, Context::Matrix);
        assert_eq!(find("Ramming").context, Context::Rigging);
        assert!(find("Compile Sprite").resonance);
        assert!(find("Haymaker").unlock);
        assert!(all.iter().all(|a| !a.name.ends_with(" IC")), "a host's IC is not the character's");
        assert!(all.iter().all(|a| !a.summary.contains('{')), "summaries in words");
        assert_eq!(plain("Use {Action: Dodge} or {Skill: Gymnastics}."), "Use Dodge or Gymnastics.");
        for c in Cost::ALL {
            assert!(all.iter().any(|a| a.cost == c), "{c:?}");
        }
    }

    #[test]
    fn who_can_take_what() {
        let store = DataStore::discover().unwrap();
        let all = all(&store);
        let find = |n: &str| all.iter().find(|a| a.name == n).unwrap().clone();
        let mundane = Can::default();
        assert!(find("Run").open_to(mundane, &[]));
        assert!(!find("Cast Spell").open_to(mundane, &[]));
        assert!(!find("Brute Force").open_to(mundane, &[]));
        assert!(find("Brute Force").open_to(Can { matrix: true, ..mundane }, &[]));
        assert!(!find("Compile Sprite").open_to(Can { matrix: true, ..mundane }, &[]), "a decker compiles no sprite");
        assert!(!find("Haymaker").open_to(mundane, &[]));
        assert!(find("Haymaker").open_to(mundane, &["haymaker".into()]));
    }

    #[test]
    fn pools_for_a_character() {
        let engine = crate::engine::Engine::load().unwrap();
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Munin_Career.chum5");
        let ch = Character::load(&p).unwrap();
        let sheet = engine.sheet(&ch);
        let all = all(&engine.store);
        let find = |n: &str| all.iter().find(|a| a.name == n).unwrap().clone();
        let throw = find("Throw Weapon").pool(&sheet).expect("Agility + Throwing Weapons");
        let skill = sheet.skills.iter().find(|s| s.name == "Throwing Weapons").unwrap();
        let expect = if skill.rating > 0 { sheet.attr("AGI") + skill.rating } else { sheet.attr("AGI") - 1 } + sheet.dice_modifier();
        assert_eq!(throw, expect.max(0));
        assert_eq!(find("Fire Semi-Auto").pool(&sheet), None, "a weapon's skill: its card rolls it");
        assert_eq!(find("Run").pool(&sheet), None, "no test");
    }
}
