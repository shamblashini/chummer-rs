//! What the battle map remembers between attacks: each token's combat
//! state (aiming, cover, prone, recoil, defenses made) and the
//! conditions on the map (visibility, light, wind).

use serde::{Deserialize, Serialize};

/// Cover a token has taken (SR5 p. 189).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Cover {
    #[default]
    None,
    /// 25 to 50 % hidden: +2 to defense.
    Partial,
    /// More than 50 % hidden: +4 to defense.
    Good,
}

impl Cover {
    pub fn bonus(self) -> i32 {
        match self {
            Cover::None => 0,
            Cover::Partial => 2,
            Cover::Good => 4,
        }
    }
    /// The better of two.
    pub fn max_by(self, other: Cover) -> Cover {
        if other.bonus() > self.bonus() { other } else { self }
    }

    pub fn label(self) -> &'static str {
        match self {
            Cover::None => "No cover",
            Cover::Partial => "Partial cover",
            Cover::Good => "Good cover",
        }
    }
}

/// A token's state in a fight; changed by its owner (or the GM) with
/// its token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TokenState {
    /// Rounds fired since the last action that was not shooting
    /// (progressive recoil, SR5 p. 175).
    pub recoil: u32,
    /// Take Aim actions in a row (SR5 p. 166): +1 die each.
    pub aims: u32,
    pub prone: bool,
    pub cover: Cover,
    /// On Full Defense in this combat turn (0: not).
    pub full_defense_turn: u32,
    /// Defense tests since its own last action (−1 each after the first,
    /// SR5 p. 189).
    pub defenses: u32,
    /// Sprinted in this combat turn (0: not).
    pub sprint_turn: u32,
    /// Electricity's −1 lasts until the end of this combat turn (0: none).
    pub shocked_until: u32,
    /// Its weapon in hand ready (the last one used), a guid.
    pub ready: String,
    /// Riding in this vehicle's token (a passenger): it moves with it,
    /// has good cover in it, and fires from it.
    pub aboard: Option<crate::campaign::scene::ObjectId>,
    /// Extra metres a sprint gave in `sprint_turn`.
    pub sprint_metres: u32,
}

impl TokenState {
    /// It acted: the defenses since its last action start over.
    pub fn acted(&mut self) {
        self.defenses = 0;
    }

    /// A Simple or Complex action other than shooting: recoil and aim
    /// start over (SR5 p. 166, 175).
    pub fn other_action(&mut self) {
        self.recoil = 0;
        self.aims = 0;
        self.acted();
    }
}

/// One level of a condition (SR5 p. 173 table): 0 clear, 1 light,
/// 2 moderate, 3 heavy.
pub type Level = u8;

/// The conditions on a battle map, set by the GM (SR5 p. 173-175).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Conditions {
    /// Rain, fog, smoke: 0 clear .. 3 heavy.
    pub visibility: Level,
    /// 0 full light .. 3 total darkness.
    pub light: Level,
    /// 0 none .. 3 strong.
    pub wind: Level,
    /// Glare: 0 none .. 3 blinding.
    pub glare: Level,
}
