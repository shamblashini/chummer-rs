//! The formulas of an attack, a defense and a damage resistance test,
//! worked out from a character's sheet, its weapon and the map.

use super::ranged::{self, Band, Mode, Options, Vision};
use super::state::{Conditions, TokenState};
use super::{tactics, Applies, Formula, SceneMod, Term};
use crate::calc::Sheet;
use crate::character::Character;
use crate::items::weapon;
use crate::xml::Element;

/// What an attack needs to know besides the attacker's sheet.
#[derive(Debug, Clone, Default)]
pub struct AttackCtx {
    pub mode: Option<Mode>,
    /// Metres to the target.
    pub distance: f64,
    pub conditions: Conditions,
    /// The attacker's token state.
    pub state: TokenState,
    pub running: bool,
    pub sprinting: bool,
    pub opts: Options,
    pub melee: MeleeOpts,
    pub turn: u32,
    pub mods: Vec<SceneMod>,
    /// A called shot ([`tactics::CALLED`]).
    pub called: Option<&'static tactics::Called>,
    /// A combat maneuver ([`tactics::MANEUVERS`]).
    pub maneuver: Option<&'static tactics::Maneuver>,
    /// A shotgun's choke.
    pub choke: tactics::Choke,
    /// The target is a vehicle or drone.
    pub target_vehicle: bool,
}

/// Melee options (SR5 p. 186-187).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeleeOpts {
    pub charging: bool,
    pub superior_position: bool,
    pub friends_in_melee: bool,
    pub target_prone: bool,
}

/// An attack, worked out.
#[derive(Debug, Clone, Default)]
pub struct AttackPlan {
    pub pool: Formula,
    pub limit: Formula,
    pub dv: Formula,
    pub ap: Formula,
    pub physical: bool,
    /// "e" for electricity.
    pub element: String,
    /// What the attack puts on the defense (the firing mode's modifier).
    pub defense_mods: Formula,
    pub melee: bool,
    pub mode: Option<Mode>,
    pub rounds: u32,
    pub band: Option<Band>,
    /// The weapon's reach (melee).
    pub reach: i32,
    pub weapon_name: String,
    /// Why it cannot be made as it stands (out of range, no ammo...).
    pub problems: Vec<String>,
}

/// "7P", "10S(e)", "8P(f)" → (7, physical, "e").
pub fn parse_damage(dv: &str) -> (i32, bool, String) {
    let t = dv.trim();
    let n: String = t.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    let value = n.parse().unwrap_or(0);
    let rest: String = t.chars().skip_while(|c| !c.is_ascii_digit()).skip_while(|c| c.is_ascii_digit()).collect();
    let physical = !rest.trim_start().starts_with('S');
    let element = rest.split_once('(').map(|(_, e)| e.trim_end_matches(')').to_ascii_lowercase()).unwrap_or_default();
    (value, physical, element)
}

/// "-2", "+1", "-" → −2, 1, 0.
pub fn parse_ap(ap: &str) -> i32 {
    let t: String = ap.trim().replace('\u{2212}', "-").chars().filter(|c| c.is_ascii_digit() || *c == '-' || *c == '+').collect();
    t.trim_start_matches('+').parse().unwrap_or(0)
}

/// Whether a saved weapon is a melee weapon.
pub fn is_melee(w: &Element) -> bool {
    w.get("type").eq_ignore_ascii_case("Melee")
}

/// Every item name the character has (gear, ware, accessories, its
/// metatype), lower case: what tells its vision and its smartlink.
fn names(ch: &Character) -> Vec<String> {
    fn walk(e: &Element, out: &mut Vec<String>) {
        if matches!(e.name.as_str(), "gear" | "cyberware" | "accessory" | "armormod" | "quality" | "power") {
            out.push(e.get("name").to_lowercase());
        }
        for c in e.elements() {
            if c.name != "improvements" {
                walk(c, out);
            }
        }
    }
    let mut out = vec![ch.doc.get("metatype").to_lowercase()];
    walk(&ch.doc, &mut out);
    out
}

/// What helps the character see when it shoots with `w` (SR5 p. 175).
pub fn vision(ch: &Character, w: &Element) -> Vision {
    let n = names(ch);
    let has = |k: &str| n.iter().any(|x| x.contains(k));
    let meta = n[0].as_str();
    let smartgun = w.child("accessories").is_some_and(|a| a.children_named("accessory").any(|x| x.get("name").to_lowercase().contains("smartgun"))) || w.get("name").to_lowercase().contains("smartgun");
    Vision {
        low_light: has("low-light") || ["elf", "ork", "troll"].iter().any(|m| meta.contains(m)),
        thermographic: has("thermographic") || ["dwarf", "troll"].iter().any(|m| meta.contains(m)),
        flare_compensation: has("flare compensation"),
        smartlink: smartgun && has("smartlink"),
        ultrasound: has("ultrasound"),
        magnification: has("magnification"),
    }
}

fn scene_terms(f: &mut Formula, mods: &[SceneMod], want: &[Applies]) {
    for m in mods.iter().filter(|m| want.contains(&m.applies) || m.applies == Applies::Every) {
        let mut t = Term::custom(m.label.clone(), m.value);
        t.source = super::Source::Scene;
        t.on = m.on;
        f.terms.push(t);
    }
}

use crate::play::biodrone;

/// The skill and attribute terms of a test with `skill` (its rating, or
/// defaulting), the attribute, and what else the sheet adds to `pool`.
fn skill_terms(sheet: &Sheet, skill: &str, pool: i32) -> Formula {
    let mut f = Formula::new();
    let s = sheet.skills.iter().find(|s| s.name == skill);
    let attr = s.map(|s| s.attribute.clone()).unwrap_or_else(|| "AGI".into());
    let a = sheet.attr(&attr);
    let rating = s.map_or(0, |s| s.rating);
    if rating > 0 {
        f.push(Term::base(skill, rating));
    } else {
        f.push(Term::rule(format!("{skill} (defaulting)"), -1, "SR5 p. 130"));
    }
    f.push(Term::base(attr_name(&attr), a));
    let spec = s.map_or(0, |s| s.spec_bonus);
    let known = rating + a + if rating > 0 { 0 } else { -1 };
    // The skill's pool holds wounds and sustained spells: their own terms
    // say them (not counted twice).
    let mut rest = pool - known - sheet.dice_modifier();
    for (label, dice, cite) in biodrone::riding(sheet.ridden) {
        f.push(Term::rule(label, dice, cite));
        rest -= dice;
    }
    if spec > 0 && rest >= spec {
        f.push(Term::rule("Specialization", spec, "SR5 p. 130"));
        f.push(Term::rule("Gear & bonuses", rest - spec, ""));
    } else {
        f.push(Term::rule("Gear & bonuses", rest, ""));
    }
    f
}

pub fn attr_name(code: &str) -> &'static str {
    crate::roll_targets::ATTRIBUTES.iter().find(|(c, _)| *c == code).map_or("Attribute", |(_, n)| n)
}

fn wounds(f: &mut Formula, sheet: &Sheet) {
    f.push(Term::rule("Wounds", sheet.wound_modifier.min(0), "SR5 p. 169"));
    if sheet.sustain_modifier != 0 {
        f.push(Term::rule("Sustained spells", sheet.sustain_modifier, crate::play::sustain::CITE));
    }
}

/// The attack with weapon `w` (a saved weapon of `ch`).
pub fn attack(ch: &Character, sheet: &Sheet, w: &Element, ctx: &AttackCtx) -> AttackPlan {
    let st = weapon::stats(ch, sheet, w);
    let melee = is_melee(w);
    let mut p = AttackPlan { melee, weapon_name: w.get("name"), reach: st.reach, ..Default::default() };
    let traces = if melee { sheet.traces } else { 0 };
    let mut pool = skill_terms(sheet, &st.skill, st.dice_pool - traces);
    pool.push(Term::rule("TRACES", traces, biodrone::TRACES_CITE));
    wounds(&mut pool, sheet);
    let unarmed = st.skill == "Unarmed Combat" && w.get("accuracy").trim().eq_ignore_ascii_case("Physical");
    p.limit = if unarmed || st.accuracy <= 0 { Formula::new().with(Term::base("Physical limit", sheet.limit_physical)) } else { Formula::new().with(Term::base("Accuracy", st.accuracy)) };
    let (dv, physical, element) = parse_damage(&st.damage);
    p.dv = Formula::new().with(Term::base(format!("{} DV", p.weapon_name), dv));
    p.ap = Formula::new().with(Term::base("AP", parse_ap(&st.ap)));
    p.physical = physical;
    p.element = element;
    let shocked = ctx.state.shocked_until >= ctx.turn && ctx.turn > 0;
    if melee {
        let m = ctx.melee;
        if m.charging {
            pool.push(Term::rule("Charging", 2, "SR5 p. 186"));
        } else if ctx.running && !ctx.sprinting {
            pool.push(Term::rule("Running", -2, "SR5 p. 162"));
        }
        if ctx.state.prone {
            pool.push(Term::rule("Prone", -1, "SR5 p. 187"));
        }
        if m.superior_position {
            pool.push(Term::rule("Superior position", 2, "SR5 p. 187"));
        }
        if m.friends_in_melee {
            pool.push(Term::rule("Friends in the melee", 1, "SR5 p. 187"));
        }
        if m.target_prone && !ctx.state.prone {
            pool.push(Term::rule("Opponent prone", 1, "SR5 p. 187"));
        }
        if (ctx.opts.called || ctx.opts.vitals) && ctx.called.is_none() {
            pool.push(Term::rule("Called shot", -4, "SR5 p. 195"));
        }
        if ctx.opts.off_hand {
            pool.push(Term::rule("Off hand", -2, "SR5 p. 187"));
        }
        if shocked {
            pool.push(Term::rule("Shocked", -1, "SR5 p. 170"));
        }
        // Light and visibility only.
        let c = Conditions { wind: 0, glare: 0, ..ctx.conditions };
        let (env, what) = ranged::environment(c, Band::Short, vision(ch, w), false);
        if env != 0 {
            pool.push(Term::rule(format!("Conditions: {}", what.join(", ")), env, "SR5 p. 187"));
        }
        scene_terms(&mut pool, &ctx.mods, &[Applies::Attacks, Applies::MeleeAttacks]);
        if ctx.distance > 1.5 + st.reach.max(0) as f64 + 0.5 {
            p.problems.push(format!("Out of reach ({:.0} m)", ctx.distance));
        }
    } else {
        let modes = Mode::of_weapon(&w.get("mode"));
        let mode = ctx.mode.filter(|m| modes.contains(m)).unwrap_or(modes[0]);
        p.mode = Some(mode);
        let left = crate::play::ammo::remaining(w);
        // A thrown grenade is the ammunition itself.
        let thrown = tactics::Launch::of(&w.get("name"), &w.get("category")).thrown() && crate::campaign::scene::Blast::parse(&w.get("name"), &st.damage).is_some();
        let needs = crate::play::ammo::uses_ammo(w) && !thrown;
        p.rounds = if needs { mode.rounds().min(left.max(0) as u32) } else { mode.rounds() };
        if needs && left <= 0 {
            p.problems.push("Out of ammunition".into());
        }
        let band = ranged::band(ctx.distance, ranged::ends(&st.ranges));
        p.band = band;
        let Some(b) = band else {
            p.problems.push(format!("Out of range ({:.0} m)", ctx.distance));
            p.pool = pool;
            return p;
        };
        // A maneuver fires its own rounds (Double-tap 2, Aimed burst 3...).
        if let Some(m) = ctx.maneuver.filter(|m| m.rounds > 0) {
            p.rounds = if needs { m.rounds.min(left.max(0) as u32) } else { m.rounds };
        }
        let rc = ranged::recoil_compensation(sheet.attr("STR"), ranged::weapon_rc(&st.rc));
        let recoil = ranged::recoil(rc, ctx.state.recoil, p.rounds.max(1), mode);
        let env = ranged::environment(ctx.conditions, b, vision(ch, w), ctx.state.aims > 0);
        let mut opts = ctx.opts;
        if ctx.called.is_some() {
            opts.called = false;
            opts.vitals = false;
        }
        ranged::situation(&mut pool, env, b, recoil, &ctx.state, ctx.running, ctx.sprinting, opts, shocked);
        scene_terms(&mut pool, &ctx.mods, &[Applies::Attacks, Applies::RangedAttacks]);
        if !ctx.maneuver.is_some_and(|m| m.no_mode_defense) {
            p.defense_mods.push(Term::rule(mode.label(), mode.defense(p.rounds), "SR5 p. 180"));
        }
        // A shotgun's choke (SR5 p. 180).
        if tactics::is_shotgun(&w.get("category")) {
            let sp = ctx.choke.spread(b);
            let label = format!("{} choke", ctx.choke.label());
            p.dv.push(Term::rule(label.clone(), sp.dv, "SR5 p. 180"));
            p.limit.push(Term::rule(label.clone(), sp.accuracy, "SR5 p. 180"));
            p.defense_mods.push(Term::rule(label, sp.defense, "SR5 p. 180"));
            if ctx.choke != tactics::Choke::Narrow && ctx.called.is_some() {
                p.problems.push("No called shot with a spread choke".into());
            }
        }
    }
    if ctx.opts.vitals && ctx.called.is_none() {
        p.dv.push(Term::rule("Vitals", 2, "SR5 p. 195"));
    }
    // A called shot (SR5 p. 195; Run & Gun p. 111-115).
    if let Some(c) = ctx.called {
        let sharp = names(ch).iter().any(|n| n.contains("sharpshooter"));
        pool.push(Term::rule(format!("Called shot: {}", c.label), tactics::called_modifier(c, sharp && !melee), c.cite));
        let ok = match c.scope {
            tactics::Scope::Any => true,
            tactics::Scope::Melee => melee,
            tactics::Scope::Ranged => !melee,
            tactics::Scope::Stun => !p.physical,
            tactics::Scope::Vehicle => ctx.target_vehicle,
            tactics::Scope::Person => !ctx.target_vehicle,
        };
        if !ok {
            p.problems.push(format!("{} cannot be called here", c.label));
        }
        match c.does {
            tactics::Does::Vitals => p.dv.push(Term::rule("Vitals", 2, c.cite)),
            tactics::Does::HarderKnock => p.physical = true,
            _ => {}
        }
    }
    // A combat maneuver (Run & Gun p. 119-124).
    if let Some(m) = ctx.maneuver {
        let modes = Mode::of_weapon(&w.get("mode"));
        let ok = match m.needs {
            tactics::Needs::SemiAuto => !melee && modes.contains(&Mode::SemiAuto),
            tactics::Needs::BurstFire => !melee && modes.contains(&Mode::BurstFire),
            tactics::Needs::FullAuto => !melee && modes.contains(&Mode::FullAutoSimple),
            tactics::Needs::Melee => melee,
            tactics::Needs::Unarmed => melee && st.skill == "Unarmed Combat",
        };
        if !ok {
            p.problems.push(format!("{} needs another weapon", m.label));
        }
        pool.push(Term::rule(m.label, m.dice, m.cite));
        p.dv.push(Term::rule(m.label, m.dv, m.cite));
        p.defense_mods.push(Term::rule(m.label, m.defense, m.cite));
    }
    // What hurts or hinders the attacker (a dirty trick, a wound's effect).
    for (label, dice) in ctx.state.mark_dice(ctx.turn) {
        pool.push(Term::rule(label, dice, ""));
    }
    p.pool = pool;
    p
}

/// A vehicle driven into a token (SR5 p. 203): the driver's Vehicle
/// test, −3 when running; the DV by its Body and speed.
pub fn ram(ch: &Character, sheet: &Sheet, vehicle: &str, metres: f64, running: bool, mods: &[SceneMod]) -> AttackPlan {
    let mut p = AttackPlan { melee: true, weapon_name: "Ram".into(), ..Default::default() };
    let Some(d) = drone(sheet, vehicle, Test::Vehicle, None) else {
        p.problems.push("No Vehicle test for it".into());
        return p;
    };
    let mut pool = from_parts(&d.parts);
    if running {
        pool.push(Term::rule("Running", -3, "SR5 p. 203"));
    }
    scene_terms(&mut pool, mods, &[Applies::Attacks, Applies::MeleeAttacks]);
    p.pool = pool;
    p.limit = if d.limit_parts.is_empty() { Formula::new().with(Term::base("Handling", d.limit.unwrap_or(0))) } else { from_parts(&d.limit_parts) };
    let (body, _) = body_armor(ch, sheet, vehicle);
    p.dv = Formula::new().with(Term::base(format!("Body {body} at {metres:.0} m/turn"), tactics::ram_dv(body, metres)));
    p.ap = Formula::new().with(Term::rule("Ram", tactics::CRASH_AP, "SR5 p. 203"));
    p.physical = true;
    if metres < 1.0 {
        p.problems.push("It has not moved this turn".into());
    }
    if let Some(b) = &d.blocked {
        p.problems.push(b.clone());
    }
    p
}

/// A Vehicle test of `vehicle` (a chase action, a crash avoided): its
/// pool and limit, and the threshold the terrain adds.
pub fn vehicle_test(sheet: &Sheet, vehicle: &str, handling_env: bool, terrain: u8) -> Option<(Formula, Formula, i32)> {
    let d = drone(sheet, vehicle, Test::Vehicle, None)?;
    let pool = from_parts(&d.parts);
    let label = if handling_env { "Handling" } else { "Speed" };
    let limit = if d.limit_parts.is_empty() { Formula::new().with(Term::base(label, d.limit.unwrap_or(0))) } else { from_parts(&d.limit_parts) };
    Some((pool, limit, terrain as i32))
}

/// The Reaction + Edge test of a token in a suppression zone (SR5
/// p. 180): Willpower too on Full Defense; the full Edge rating.
pub fn suppression_test(sheet: &Sheet, ctx: &DefenseCtx) -> Formula {
    let mut f = Formula::new().with(Term::base("Reaction", sheet.attr("REA"))).with(Term::base("Edge", sheet.attr("EDG")));
    if ctx.state.full_defense_turn == ctx.turn && ctx.turn > 0 {
        f.push(Term::rule("Full defense: Willpower", sheet.attr("WIL"), "SR5 p. 180"));
    }
    wounds(&mut f, sheet);
    f.push(Term::rule(format!("Defended {} times already", ctx.state.defenses), -(ctx.state.defenses as i32), "SR5 p. 180"));
    scene_terms(&mut f, &ctx.mods, &[Applies::Defense]);
    f
}

/// Breaking a hold: Unarmed Combat + Strength [Physical] against the
/// grip (SR5 p. 195).
pub fn escape(sheet: &Sheet) -> (Formula, Formula) {
    let mut f = Formula::new();
    let s = sheet.skills.iter().find(|s| s.name == "Unarmed Combat");
    match s.map(|s| s.rating).filter(|r| *r > 0) {
        Some(r) => f.push(Term::base("Unarmed Combat", r)),
        None => f.push(Term::rule("Unarmed Combat (defaulting)", -1, "SR5 p. 130")),
    }
    f.push(Term::base("Strength", sheet.attr("STR")));
    wounds(&mut f, sheet);
    (f, Formula::new().with(Term::base("Physical limit", sheet.limit_physical)))
}

/// Whether a token's character has the Sharpshooter quality.
pub fn sharpshooter(ch: &Character) -> bool {
    names(ch).iter().any(|n| n.contains("sharpshooter"))
}

/// How a defender meets an attack (SR5 p. 190-192).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    #[default]
    Normal,
    FullDefense,
    Dodge,
    Block,
    Parry,
}

impl Choice {
    pub fn key(self) -> &'static str {
        match self {
            Choice::Normal => "normal",
            Choice::FullDefense => "full",
            Choice::Dodge => "dodge",
            Choice::Block => "block",
            Choice::Parry => "parry",
        }
    }

    pub fn from_key(k: &str) -> Choice {
        [Choice::FullDefense, Choice::Dodge, Choice::Block, Choice::Parry].into_iter().find(|c| c.key() == k).unwrap_or(Choice::Normal)
    }

    pub fn label(self) -> &'static str {
        match self {
            Choice::Normal => "Defend",
            Choice::FullDefense => "Full defense",
            Choice::Dodge => "Dodge",
            Choice::Block => "Block",
            Choice::Parry => "Parry",
        }
    }

    /// What it costs from the Initiative Score (SR5 p. 167).
    pub fn initiative(self) -> i32 {
        match self {
            Choice::Normal => 0,
            Choice::FullDefense => 10,
            _ => 5,
        }
    }
}

/// What a defense needs to know besides the defender's sheet.
#[derive(Debug, Clone, Default)]
pub struct DefenseCtx {
    pub melee: bool,
    pub distance: f64,
    pub state: TokenState,
    pub turn: u32,
    pub running: bool,
    pub sprinted: bool,
    /// Targeted by a ranged attack while in melee.
    pub in_melee: bool,
    pub in_moving_vehicle: bool,
    /// Attacker's reach minus the defender's.
    pub reach: i32,
    pub mods: Vec<SceneMod>,
    /// Held in a grapple: it counts as prone (SR5 p. 195).
    pub held: bool,
}

/// The skill a defender parries with: its best melee weapon skill.
fn parry_skill(sheet: &Sheet) -> Option<(&str, i32)> {
    ["Blades", "Clubs", "Exotic Melee Weapon"].iter().filter_map(|k| sheet.skills.iter().find(|s| s.name.starts_with(k)).map(|s| (s.name.as_str(), s.rating))).max_by_key(|(_, r)| *r)
}

/// The choices a defender has, with their pools' totals: what the
/// defense card offers.
pub fn choices(melee: bool) -> Vec<Choice> {
    if melee {
        vec![Choice::Normal, Choice::Dodge, Choice::Block, Choice::Parry, Choice::FullDefense]
    } else {
        vec![Choice::Normal, Choice::FullDefense]
    }
}

/// The defense pool (and the limit a skill brings, SR5 p. 191).
pub fn defense(sheet: &Sheet, ctx: &DefenseCtx, choice: Choice, attack_mods: &Formula) -> (Formula, Option<Formula>) {
    let mut f = Formula::new().with(Term::base("Reaction", sheet.attr("REA"))).with(Term::base("Intuition", sheet.attr("INT")));
    f.push(Term::rule("TRACES", sheet.traces, biodrone::TRACES_CITE));
    wounds(&mut f, sheet);
    let full = choice == Choice::FullDefense || (ctx.state.full_defense_turn == ctx.turn && ctx.turn > 0);
    if full {
        f.push(Term::rule("Full defense: Willpower", sheet.attr("WIL"), "SR5 p. 191"));
    }
    let mut limit = None;
    let skill = |name: &str| sheet.skills.iter().find(|s| s.name == name).map_or(0, |s| s.rating);
    match choice {
        Choice::Dodge => {
            f.push(Term::rule("Dodge: Gymnastics", skill("Gymnastics"), "SR5 p. 191"));
            limit = Some(());
        }
        Choice::Block => {
            f.push(Term::rule("Block: Unarmed Combat", skill("Unarmed Combat"), "SR5 p. 192"));
            limit = Some(());
        }
        Choice::Parry => {
            let (n, r) = parry_skill(sheet).unwrap_or(("Blades", 0));
            f.push(Term::rule(format!("Parry: {n}"), r, "SR5 p. 191"));
            limit = Some(());
        }
        _ => {}
    }
    f.push(Term::rule(format!("Defended {} times already", ctx.state.defenses), -(ctx.state.defenses as i32), "SR5 p. 189"));
    let close = ctx.melee || ctx.distance <= 5.0;
    if (ctx.state.prone || ctx.held) && close {
        f.push(Term::rule("Prone", -2, "SR5 p. 189"));
    }
    if !ctx.melee {
        // A prone target 20 m away or more has good cover (SR5 p. 189).
        let cover = if ctx.state.prone && ctx.distance >= 20.0 { super::Cover::Good.max_by(ctx.state.cover) } else { ctx.state.cover };
        f.push(Term::rule(cover.label(), cover.bonus(), "SR5 p. 189"));
        if ctx.in_melee {
            f.push(Term::rule("In melee", -3, "SR5 p. 189"));
        }
    }
    if ctx.sprinted {
        f.push(Term::rule("Sprinting", 4, "SR5 p. 162"));
    } else if ctx.running {
        f.push(Term::rule("Running", 2, "SR5 p. 189"));
    }
    if ctx.in_moving_vehicle {
        f.push(Term::rule("In a moving vehicle", 3, "SR5 p. 189"));
    }
    if ctx.melee {
        f.push(Term::rule("Reach", -ctx.reach, "SR5 p. 189"));
    }
    if ctx.state.shocked_until >= ctx.turn && ctx.turn > 0 {
        f.push(Term::rule("Shocked", -1, "SR5 p. 170"));
    }
    for (label, dice) in ctx.state.mark_dice(ctx.turn).into_iter().filter(|(l, _)| !ctx.state.marks.iter().any(|m| m.next && m.label == *l)) {
        f.push(Term::rule(label, dice, ""));
    }
    f.extend(attack_mods.terms.iter().cloned());
    scene_terms(&mut f, &ctx.mods, &[Applies::Defense]);
    (f, limit.map(|_| Formula::new().with(Term::base("Physical limit", sheet.limit_physical))))
}

/// The damage resistance pool (SR5 p. 173): Body and the armor modified
/// by AP (never below 0); returns it with the modified armor.
pub fn soak(sheet: &Sheet, ap: i32, mods: &[SceneMod]) -> (Formula, i32) {
    let armor = (sheet.armor + ap).max(0);
    let mut f = Formula::new().with(Term::base("Body", sheet.attr("BOD"))).with(Term::base("Armor", sheet.armor));
    // Armor never goes below 0; a positive AP only adds to armor worn.
    let ap_term = if ap < 0 { ap.max(-sheet.armor) } else if sheet.armor > 0 { ap } else { 0 };
    f.push(Term::rule("AP", ap_term, "SR5 p. 173"));
    // Sustained spells cost dice on all tests, this one too (SR5 p. 281;
    // wounds do not).
    if sheet.sustain_modifier != 0 {
        f.push(Term::rule("Sustained spells", sheet.sustain_modifier, crate::play::sustain::CITE));
    }
    scene_terms(&mut f, mods, &[Applies::DamageResistance]);
    (f, armor)
}

/// What damage comes of an exchange (SR5 p. 173-174, 194): the boxes
/// after soaking, Physical or Stun, and knockdown.
pub fn damage(dv: i32, physical: bool, modified_armor: i32, soak_hits: u32, limit_physical: i32, gel: bool) -> super::exchange::Applied {
    let to_stun = physical && dv < modified_armor;
    let physical = physical && !to_stun;
    let boxes = (dv - soak_hits as i32).max(0);
    let limit = limit_physical - if gel { 2 } else { 0 };
    let knockdown = boxes > limit || boxes >= 10;
    let kind = if physical { "P" } else { "S" };
    let mut note = if boxes > 0 { format!("{boxes}{kind}") } else { "No damage".to_owned() };
    if to_stun && boxes > 0 {
        note.push_str(" (below armor: Stun)");
    }
    if knockdown {
        note.push_str(" \u{b7} knocked down");
    }
    super::exchange::Applied { boxes, physical, to_stun, knockdown, note }
}


// ----- vehicles and drones -----

use crate::play::rigging::{self, DronePool, Test};

/// The pool of test `test` of `vehicle` (its weapon `weapon` for an
/// attack), as the sheet has it in the vehicle's control mode.
pub fn drone<'a>(sheet: &'a Sheet, vehicle: &str, test: Test, weapon: Option<&str>) -> Option<&'a DronePool> {
    sheet.drones.iter().find(|d| d.vehicle == vehicle && d.test == test && (weapon.is_none() || d.weapon.as_ref().is_some_and(|(g, _)| Some(g.as_str()) == weapon)))
}

fn from_parts(parts: &[rigging::Part]) -> Formula {
    let mut f = Formula::new();
    for p in parts {
        f.terms.push(Term::base(p.label.clone(), p.value));
    }
    f
}

/// A vehicle's Body and Armor.
fn body_armor(ch: &Character, sheet: &Sheet, vehicle: &str) -> (i32, i32) {
    crate::play::find(&ch.doc, vehicle).map_or((0, 0), |v| {
        let s = crate::items::vehicle::stats_with(v, &sheet.vehicle_rules);
        (s.body, s.armor)
    })
}

/// An attack by a vehicle or drone with its weapon `w`: its pool in its
/// control mode (rigger, remote, autopilot with autosofts), and the
/// ranged situation. Recoil is compensated by the vehicle's Body (SR5
/// p. 176).
pub fn vehicle_attack(ch: &Character, sheet: &Sheet, vehicle: &str, w: &Element, ctx: &AttackCtx) -> AttackPlan {
    let mut p = attack(ch, sheet, w, ctx);
    let Some(d) = drone(sheet, vehicle, Test::Attack, Some(&w.get("guid"))) else {
        p.problems.push("No attack pool for this weapon".into());
        return p;
    };
    let mut pool = from_parts(&d.parts);
    // The situation from the character's attack, without the
    // character's own terms.
    let own = ["Wounds", "Specialization", "Gear & bonuses", "Recoil"];
    pool.terms.extend(p.pool.terms.iter().filter(|t| t.source != super::Source::Base && !own.contains(&t.label.as_str()) && !t.label.ends_with("(defaulting)")).cloned());
    if let (Some(mode), Some(_)) = (p.mode, p.band) {
        let st = weapon::stats(ch, sheet, w);
        let (body, _) = body_armor(ch, sheet, vehicle);
        let rc = body + ranged::weapon_rc(&st.rc);
        pool.push(Term::rule("Recoil", ranged::recoil(rc, ctx.state.recoil, p.rounds.max(1), mode), "SR5 p. 176"));
    }
    if let Some(b) = &d.blocked {
        p.problems.push(b.clone());
    }
    p.pool = pool;
    if let Some(l) = d.limit {
        p.limit = if d.limit_parts.is_empty() { Formula::new().with(Term::base("Limit", l)) } else { from_parts(&d.limit_parts) };
    }
    p
}

/// A vehicle's defense in its control mode (SR5 p. 205; Rigger 5.0).
pub fn vehicle_defense(sheet: &Sheet, vehicle: &str, ctx: &DefenseCtx, attack_mods: &Formula) -> Formula {
    let mut f = drone(sheet, vehicle, Test::Defense, None).map(|d| from_parts(&d.parts)).unwrap_or_default();
    f.push(Term::rule(format!("Defended {} times already", ctx.state.defenses), -(ctx.state.defenses as i32), "SR5 p. 189"));
    f.extend(attack_mods.terms.iter().cloned());
    scene_terms(&mut f, &ctx.mods, &[Applies::Defense]);
    f
}

/// A vehicle's damage resistance: Body + Armor modified by AP; returns
/// it with the modified armor.
pub fn vehicle_soak(ch: &Character, sheet: &Sheet, vehicle: &str, ap: i32, mods: &[SceneMod]) -> (Formula, i32) {
    let (body, armor) = body_armor(ch, sheet, vehicle);
    let mut f = match drone(sheet, vehicle, Test::Soak, None) {
        Some(d) => from_parts(&d.parts),
        None => Formula::new().with(Term::base("Body", body)).with(Term::base("Armor", armor)),
    };
    let ap_term = if ap < 0 { ap.max(-armor) } else if armor > 0 { ap } else { 0 };
    f.push(Term::rule("AP", ap_term, "SR5 p. 199"));
    scene_terms(&mut f, mods, &[Applies::DamageResistance]);
    (f, (armor + ap).max(0))
}

/// Damage to a vehicle (SR5 p. 199): no Stun (all of it Physical), and
/// nothing gets through unless the DV exceeds its modified armor.
pub fn vehicle_damage(dv: i32, modified_armor: i32, soak_hits: u32) -> super::exchange::Applied {
    if dv <= modified_armor {
        return super::exchange::Applied { boxes: 0, physical: true, note: "Stopped by its armor".into(), ..Default::default() };
    }
    let boxes = (dv - soak_hits as i32).max(0);
    let note = if boxes > 0 { format!("{boxes} boxes") } else { "No damage".into() };
    super::exchange::Applied { boxes, physical: true, note, ..Default::default() }
}

/// The biofeedback pool of a rigger jumped into a damaged vehicle:
/// Willpower + Firewall (SR5 p. 229).
pub fn feedback_pool(ch: &Character, sheet: &Sheet) -> Formula {
    from_parts(&rigging::biofeedback_pool(sheet, &rigging::rig(ch, false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_turns_to_stun_below_armor() {
        // 8P + 2 net hits = 10P against armor 12 − 1 = 11: Stun (SR5 p. 174).
        let a = damage(10, true, 11, 3, 6, false);
        assert!(!a.physical && a.to_stun);
        assert_eq!(a.boxes, 7);
        assert!(a.knockdown, "7 boxes over a Physical limit of 6");
        assert_eq!(parse_damage("10S(e)"), (10, false, "e".into()));
        assert_eq!(parse_ap("-2"), -2);
        assert_eq!(parse_ap("-"), 0);
    }
}
