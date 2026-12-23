//! Biodrones: critters a rigger controls through cyberware (Howling
//! Shadows p. 181-183).
//!
//! A biodrone is a character of its own, linked to the rigger as a pet.
//! How it is controlled is kept on that contact ([`rigging::MODE_FIELD`],
//! `Command::SetContactField`): on its own, directed, or jumped into.
//!
//! - CAST and the stirrup interface let the rigger direct it in AR and
//!   jump in. Jumped in, the rigger uses their own skills at −1 die with
//!   the critter's limits. The book says so of the stirrup and gives no
//!   rule for CAST, so CAST takes the same.
//! - The orientation goad only steers: the critter's own dice, limited by
//!   the lower of its Physical limit and the device's Data Processing.
//! - Which attributes a jumped-in rigger uses, the book does not say: the
//!   body's (AGI, BOD, REA, STR) are the critter's, the mind's (CHA, INT,
//!   LOG, WIL) the rigger's.

use super::rigging::{self, part, sum, DronePool, Mode, Part, Rig, Test};
use crate::calc::Sheet;
use crate::character::Character;
use crate::combat::plan;
use crate::roll_targets::{self, How};
use crate::xml::Element;

pub const TRACES_CITE: &str = "HS p. 183";
pub const RIDE_CITE: &str = "HS p. 182";

/// The cyberware that makes a critter a biodrone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Implants {
    pub cast: bool,
    /// The stirrup interface's rating (0: none).
    pub stirrup: i32,
    pub goad: bool,
    pub traces: bool,
    pub seis: bool,
    /// The chameleon pelt's rating (0: none).
    pub pelt: i32,
    commlink: bool,
}

impl Implants {
    /// A rigger can jump in, and direct it in AR.
    pub fn jump_in(self) -> bool {
        self.cast || self.stirrup > 0
    }

    /// It takes a rigger's control in some way.
    pub fn controlled(self) -> bool {
        self.jump_in() || self.goad
    }

    /// TRACES and SEIS speak to the animal through a CAST, a stirrup or
    /// an implanted commlink.
    fn linked(self) -> bool {
        self.jump_in() || self.commlink
    }

    pub fn traces_dice(self) -> i32 {
        if self.traces && self.linked() { 2 } else { 0 }
    }

    pub fn seis_dice(self) -> i32 {
        if self.seis && self.linked() { 2 } else { 0 }
    }

    /// The control modes it can be in.
    pub fn modes(self) -> &'static [Mode] {
        match (self.jump_in(), self.goad) {
            (true, _) => &[Mode::Autopilot, Mode::Remote, Mode::Cold, Mode::Hot],
            (false, true) => &[Mode::Autopilot, Mode::Remote],
            _ => &[Mode::Autopilot],
        }
    }
}

/// What the character has installed.
pub fn implants(ch: &Character) -> Implants {
    let mut r = Implants::default();
    let Some(cy) = ch.doc.child("cyberwares") else { return r };
    rigging::walk(cy, &mut |e| {
        if !matches!(e.name.as_str(), "cyberware" | "gear") {
            return;
        }
        let rating = e.get_i32("rating").unwrap_or(1).max(1);
        match e.get("name").as_str() {
            "CAST" | "CAST w/ Friend or Foe Recognition" => r.cast = true,
            "Stirrup Interface" => r.stirrup = r.stirrup.max(rating),
            "Orientation Goad" => r.goad = true,
            "TRACES" => r.traces = true,
            "SEIS" => r.seis = true,
            "Chameleon Pelt" => r.pelt = r.pelt.max(rating),
            "Commlink" => r.commlink = true,
            _ if e.get("category") == "Commlinks" => r.commlink = true,
            _ => {}
        }
    });
    r
}

/// How the biodrone linked to `contact` is controlled: as saved, as far
/// as its cyberware and the rigger's control rig allow.
pub fn mode_of(contact: &Element, imp: Implants, rig: &Rig) -> Mode {
    Mode::from_key(&contact.get(rigging::MODE_FIELD)).filter(|m| imp.modes().contains(m) && (!m.jumped_in() || rig.control_rig > 0)).unwrap_or(Mode::Autopilot)
}

/// A mode's name on the switch.
pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Remote => "Directed",
        Mode::Cold | Mode::Hot => m.short(),
        _ => "On its own",
    }
}

/// What a mode means (`imp`: with a goad alone, it only steers).
pub fn mode_tip(m: Mode, imp: Implants) -> &'static str {
    match m {
        Mode::Remote if !imp.jump_in() => "The orientation goad turns and moves it, up to 100 m away (a Simple Action). Its own dice; too crude for combat (HS p. 182).",
        Mode::Remote => "You mark targets and give commands in AR; it acts with its own dice (HS p. 181).",
        Mode::Cold => "Jumped in, cold-sim: your skills at −1 die, its body and its limits (HS p. 182); biofeedback is Stun.",
        Mode::Hot => "Jumped in, hot-sim: as cold-sim, +1 die; biofeedback is Physical.",
        _ => "It follows its training and instincts.",
    }
}

/// The dice of being jumped in: label, dice, the book.
pub fn riding(mode: Option<Mode>) -> impl Iterator<Item = (&'static str, i32, &'static str)> {
    let jumped = mode.filter(|m| m.jumped_in()).map(|_| ("Jumped in", -1, RIDE_CITE));
    jumped.into_iter().chain((mode == Some(Mode::Hot)).then_some(("Hot-sim", 1, "SR5 p. 266")))
}

const MIND: [&str; 4] = ["CHA", "INT", "LOG", "WIL"];

/// The critter's sheet with the rigger jumped in: their skills and mind,
/// its body, limits and condition monitors. Both feel their wounds.
pub fn ridden(rigger: &Sheet, rig: &Rig, critter: &Sheet, mode: Mode) -> Sheet {
    let mut s = critter.clone();
    s.ridden = Some(mode);
    for a in &mut s.attributes {
        if let Some(mine) = rigger.attr_values(&a.name).filter(|_| MIND.contains(&a.name.as_str())) {
            *a = mine.clone();
        }
    }
    s.wound_modifier = critter.wound_modifier.min(0) + rigger.wound_modifier.min(0);
    s.sustain_modifier = critter.sustain_modifier + rigger.sustain_modifier;
    let extra = s.dice_modifier() + riding(s.ridden).map(|r| r.1).sum::<i32>();
    s.skills = rigger
        .skills
        .iter()
        .cloned()
        .map(|mut k| {
            k.pool += s.attr(&k.attribute) - rigger.attr(&k.attribute) - rigger.dice_modifier() + extra;
            k
        })
        .collect();
    s.initiative = rigging::data_processing(rigger, rig) + s.attr("INT") + s.wound_modifier;
    s.initiative_dice = if mode == Mode::Hot { 4 } else { 3 };
    s
}

/// The skill's breakdown: rating, attribute, what being jumped in,
/// wounds and gear add up to `pool`.
fn skill_parts(s: &Sheet, skill: &str, pool: i32) -> Vec<Part> {
    let k = s.skills.iter().find(|k| k.name == skill);
    let (rating, code) = k.map_or((0, "AGI"), |k| (k.rating, k.attribute.as_str()));
    let whose = |mine: bool, what: &str| match (s.ridden.is_some(), mine) {
        (true, true) => format!("Your {what}"),
        (true, false) => format!("Its {what}"),
        _ => what.to_owned(),
    };
    let mut p = vec![if rating > 0 { part(whose(true, skill), rating) } else { part(format!("{} (defaulting)", whose(true, skill)), -1) }];
    p.push(part(whose(MIND.contains(&code), plan::attr_name(code)), s.attr(code)));
    p.extend(riding(s.ridden).map(|(l, d, _)| part(l, d)));
    for (l, d) in [("Wounds", s.wound_modifier.min(0)), ("Sustained spells", s.sustain_modifier)] {
        if d != 0 {
            p.push(part(l, d));
        }
    }
    let rest = pool - sum(&p);
    if rest != 0 {
        p.push(part("Gear & bonuses", rest));
    }
    p
}

/// The skills a biodrone is asked for: always the first two, the others
/// when the critter has them.
const SKILLS: [&str; 7] = ["Perception", "Sneaking", "Tracking", "Running", "Swimming", "Flight", "Gymnastics"];

/// What is needed to work out a biodrone's tests.
pub struct Biodrone<'a> {
    /// The rigger's contact it is linked to.
    pub contact: &'a str,
    pub ch: &'a Character,
    /// Its own sheet.
    pub sheet: &'a Sheet,
    pub mode: Mode,
}

/// Every test of the biodrone in its control mode.
pub fn pools(rigger: &Sheet, rig: &Rig, b: &Biodrone<'_>) -> Vec<DronePool> {
    let imp = implants(b.ch);
    let mode = b.mode;
    let jumped;
    let s = if mode.jumped_in() {
        jumped = ridden(rigger, rig, b.sheet, mode);
        &jumped
    } else {
        b.sheet
    };
    let name = b.ch.display_name();
    let goaded = mode == Mode::Remote && !imp.jump_in();
    let mut out = Vec::new();
    let mut push = |test: Test, title: &str, weapon: Option<(String, String)>, parts: Vec<Part>, limit_parts: Vec<Part>, init_dice: i32, notes: Vec<String>| {
        let what = weapon.as_ref().map_or_else(|| title.to_lowercase().replace(' ', "-"), |(g, _)| g.clone());
        out.push(DronePool {
            key: format!("drone:{}:{}:{what}", b.contact, test.key()),
            vehicle: b.contact.to_owned(),
            vehicle_name: name.clone(),
            label: format!("{title}: {name}"),
            title: title.to_owned(),
            test,
            weapon,
            mode,
            dice: sum(&parts).max(0),
            parts,
            limit: (!limit_parts.is_empty()).then(|| sum(&limit_parts).max(0)),
            limit_parts,
            init_dice,
            notes,
            blocked: None,
        });
    };
    let targets = roll_targets::targets(b.ch, s);
    // Its attacks.
    for t in &targets {
        let Some(guid) = t.key.strip_prefix("weapon:") else { continue };
        let Some(w) = super::find(&b.ch.doc, guid) else { continue };
        let st = crate::items::weapon::stats(b.ch, s, w);
        let traces = if plan::is_melee(w) { s.traces } else { 0 };
        let mut parts = skill_parts(s, &st.skill, st.dice_pool - traces);
        if traces != 0 {
            parts.push(part("TRACES", traces));
        }
        let notes = if goaded { vec!["The goad cannot make it attack: this is its own doing (HS p. 182).".into()] } else { Vec::new() };
        push(Test::Attack, &t.label, Some((guid.to_owned(), t.label.clone())), parts, vec![part("Accuracy", st.accuracy)], 0, notes);
    }
    // Its skills.
    for (n, skill) in SKILLS.iter().enumerate() {
        if n > 1 && !b.sheet.skills.iter().any(|k| k.name == *skill && k.rating > 0) {
            continue;
        }
        let Some(t) = targets.iter().find(|t| t.key.strip_prefix("skill:") == Some(skill)) else { continue };
        let Some(k) = s.skills.iter().find(|k| k.name == *skill) else { continue };
        let body = matches!(k.attribute.as_str(), "AGI" | "BOD" | "REA" | "STR");
        let mut limit = vec![part(if body { "Physical limit" } else { "Mental limit" }, t.limit.unwrap_or(0))];
        let mut notes = Vec::new();
        // The goad steers its movements.
        if goaded && *skill != "Perception" {
            let dp = rigging::data_processing(rigger, rig);
            if dp < s.limit_physical {
                limit = vec![part("Data Processing", dp)];
            }
            notes.push("Steered with the goad: limited by its Physical limit or your Data Processing, whichever is lower (HS p. 182).".into());
        }
        if *skill == "Sneaking" && imp.pelt > 0 {
            notes.push(format!("Chameleon pelt: −{} dice for whoever looks for it (HS p. 181).", imp.pelt + 2));
        }
        push(Test::Skill, skill, None, skill_parts(s, skill, k.pool), limit, 0, notes);
    }
    // Defense, damage resistance, surprise.
    let (f, _) = plan::defense(s, &Default::default(), plan::Choice::Normal, &Default::default());
    push(Test::Defense, "Defense", None, f.terms.iter().filter(|t| t.on && t.value != 0).map(|t| part(t.label.clone(), t.value)).collect(), Vec::new(), 0, Vec::new());
    for (key, test, title) in [("test:soak", Test::Soak, "Soak"), ("test:surprise", Test::Skill, "Surprise")] {
        let Some(t) = targets.iter().find(|t| t.key == key) else { continue };
        let mut parts = if t.how == How::Soak {
            vec![part("Body", s.attr("BOD")), part("Armor", s.armor)]
        } else {
            let mut p = vec![part("Reaction", s.attr("REA")), part("Intuition", s.attr("INT"))];
            if imp.seis_dice() != 0 {
                p.push(part("SEIS", imp.seis_dice()));
            }
            if s.wound_modifier < 0 {
                p.push(part("Wounds", s.wound_modifier));
            }
            p
        };
        let rest = t.pool - sum(&parts);
        if rest != 0 && t.pool > 0 {
            parts.push(part("Gear & bonuses", rest));
        }
        push(test, title, None, parts, Vec::new(), 0, Vec::new());
    }
    let note = if s.ridden.is_some() { "Jumped in: your VR initiative (SR5 p. 266)." } else { "Its own initiative." };
    push(Test::Initiative, "Initiative", None, vec![part("Initiative", s.initiative)], Vec::new(), s.initiative_dice, vec![note.into()]);
    out
}

/// The contacts of `ch` linked to a character of the campaign, with its
/// id there.
pub fn linked(ch: &Character) -> impl Iterator<Item = (&Element, String)> {
    ch.items("contacts", "contact").into_iter().filter(|c| c.get("type") == "Pet").filter_map(|c| crate::contacts::member_of(c).map(|m| (c, m)))
}
