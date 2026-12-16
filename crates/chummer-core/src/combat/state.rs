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
    /// Held in a grapple by this token, with the grip's net hits (SR5
    /// p. 195). The hold lasts while that token is `holding` this one.
    pub held: Option<(crate::campaign::scene::ObjectId, i32)>,
    /// Holding this token in a grapple.
    pub holding: Option<crate::campaign::scene::ObjectId>,
    /// On Full Offense in this combat turn (0: not): no active defenses.
    pub full_offense_turn: u32,
    /// What hurts or hinders it (a called shot's effects, a dirty trick).
    pub marks: Vec<Mark>,
}

/// A condition on a token: its label, the dice it costs (0: none, the
/// GM rules it), and how long it lasts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Mark {
    pub label: String,
    /// Dice it costs on every action (negative), or on the next only.
    pub dice: i32,
    /// Only its next action (a dirty trick).
    pub next: bool,
    /// Lasts until the end of this combat turn (0: until cleared).
    pub until: u32,
    /// Where it came from ("RG p. 113").
    pub cite: String,
}

impl Mark {
    /// Still on in combat turn `turn`.
    pub fn live(&self, turn: u32) -> bool {
        self.until == 0 || turn <= self.until
    }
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

    /// The marks that cost dice on its action now, as (label, dice);
    /// [`TokenState::used_action`] clears the one-action ones.
    pub fn mark_dice(&self, turn: u32) -> Vec<(String, i32)> {
        self.marks.iter().filter(|m| m.dice != 0 && m.live(turn)).map(|m| (m.label.clone(), m.dice)).collect()
    }

    /// It took an action: the one-action marks are spent, the ended
    /// ones go.
    pub fn used_action(&mut self, turn: u32) {
        self.marks.retain(|m| !m.next && m.live(turn));
    }

    /// The token holding this one (`me`) in a grapple, with the grip:
    /// while that token still holds it.
    pub fn held_by(&self, scene: &crate::campaign::scene::Scene, me: crate::campaign::scene::ObjectId) -> Option<(crate::campaign::scene::ObjectId, i32)> {
        let (by, grip) = self.held?;
        let holder = scene.get(by)?;
        match &holder.kind {
            crate::campaign::scene::Kind::Token { state, .. } if state.holding == Some(me) && grip > 0 => Some((by, grip)),
            _ => None,
        }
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
