//! One attack from start to finish, kept with the battle map so everyone
//! at the table sees it: who attacks whom with what, each roll's formula
//! and dice, and the damage that was applied.
//!
//! Each roll is made on the device of whoever makes it (the attacker's
//! player, the defender's, or the GM) and written into the exchange
//! with [`crate::campaign::scene::SceneCmd::PutExchange`]. Who may change
//! which part is checked by [`may_put`].

use serde::{Deserialize, Serialize};

use super::Formula;
use crate::campaign::scene::{Author, ObjectId, Scene};
use crate::dice::RollRecord;

/// Exchanges a map keeps (the oldest done ones go first).
pub const KEPT: usize = 60;

/// Someone in an exchange: a token, and what it stands for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Party {
    pub token: ObjectId,
    /// The token's label when the exchange began.
    pub name: String,
    /// The campaign member (character) it is.
    pub member: Option<String>,
    /// A vehicle or drone of that character (its guid).
    pub vehicle: Option<String>,
}

/// What the attacker does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Attack {
    pub kind: AttackKind,
    /// The weapon's guid on the attacker's sheet (or vehicle); empty
    /// for unarmed.
    pub weapon: String,
    pub weapon_name: String,
    /// Firing mode key ("SS", "SA", "BF", "LB", "FA", "FAC"), empty in
    /// melee.
    pub mode: String,
    /// Rounds the attack uses.
    pub rounds: u32,
    /// Metres between the two tokens when it began.
    pub distance: f32,
    /// Options picked for this attack (called shot, aim...), as keys.
    pub options: Vec<String>,
    /// The melee weapon's reach.
    pub reach: i32,
    /// The exchange whose attack roll this one shares (a shotgun's spread,
    /// a suppression zone's tests, a blast's victims); 0: its own.
    pub group: u64,
    /// One of `split` attacks made with one action, its pool split
    /// (SR5 p. 196); this is attack `split_at` (from 0). 0: not split.
    pub split: u32,
    pub split_at: u32,
    /// The attacker's recoil when the action began (a split attack's
    /// later rolls do not count the earlier ones twice).
    pub recoil_before: Option<u32>,
    /// The point aimed at (a grenade, a suppression zone's far end), and
    /// where it landed once rolled.
    pub at: Option<[f64; 2]>,
    /// Where the attacker stood.
    pub origin: Option<[f64; 2]>,
    /// The barrier the shot goes through, if any.
    pub barrier: Option<super::tactics::Material>,
    /// The target cannot be seen behind it: no defense test, only cover
    /// (SR5 p. 189, 197).
    pub hidden: bool,
    /// The blast of a thrown or launched grenade or rocket.
    pub blast: Option<crate::campaign::scene::Blast>,
    /// A ram's speed, metres this combat turn.
    pub speed: f32,
    /// The called shot ([`super::tactics::CALLED`]), empty: none.
    pub called: String,
    /// The combat maneuver ([`super::tactics::MANEUVERS`]), empty: none.
    pub maneuver: String,
    /// A shotgun's choke ([`super::tactics::Choke::key`]).
    pub choke: u8,
    /// A chase action's key ([`super::tactics::ChaseAction`]).
    pub chase: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AttackKind {
    #[default]
    Ranged,
    Melee,
    /// A vehicle driven into the target.
    Ram,
    /// Caught in a blast (grenade, rocket): damage resistance only.
    Blast,
    /// A grenade thrown or a rocket fired at a spot: the roll that says
    /// where it lands (the blast's victims follow).
    Throw,
    /// Suppressive fire: the zone (attacker and target the shooter), then
    /// a Reaction + Edge test for each token in it (SR5 p. 179).
    Suppress,
    /// Breaking free of a hold: Unarmed Combat + Strength against the
    /// grip (SR5 p. 195).
    Escape,
    /// A crash: the vehicle and those aboard resist its Body (SR5 p. 201).
    Crash,
    /// A chase action between two vehicles (SR5 p. 204).
    Chase,
}

impl AttackKind {
    /// It has no defense roll of its own kind (the damage or the test
    /// comes straight).
    pub fn soak_only(self) -> bool {
        matches!(self, AttackKind::Blast | AttackKind::Crash)
    }
}

/// One roll of the exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Step {
    pub pool: Formula,
    /// The limit on hits, if one applies.
    pub limit: Option<Formula>,
    /// What was chosen for it ("dodge", "full defense"), when there is a
    /// choice.
    pub choice: String,
    /// The dice, once rolled.
    pub roll: Option<RollRecord>,
}

impl Step {
    pub fn hits(&self) -> Option<u32> {
        let r = self.roll.as_ref()?;
        Some(r.outcome().hits)
    }
}

/// Where an exchange is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Stage {
    /// The attacker rolls.
    #[default]
    Attack,
    /// The defender rolls.
    Defense,
    /// The defender resists the damage.
    Soak,
    /// The rigger jumped into the vehicle hit resists the biofeedback.
    Feedback,
    /// Damage applied (or none to apply).
    Done,
    /// Called off before it was resolved.
    Cancelled,
}

impl Stage {
    pub fn open(self) -> bool {
        matches!(self, Stage::Attack | Stage::Defense | Stage::Soak | Stage::Feedback)
    }
}

/// The damage an exchange did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Applied {
    /// Boxes, after soaking.
    pub boxes: i32,
    pub physical: bool,
    /// Physical damage that became Stun (below the modified armor).
    pub to_stun: bool,
    /// Knocked down.
    pub knockdown: bool,
    /// What happened, in a line ("4P · knocked down").
    pub note: String,
}

/// One attack and what came of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Exchange {
    pub id: u64,
    pub round: u32,
    pub pass: u32,
    pub attacker: Party,
    pub target: Party,
    pub attack: Attack,
    pub attack_roll: Step,
    /// The modifiers the attack puts on the defense (wide burst, area):
    /// the defender adds them to their own pool.
    pub defense_mods: Formula,
    pub defense: Step,
    /// Damage value before net hits.
    pub dv: Formula,
    pub ap: Formula,
    /// Physical (else Stun).
    pub physical: bool,
    /// Electricity, fire, acid... ("e" for electricity), if any.
    pub element: String,
    pub soak: Step,
    pub stage: Stage,
    pub applied: Option<Applied>,
    /// Unix ms when it began.
    pub at: i64,
    /// The defense's initiative cost was taken off its encounter (the
    /// GM's app does that).
    pub init_applied: bool,
    /// What happened, line by line ("Munin spent Edge").
    pub log: Vec<String>,
    /// Biofeedback to the rigger jumped into the vehicle hit: its DV,
    /// whether Physical (hot-sim), and the resistance roll.
    pub feedback: Option<(i32, bool)>,
    pub feedback_roll: Step,
    /// Initiative the attack costs the attacker (Full Offense, Intercept).
    pub attacker_init: i32,
    /// Initiative it cost the target beyond its defense (Shake Up).
    pub target_init: i32,
    /// The GM's app applied what only the GM may (initiative, chase
    /// ranges, the targets a player cannot see).
    pub gm_done: bool,
}

impl Exchange {
    /// Attack hits minus defense hits (0 when a roll is missing).
    pub fn net(&self) -> i32 {
        self.attack_roll.hits().unwrap_or(0) as i32 - self.defense.hits().unwrap_or(0) as i32
    }

    /// The attack hit: more attack hits than defense hits (a suppression
    /// test failed: fewer hits than the zone's; a touch: a tie will do).
    pub fn hit(&self) -> bool {
        if self.attack_roll.hits().is_none() || self.defense.hits().is_none() {
            return false;
        }
        self.net() > 0 || self.net() == 0 && self.attack.maneuver == "touch"
    }

    /// The called shot, if one was made.
    pub fn called(&self) -> Option<&'static super::tactics::Called> {
        super::tactics::called(&self.attack.called)
    }

    /// The damage value the target resists: the weapon's and the net
    /// hits, as the kind of attack has it (SR5 p. 173-205): suppression,
    /// blasts, crashes and tactical rams add no net hits; a called shot
    /// at a spot is capped; a barrier between takes its share.
    pub fn dv_after(&self) -> i32 {
        let base = self.dv.total();
        let adds = match self.attack.kind {
            AttackKind::Suppress | AttackKind::Blast | AttackKind::Crash | AttackKind::Throw => false,
            AttackKind::Ram => false,
            _ => self.called().is_none_or(|c| c.does != super::tactics::Does::Location),
        };
        let mut dv = base + if adds { self.net().max(0) } else { 0 };
        if let Some(l) = self.called().and_then(|c| c.dv_limit) {
            dv = dv.min(l);
        }
        if let (Some(m), AttackKind::Ranged) = (self.attack.barrier, self.attack.kind) {
            dv = super::tactics::through_barrier(m, dv, self.ap.total(), self.attack.rounds);
        }
        dv
    }

    /// A deterministic id for the exchange that follows this one for
    /// `token` (`salt` tells several apart): every app that makes it
    /// makes the same one, so it is never made twice.
    pub fn follow_id(&self, token: ObjectId, salt: u64) -> u64 {
        follow_id(self.id, token, salt)
    }
}

/// See [`Exchange::follow_id`].
pub fn follow_id(lead: u64, token: ObjectId, salt: u64) -> u64 {
    // SplitMix64 over the three: stable across builds and machines.
    let mut x = lead ^ token.0.rotate_left(21) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (x ^ (x >> 31)) >> 11 | 1
}

/// Why a change to an exchange was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The player controls neither side.
    NotYours,
    /// The player changed a side that is not theirs.
    OtherSide,
}

/// May `who` write `new` over `old` (none: a new exchange)? The GM may
/// do anything. A player may start an exchange from a token they own,
/// and change the attacker's part of it; the target's player changes
/// the defense, the soak and the damage applied.
pub fn may_put(scene: &Scene, old: Option<&Exchange>, new: &Exchange, who: Author) -> Result<(), Refused> {
    let Author::Player(me) = who else { return Ok(()) };
    let owns = |t: ObjectId| scene.get(t).is_some_and(|o| me.owns(o));
    let (atk, tgt) = (owns(new.attacker.token), owns(new.target.token));
    let Some(old) = old else {
        return if atk { Ok(()) } else { Err(Refused::NotYours) };
    };
    if !atk && !tgt {
        return Err(Refused::NotYours);
    }
    let attacker_part = |e: &Exchange| (e.attacker.clone(), e.target.clone(), e.attack.clone(), e.attack_roll.clone(), e.defense_mods.clone(), e.dv.clone(), e.ap.clone(), e.physical, e.attacker_init);
    let target_part = |e: &Exchange| (e.defense.clone(), e.soak.clone(), e.applied.clone(), e.feedback, e.feedback_roll.clone(), e.target_init);
    if !atk && attacker_part(old) != attacker_part(new) {
        return Err(Refused::OtherSide);
    }
    if !tgt && target_part(old) != target_part(new) {
        return Err(Refused::OtherSide);
    }
    Ok(())
}
