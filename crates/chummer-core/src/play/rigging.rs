//! Rigging at the table: how each vehicle or drone is controlled, and
//! the dice pools that follows from it.

/// The vehicle fields that hold its rigging state (set with
/// `Command::SetItemText`): how it is controlled, and whether it is
/// slaved to the character's rigger command console.
pub const STATE_FIELDS: [&str; 2] = [MODE_FIELD, SLAVED_FIELD];

/// How the vehicle is controlled (`ControlMode::key`).
pub const MODE_FIELD: &str = "riggermode";
/// "True" when slaved to the character's RCC.
pub const SLAVED_FIELD: &str = "riggerslaved";
