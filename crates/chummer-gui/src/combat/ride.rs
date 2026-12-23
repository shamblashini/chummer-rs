//! Riggers jumped into biodrones on the battle map: whoever acts for the
//! critter rolls the rigger's skills through its body
//! ([`chummer_core::play::biodrone::ridden`]).

use std::collections::BTreeMap;

use chummer_core::calc::Sheet;
use chummer_core::character::Character;
use chummer_core::play::biodrone;
use chummer_core::play::rigging::{self, Mode};

/// A rigger jumped into a critter.
pub struct Ride {
    /// The rigger's member.
    pub rigger: String,
    pub mode: Mode,
    /// The critter's sheet with the rigger in it.
    pub sheet: Sheet,
}

/// The critters among `all` (member, character, sheet) that another of
/// them is jumped into, by member.
pub fn rides(all: &[(String, &Character, &Sheet)]) -> BTreeMap<String, Ride> {
    let mut out = BTreeMap::new();
    for (rigger, ch, sheet) in all {
        for (contact, critter) in biodrone::linked(ch) {
            if !Mode::from_key(&contact.get(rigging::MODE_FIELD)).is_some_and(Mode::jumped_in) || out.contains_key(&critter) {
                continue;
            }
            let Some((_, c, own)) = all.iter().find(|(m, _, _)| *m == critter && m != rigger) else { continue };
            let rig = rigging::rig(ch, sheet.simple_drones);
            let mode = biodrone::mode_of(contact, biodrone::implants(c), &rig);
            if mode.jumped_in() {
                out.insert(critter, Ride { rigger: rigger.clone(), mode, sheet: biodrone::ridden(sheet, &rig, own, mode) });
            }
        }
    }
    out
}
