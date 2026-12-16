//! Combat at the table: attacks, defense and damage worked out from the
//! characters' sheets, the weapons and the battle map, as editable
//! formulas ([`formula`]).

pub mod exchange;
pub mod formula;
pub mod plan;
pub mod ranged;
pub mod state;
pub mod tactics;

pub use exchange::{Exchange, Party, Stage, Step};
pub use formula::{Formula, Source, Term};
pub use state::{Conditions, Cover, Mark, TokenState};

use serde::{Deserialize, Serialize};

/// Which rolls a standing modifier of the map applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Applies {
    #[default]
    Attacks,
    RangedAttacks,
    MeleeAttacks,
    Defense,
    DamageResistance,
    Every,
}

/// A standing modifier on a battle map ("Smoke −4 to ranged attacks",
/// "Homebrew: acid rain +2 to soak"), switched on and off by the GM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SceneMod {
    pub label: String,
    pub value: i32,
    pub applies: Applies,
    pub on: bool,
}
