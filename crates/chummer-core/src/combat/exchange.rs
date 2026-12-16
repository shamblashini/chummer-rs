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
pub const KEPT: usize = 40;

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
}

impl Exchange {
    /// Attack hits minus defense hits (0 when a roll is missing).
    pub fn net(&self) -> i32 {
        self.attack_roll.hits().unwrap_or(0) as i32 - self.defense.hits().unwrap_or(0) as i32
    }

    /// The attack hit: more attack hits than defense hits.
    pub fn hit(&self) -> bool {
        self.attack_roll.hits().is_some() && self.defense.hits().is_some() && self.net() > 0
    }

    /// The damage value after net hits.
    pub fn dv_after(&self) -> i32 {
        self.dv.total() + self.net().max(0)
    }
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
    let attacker_part = |e: &Exchange| (e.attacker.clone(), e.target.clone(), e.attack.clone(), e.attack_roll.clone(), e.defense_mods.clone(), e.dv.clone(), e.ap.clone(), e.physical);
    let target_part = |e: &Exchange| (e.defense.clone(), e.soak.clone(), e.applied.clone(), e.feedback, e.feedback_roll.clone());
    if !atk && attacker_part(old) != attacker_part(new) {
        return Err(Refused::OtherSide);
    }
    if !tgt && target_part(old) != target_part(new) {
        return Err(Refused::OtherSide);
    }
    Ok(())
}
