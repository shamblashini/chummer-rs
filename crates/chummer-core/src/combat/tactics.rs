//! The rules beyond one shot at one target: barriers, called shots and
//! combat maneuvers, shotgun chokes, scatter, suppression zones, ramming
//! and chases (SR5 p. 179-205; Run & Gun p. 107-126; Rigger 5.0).
//! Each is data and small functions the planner and the battle map use.

use serde::{Deserialize, Serialize};

use super::ranged::Band;

// ----- barriers -----

/// What a barrier is made of (SR5 p. 197 table): its Structure and
/// Armor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Material {
    /// Glass.
    Fragile,
    /// Drywall, a door.
    Cheap,
    /// Furniture, ballistic glass.
    Average,
    /// A tree, hardwood, a light post.
    Heavy,
    /// A security door, armored glass.
    Reinforced,
    /// Brick, plascrete.
    #[default]
    Structural,
    /// Concrete, a metal beam.
    HeavyStructural,
    /// Reinforced concrete.
    Armored,
    /// A blast bunker.
    Hardened,
}

impl Material {
    pub const ALL: [Material; 9] = [Material::Fragile, Material::Cheap, Material::Average, Material::Heavy, Material::Reinforced, Material::Structural, Material::HeavyStructural, Material::Armored, Material::Hardened];

    /// (Structure, Armor).
    pub fn rating(self) -> (i32, i32) {
        match self {
            Material::Fragile => (1, 2),
            Material::Cheap => (2, 4),
            Material::Average => (4, 6),
            Material::Heavy => (6, 8),
            Material::Reinforced => (8, 12),
            Material::Structural => (10, 16),
            Material::HeavyStructural => (12, 20),
            Material::Armored => (14, 24),
            Material::Hardened => (16, 32),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Material::Fragile => "Fragile (glass)",
            Material::Cheap => "Cheap (drywall, door)",
            Material::Average => "Average (furniture)",
            Material::Heavy => "Heavy (tree, hardwood)",
            Material::Reinforced => "Reinforced (security door)",
            Material::Structural => "Structural (brick)",
            Material::HeavyStructural => "Heavy structural (concrete)",
            Material::Armored => "Armored (reinforced concrete)",
            Material::Hardened => "Hardened (bunker)",
        }
    }

    /// One word for the map.
    pub fn short(self) -> &'static str {
        match self {
            Material::Fragile => "Glass",
            Material::Cheap => "Drywall",
            Material::Average => "Furniture",
            Material::Heavy => "Hardwood",
            Material::Reinforced => "Security door",
            Material::Structural => "Brick",
            Material::HeavyStructural => "Concrete",
            Material::Armored => "Reinforced concrete",
            Material::Hardened => "Bunker",
        }
    }

    /// Glass lets the shooter see the target (no blind fire).
    pub fn transparent(self) -> bool {
        self == Material::Fragile
    }
}

/// The boxes a barrier takes from bullets, which also come off the DV
/// that reaches the target (SR5 p. 198): 1, 2 for 3 rounds, 3 for 6, 4
/// for 10.
pub fn barrier_boxes(rounds: u32) -> i32 {
    match rounds {
        0..=2 => 1,
        3..=5 => 2,
        6..=9 => 3,
        _ => 4,
    }
}

/// The DV a shot through `m` still has at the target (0: stopped).
/// It gets through when its DV is at least the barrier's armor
/// modified by AP (the p. 198 example), less the boxes the barrier
/// takes.
pub fn through_barrier(m: Material, dv: i32, ap: i32, rounds: u32) -> i32 {
    let armor = (m.rating().1 + ap).max(0);
    if dv < armor { 0 } else { (dv - barrier_boxes(rounds)).max(0) }
}

// ----- called shots -----

/// What a called shot may be made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Any,
    Melee,
    Ranged,
    /// A weapon that deals Stun.
    Stun,
    /// At a vehicle.
    Vehicle,
    /// At a person (not a vehicle).
    Person,
}

/// What a called shot does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// +2 DV.
    Vitals,
    /// Stun becomes Physical.
    HarderKnock,
    /// Initiative −n when it hits.
    ShakeUp(i32),
    /// No damage; −n on the target's next action.
    DirtyTrick(i32),
    /// No damage; the weapon flies (net hits − 1) m.
    BlastOutOfHands,
    /// No damage; prone when Strength + net hits beat the Physical limit.
    KnockDown,
    /// Half Stun, half Physical.
    Splitting,
    /// A spot on the body: no net hits on the DV, capped; effects.
    Location,
    /// A part of a vehicle: its effect when damaged.
    Component,
}

/// A called shot (SR5 p. 195-196; Run & Gun p. 111-115).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Called {
    pub key: &'static str,
    pub label: &'static str,
    /// Dice on the attack (in place of −4).
    pub modifier: i32,
    /// The most damage it does.
    pub dv_limit: Option<i32>,
    pub scope: Scope,
    pub does: Does,
    /// What it does to the target, as the book has it.
    pub effects: &'static [&'static str],
    pub cite: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn c(key: &'static str, label: &'static str, modifier: i32, dv_limit: Option<i32>, scope: Scope, does: Does, effects: &'static [&'static str], cite: &'static str) -> Called {
    Called { key, label, modifier, dv_limit, scope, does, effects, cite }
}

/// Every called shot, the core ones first, then the body's spots, then
/// a vehicle's parts.
pub const CALLED: &[Called] = &[
    c("vitals", "Vitals", -4, None, Scope::Person, Does::Vitals, &["+2 DV"], "SR5 p. 195"),
    c("harder", "Harder knock", -4, None, Scope::Stun, Does::HarderKnock, &["Stun damage becomes Physical"], "SR5 p. 195"),
    c("shakeup", "Shake up", -4, None, Scope::Person, Does::ShakeUp(5), &["Initiative −5 when it hits"], "SR5 p. 196"),
    c("dirty", "Dirty trick", -4, None, Scope::Person, Does::DirtyTrick(4), &["No damage; −4 on the target's next action"], "SR5 p. 195"),
    c("disarm", "Blast out of hands", -4, None, Scope::Any, Does::BlastOutOfHands, &["No damage; the weapon flies (net hits − 1) m away"], "SR5 p. 195"),
    c("knockdown", "Knock down", -4, None, Scope::Melee, Does::KnockDown, &["No damage; prone if Strength + net hits beat its Physical limit"], "SR5 p. 195"),
    c("split", "Splitting the damage", -4, None, Scope::Person, Does::Splitting, &["Half Stun, half Physical"], "SR5 p. 196"),
    // The body (Run & Gun p. 112-115): an effect per net hit after the first.
    c("ankle", "Ankle", -8, Some(1), Scope::Person, Does::Location, &["Slowed", "Winded"], "RG p. 113"),
    c("ear", "Ear", -10, Some(1), Scope::Person, Does::Location, &["Deafened", "Stunned"], "RG p. 113"),
    c("eye", "Eye", -10, Some(1), Scope::Person, Does::Location, &["Blinded", "Stunned"], "RG p. 113"),
    c("foot", "Foot", -8, Some(1), Scope::Person, Does::Location, &["Stunned", "Slowed", "Winded"], "RG p. 113"),
    c("forearm", "Forearm", -6, Some(2), Scope::Person, Does::Location, &["Broken grip", "Weak side −1"], "RG p. 113"),
    c("genitals", "Genitals", -10, Some(4), Scope::Person, Does::Location, &["Stunned", "Nauseous", "Buckled"], "RG p. 113"),
    c("gut", "Gut", -6, Some(8), Scope::Person, Does::Location, &["Stunned", "Nauseous", "Slow death"], "RG p. 114"),
    c("hand", "Hand", -8, Some(1), Scope::Person, Does::Location, &["Stunned", "Broken grip", "Weak side −1"], "RG p. 114"),
    c("hip", "Hip", -6, Some(3), Scope::Person, Does::Location, &["Knockdown", "Slowed"], "RG p. 114"),
    c("jaw", "Jaw", -8, Some(2), Scope::Person, Does::Location, &["Stunned", "Unable to speak"], "RG p. 114"),
    c("knee", "Knee", -8, Some(1), Scope::Person, Does::Location, &["Stunned", "Knockdown", "Slowed", "Winded"], "RG p. 114"),
    c("neck", "Neck", -8, Some(10), Scope::Person, Does::Location, &["Stunned", "Bleedout"], "RG p. 114"),
    c("shin", "Shin", -6, Some(2), Scope::Person, Does::Location, &["Knockdown", "Slowed", "Winded"], "RG p. 114"),
    c("shoulder", "Shoulder", -6, Some(3), Scope::Person, Does::Location, &["Stunned", "One-armed", "Weak side −2"], "RG p. 115"),
    c("sternum", "Sternum", -10, Some(10), Scope::Person, Does::Location, &["Stunned", "Fatigued", "Winded"], "RG p. 115"),
    c("thigh", "Thigh", -6, Some(3), Scope::Person, Does::Location, &["Slowed", "Winded"], "RG p. 115"),
    // A vehicle's parts (Run & Gun p. 115): when it takes damage.
    c("engine", "Engine block", -4, None, Scope::Vehicle, Does::Component, &["Disabled"], "RG p. 115"),
    c("fuel", "Fuel tank / battery", -6, None, Scope::Vehicle, Does::Component, &["Disabled", "Leaking"], "RG p. 115"),
    c("axle", "Axle", -6, Some(6), Scope::Vehicle, Does::Component, &["Speed 1"], "RG p. 115"),
    c("antenna", "Antenna", -8, Some(2), Scope::Vehicle, Does::Component, &["No wireless"], "RG p. 115"),
    c("tire", "Tire", -4, None, Scope::Vehicle, Does::Component, &["Flat tire: −2 to vehicle tests"], "SR5 p. 205"),
];

pub fn called(key: &str) -> Option<&'static Called> {
    CALLED.iter().find(|c| c.key == key)
}

/// The penalty a called shot puts on the attack: its own modifier, 2
/// smaller with the Sharpshooter quality (Run & Gun p. 127).
pub fn called_modifier(c: &Called, sharpshooter: bool) -> i32 {
    (c.modifier + if sharpshooter { 2 } else { 0 }).min(0)
}

// ----- combat maneuvers -----

/// What a maneuver needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Needs {
    /// A weapon that fires semi-automatic.
    SemiAuto,
    BurstFire,
    FullAuto,
    Melee,
    Unarmed,
}

/// A combat maneuver (SR5 p. 195; Run & Gun p. 119-124).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Maneuver {
    pub key: &'static str,
    pub label: &'static str,
    pub needs: Needs,
    /// Rounds it fires (in place of the mode's).
    pub rounds: u32,
    pub dice: i32,
    pub dv: i32,
    /// The defender adds this (Haymaker +2).
    pub defense: i32,
    /// Drops the firing mode's defense modifier.
    pub no_mode_defense: bool,
    /// Initiative it costs the attacker.
    pub initiative: i32,
    /// It does no damage (what it does is its effect).
    pub harmless: bool,
    pub tip: &'static str,
    pub cite: &'static str,
}

#[allow(clippy::too_many_arguments)]
const fn m(key: &'static str, label: &'static str, needs: Needs, rounds: u32, dice: i32, dv: i32, defense: i32, no_mode_defense: bool, initiative: i32, harmless: bool, tip: &'static str, cite: &'static str) -> Maneuver {
    Maneuver { key, label, needs, rounds, dice, dv, defense, no_mode_defense, initiative, harmless, tip, cite }
}

pub const MANEUVERS: &[Maneuver] = &[
    m("doubletap", "Double-tap", Needs::SemiAuto, 2, 0, 1, 0, true, 0, false, "2 rounds, +1 DV, no defense penalty (Complex Action)", "RG p. 120"),
    m("aimedburst", "Aimed burst", Needs::BurstFire, 3, 0, 1, 0, true, 0, false, "3 rounds, +1 DV, no defense penalty (Complex Action)", "RG p. 119"),
    m("brainblaster", "Brain blaster", Needs::FullAuto, 6, 0, 2, 0, true, 0, false, "6 rounds, +2 DV (Complex Action)", "RG p. 119"),
    m("haymaker", "Haymaker", Needs::Melee, 0, 0, 1, 2, false, 0, false, "+1 DV; the defender gets +2", "RG p. 121"),
    m("fulloffense", "Full offense", Needs::Melee, 0, 2, 0, 0, false, 5, false, "+2 dice; no Block, Dodge, Parry or Full Defense until your next action (−5 initiative)", "RG p. 121"),
    m("touch", "Touch only", Needs::Melee, 0, 2, 0, 0, false, 0, true, "+2 dice, a tie touches; no damage", "RG p. 123"),
    m("subdue", "Grapple", Needs::Unarmed, 0, 0, 0, 0, false, 0, true, "Held when Strength + net hits beat its Physical limit (SR5 p. 195)", "SR5 p. 195"),
    m("push", "Push", Needs::Unarmed, 0, 0, 0, 0, false, 0, true, "No damage: pushed out of reach", "RG p. 122"),
];

pub fn maneuver(key: &str) -> Option<&'static Maneuver> {
    MANEUVERS.iter().find(|m| m.key == key)
}

// ----- shotguns -----

/// A shotgun's choke (SR5 p. 180).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Choke {
    #[default]
    Narrow,
    Medium,
    Wide,
}

/// What a choke does at a range: DV, accuracy, the defender's dice, the
/// most targets and how far apart they may be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spread {
    pub dv: i32,
    pub accuracy: i32,
    pub defense: i32,
    pub targets: usize,
    pub metres: f64,
}

impl Choke {
    pub const ALL: [Choke; 3] = [Choke::Narrow, Choke::Medium, Choke::Wide];

    pub fn label(self) -> &'static str {
        match self {
            Choke::Narrow => "Narrow",
            Choke::Medium => "Medium",
            Choke::Wide => "Wide",
        }
    }

    pub fn key(self) -> u8 {
        self as u8
    }

    pub fn from_key(k: u8) -> Choke {
        match k {
            1 => Choke::Medium,
            2 => Choke::Wide,
            _ => Choke::Narrow,
        }
    }

    pub fn spread(self, band: Band) -> Spread {
        let b = band.level() as usize;
        let s = |dv: [i32; 4], acc: [i32; 4], def: i32, targets: [usize; 4], m: [f64; 4]| Spread { dv: dv[b], accuracy: acc[b], defense: def, targets: targets[b], metres: m[b] };
        match self {
            Choke::Narrow => Spread { dv: 0, accuracy: 0, defense: -1, targets: 1, metres: 0.0 },
            Choke::Medium => s([-1, -3, -5, -7], [0, 0, -1, -1], -3, [2, 3, 4, 6], [2.0, 4.0, 6.0, 8.0]),
            Choke::Wide => s([-3, -5, -7, -9], [0, 0, -1, -1], -5, [2, 3, 4, 6], [3.0, 6.0, 9.0, 12.0]),
        }
    }
}

/// Whether a weapon is a shotgun (its category).
pub fn is_shotgun(category: &str) -> bool {
    category.to_ascii_lowercase().contains("shotgun")
}

// ----- multiple attacks -----

/// The most attacks one action may make: half the combat skill, at
/// least 1 (SR5 p. 196).
pub fn max_attacks(skill: i32) -> usize {
    (skill / 2).max(1) as usize
}

/// Attack `k` of `n`'s share of `pool` dice, split as evenly as can be
/// (the first ones get the odd dice).
pub fn share(pool: i32, n: u32, k: u32) -> i32 {
    let n = n.max(1) as i32;
    let pool = pool.max(0);
    pool / n + i32::from((k as i32) < pool % n)
}

// ----- grenades and scatter -----

/// What throws or fires a blast, for its scatter (SR5 p. 182).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    Thrown,
    Aerodynamic,
    GrenadeLauncher,
    Missile,
    Rocket,
}

impl Launch {
    /// From the weapon's name and category.
    pub fn of(name: &str, category: &str) -> Launch {
        let n = format!("{name} {category}").to_lowercase();
        if n.contains("missile") {
            Launch::Missile
        } else if n.contains("rocket") || n.contains("launcher") && !n.contains("grenade") {
            Launch::Rocket
        } else if n.contains("launcher") {
            Launch::GrenadeLauncher
        } else if n.contains("aerodynamic") {
            Launch::Aerodynamic
        } else {
            Launch::Thrown
        }
    }

    /// Scatter dice (metres).
    pub fn dice(self) -> u32 {
        match self {
            Launch::Thrown => 1,
            Launch::Aerodynamic => 2,
            Launch::GrenadeLauncher => 3,
            Launch::Missile => 4,
            Launch::Rocket => 5,
        }
    }

    pub fn thrown(self) -> bool {
        matches!(self, Launch::Thrown | Launch::Aerodynamic)
    }
}

/// Hits that land it on the spot (SR5 p. 182).
pub const ON_THE_SPOT: u32 = 3;

/// The scatter's direction from 2D6 (`sum`), off the line of fire, in
/// radians: 7 straight on, 2 and 12 straight back, the others fanned
/// out 36° apart (SR5 p. 182 diagram).
pub fn scatter_angle(sum: u32) -> f64 {
    let k = sum as i32 - 7;
    if k.abs() >= 5 { std::f64::consts::PI } else { (k as f64 * 36.0).to_radians() }
}

/// Where it lands: aimed at `at` from `from`, scattered `metres` in
/// direction `angle` off the line of fire.
pub fn scattered(from: [f64; 2], at: [f64; 2], angle: f64, metres: f64) -> [f64; 2] {
    let (dx, dy) = (at[0] - from[0], at[1] - from[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-9);
    let (ux, uy) = (dx / len, dy / len);
    let (c, s) = (angle.cos(), angle.sin());
    let (rx, ry) = (ux * c - uy * s, ux * s + uy * c);
    [at[0] + rx * metres, at[1] + ry * metres]
}

// ----- suppressive fire -----

/// The zone's width at its far end (SR5 p. 179).
pub const SUPPRESSION_WIDTH: f64 = 10.0;

/// Whether `p` is in a suppression zone: the triangle from `from` out to
/// `to`, `width` wide at its far end (and a metre beside it).
pub fn in_zone(from: [f64; 2], to: [f64; 2], width: f64, p: [f64; 2]) -> bool {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-6 {
        return false;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (p[0] - from[0], p[1] - from[1]);
    let along = px * ux + py * uy;
    let across = (px * -uy + py * ux).abs();
    along >= 0.0 && along <= len + 1.0 && across <= width / 2.0 * (along / len).min(1.0) + 1.0
}

// ----- ramming and crashes -----

/// A ram's DV by the rammer's Body and speed in metres a combat turn
/// (SR5 p. 203).
pub fn ram_dv(body: i32, metres: f64) -> i32 {
    match metres {
        m if m <= 10.0 => (body + 1) / 2,
        m if m <= 50.0 => body,
        m if m <= 200.0 => body * 2,
        m if m <= 300.0 => body * 3,
        m if m <= 500.0 => body * 5,
        _ => body * 10,
    }
}

/// AP of a crash or a ram against a person (SR5 p. 202-203).
pub const CRASH_AP: i32 = -6;

// ----- chases -----

/// A chase (SR5 p. 203-205): the environment, the terrain, and how far
/// each pursuer is from what it chases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Chase {
    pub on: bool,
    /// A Handling environment (twisting streets), else a Speed one.
    pub handling: bool,
    /// The terrain's threshold modifier (SR5 p. 201; Rigger 5.0 p. 173):
    /// 0 open .. 6 impossible.
    pub terrain: u8,
    pub legs: Vec<Leg>,
}

/// One pursuer and what it chases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Leg {
    pub pursuer: crate::campaign::scene::ObjectId,
    pub target: crate::campaign::scene::ObjectId,
    /// 0 short .. 3 extreme; 4 got away.
    pub range: u8,
}

/// The terrains (SR5 p. 201, Rigger 5.0 p. 173) with their threshold
/// modifiers.
pub const TERRAIN: [(&str, u8); 6] = [("Open", 0), ("Light", 1), ("Restricted", 2), ("Obstructed", 3), ("Tight", 4), ("Impossible", 6)];

/// A chase's range bands in metres, by environment (SR5 p. 204).
pub fn chase_metres(handling: bool, range: u8) -> f64 {
    let speed = [10.0, 50.0, 150.0, 300.0];
    let hand = [5.0, 20.0, 80.0, 150.0];
    let r = range.min(3) as usize;
    if handling { hand[r] } else { speed[r] }
}

pub fn range_label(range: u8) -> &'static str {
    match range {
        0 => "Short",
        1 => "Medium",
        2 => "Long",
        3 => "Extreme",
        _ => "Got away",
    }
}

/// A chase action (SR5 p. 204).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChaseAction {
    /// Close in (pursuer) or pull away (the one chased): hits over the
    /// terrain move the range, up to Acceleration.
    CatchUp,
    BreakAway,
    /// At short range: opposed; the loser tests or crashes.
    CutOff,
    /// At short range: opposed; Body + net hits.
    Ram,
    /// A risky move: pursuers must match it or fall back.
    Stunt,
}

impl ChaseAction {
    pub const ALL: [ChaseAction; 5] = [ChaseAction::CatchUp, ChaseAction::BreakAway, ChaseAction::CutOff, ChaseAction::Ram, ChaseAction::Stunt];

    pub fn key(self) -> &'static str {
        match self {
            ChaseAction::CatchUp => "catchup",
            ChaseAction::BreakAway => "breakaway",
            ChaseAction::CutOff => "cutoff",
            ChaseAction::Ram => "ram",
            ChaseAction::Stunt => "stunt",
        }
    }

    pub fn from_key(k: &str) -> Option<ChaseAction> {
        ChaseAction::ALL.into_iter().find(|a| a.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            ChaseAction::CatchUp => "Catch up",
            ChaseAction::BreakAway => "Break away",
            ChaseAction::CutOff => "Cut off",
            ChaseAction::Ram => "Ram",
            ChaseAction::Stunt => "Stunt",
        }
    }

    /// Opposed by the other driver.
    pub fn opposed(self) -> bool {
        matches!(self, ChaseAction::CutOff | ChaseAction::Ram)
    }

    /// Only at short range.
    pub fn close(self) -> bool {
        self.opposed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barriers_stop_or_let_through() {
        // Brick (armor 16): a 12P shot with AP −4 meets armor 12 and gets
        // through (the p. 198 example), less 1 box.
        assert_eq!(through_barrier(Material::Structural, 12, -4, 1), 11);
        assert_eq!(through_barrier(Material::Structural, 11, -4, 1), 0);
        assert_eq!(barrier_boxes(6), 3);
    }

    #[test]
    fn split_pools_and_scatter() {
        assert_eq!((0..3).map(|k| share(11, 3, k)).collect::<Vec<_>>(), vec![4, 4, 3]);
        assert_eq!(max_attacks(5), 2);
        assert_eq!(max_attacks(1), 1);
        assert!((scatter_angle(7)).abs() < 1e-9);
        assert!((scatter_angle(2) - std::f64::consts::PI).abs() < 1e-9);
        let p = scattered([0.0, 0.0], [10.0, 0.0], 0.0, 3.0);
        assert!((p[0] - 13.0).abs() < 1e-9 && p[1].abs() < 1e-9);
    }

    #[test]
    fn zones_rams_and_chokes() {
        assert!(in_zone([0.0, 0.0], [20.0, 0.0], 10.0, [19.0, 4.5]));
        assert!(!in_zone([0.0, 0.0], [20.0, 0.0], 10.0, [5.0, 4.5]));
        assert!(!in_zone([0.0, 0.0], [20.0, 0.0], 10.0, [-3.0, 0.0]));
        assert_eq!(ram_dv(10, 30.0), 10);
        assert_eq!(ram_dv(10, 5.0), 5);
        assert_eq!(Choke::Wide.spread(Band::Medium).targets, 3);
        assert_eq!(Launch::of("Grenade: Fragmentation", "Gear"), Launch::Thrown);
        assert_eq!(Launch::of("Ares Antioch-2", "Grenade Launchers"), Launch::GrenadeLauncher);
    }
}
