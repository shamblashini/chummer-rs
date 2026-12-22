//! A rigger's drones and the racks that carry them (R5 p. 160): each
//! drone rack (a vehicle mod) carries one drone up to its size; a landing
//! rack takes its drone back by itself, a standard one by hand.
//!
//! The drones stay top-level vehicles. A drone's `<dock>` names the rack
//! mod it sits in, or a vehicle (in it, no rack: no size check); none or
//! one that is gone: at home. `<deployed>` marks a drone out in the field
//! when no battle map shows it (on a map its token does). Drones in a
//! vehicle add nothing to its cargo or weight (docs/deviations.md).

use crate::character::Character;
use crate::xml::Element;

use super::edit;
use super::vehicle;

/// Drone and rack sizes, smallest first.
pub const SIZES: [&str; 5] = ["Micro", "Mini", "Small", "Medium", "Large"];

/// A drone's size (its category "Drones: Small"): an index in [`SIZES`];
/// `None` for one no rack takes (Anthro, Huge, Missile) or no drone.
pub fn drone_size(v: &Element) -> Option<usize> {
    let cat = v.get("category");
    let s = cat.strip_prefix("Drones:")?.trim();
    SIZES.iter().position(|x| *x == s)
}

/// One drone rack of a vehicle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rack {
    /// The rack mod's guid.
    pub guid: String,
    /// Its size, an index in [`SIZES`].
    pub size: usize,
    /// A landing rack (takes its drone back by itself).
    pub landing: bool,
    /// The drone in it: (guid, name).
    pub drone: Option<(String, String)>,
    /// That drone is out.
    pub out: bool,
}

/// A rack mod's (size, landing) from its name ("Landing Drone Rack
/// (Medium)", "Interchangeable Bed: Standard Drone Rack (Small)").
pub fn rack_kind(m: &Element) -> Option<(usize, bool)> {
    if m.name != "mod" {
        return None;
    }
    let n = m.get("name");
    if !n.contains("Drone Rack") {
        return None;
    }
    let size = n.rsplit_once('(').and_then(|(_, s)| s.strip_suffix(')')).and_then(|s| SIZES.iter().position(|x| *x == s.trim()))?;
    Some((size, n.contains("Landing")))
}

/// The drones of the character (top-level vehicles that are drones).
pub fn drones(ch: &Character) -> Vec<&Element> {
    ch.items("vehicles", "vehicle").into_iter().filter(|v| vehicle::is_drone(v)).collect()
}

fn name_of(v: &Element) -> String {
    let c = v.get("vehiclename");
    if c.is_empty() { v.get("name") } else { c }
}

/// The racks of vehicle `guid`, with what is in each.
pub fn racks(ch: &Character, guid: &str) -> Vec<Rack> {
    let Some(v) = edit::find(ch, guid).filter(|v| v.name == "vehicle") else { return Vec::new() };
    let all = drones(ch);
    v.child("mods")
        .into_iter()
        .flat_map(|m| m.children_named("mod"))
        .filter_map(|m| {
            let (size, landing) = rack_kind(m)?;
            let g = m.get("guid");
            let d = all.iter().find(|d| d.get("dock").eq_ignore_ascii_case(&g));
            Some(Rack { guid: g, size, landing, drone: d.map(|d| (d.get("guid"), name_of(d))), out: d.is_some_and(|d| d.get_bool("deployed").unwrap_or(false)) })
        })
        .collect()
}

/// Where drone `guid` is: the vehicle (guid, name) and its rack's guid
/// (`None` when it rides with no rack). `None`: at home.
pub fn dock_of(ch: &Character, guid: &str) -> Option<(String, String, Option<String>)> {
    let d = edit::find(ch, guid)?;
    let dock = d.get("dock");
    if dock.is_empty() {
        return None;
    }
    for v in ch.items("vehicles", "vehicle") {
        let vg = v.get("guid");
        if vg.eq_ignore_ascii_case(guid) {
            continue;
        }
        if vg.eq_ignore_ascii_case(&dock) {
            return Some((vg, name_of(v), None));
        }
        if v.child("mods").is_some_and(|m| m.children_named("mod").any(|m| m.get_eq_ignore_case("guid", &dock) && rack_kind(m).is_some())) {
            return Some((vg, name_of(v), Some(dock)));
        }
    }
    None
}

/// Whether drone `drone` can go to `dock` (a rack mod or a vehicle).
pub fn check(ch: &Character, drone: &str, dock: &str) -> Result<(), String> {
    let d = edit::find(ch, drone).filter(|d| d.name == "vehicle" && vehicle::is_drone(d)).ok_or("only a drone docks")?;
    for v in ch.items("vehicles", "vehicle") {
        let vg = v.get("guid");
        if vg.eq_ignore_ascii_case(dock) {
            return if vg.eq_ignore_ascii_case(drone) { Err("a drone can't ride in itself".into()) } else { Ok(()) };
        }
        if let Some(r) = racks(ch, &vg).into_iter().find(|r| r.guid.eq_ignore_ascii_case(dock)) {
            if vg.eq_ignore_ascii_case(drone) {
                return Err("a drone can't ride in its own rack".into());
            }
            if r.drone.as_ref().is_some_and(|(g, _)| !g.eq_ignore_ascii_case(drone)) {
                return Err("That rack holds another drone".into());
            }
            return match drone_size(d) {
                Some(s) if s <= r.size => Ok(()),
                _ => Err(format!("{} rack: takes drones up to {}", SIZES[r.size], SIZES[r.size])),
            };
        }
    }
    Err("no such rack or vehicle".into())
}

/// The first free rack of vehicle `vehicle` that drone `drone` fits.
pub fn first_free_rack(ch: &Character, vehicle: &str, drone: &str) -> Option<String> {
    racks(ch, vehicle).into_iter().find(|r| r.drone.is_none() && check(ch, drone, &r.guid).is_ok()).map(|r| r.guid)
}

/// `DockDrone`: put drone `drone` in rack or vehicle `dock`, or home
/// (`None`, which also brings it back in).
pub fn set_dock(ch: &mut Character, drone: &str, dock: Option<&str>) -> Result<bool, String> {
    if let Some(d) = dock {
        check(ch, drone, d)?;
    }
    let e = super::find_by_guid_mut(&mut ch.doc, drone).ok_or("no such drone")?;
    let now = e.get("dock");
    let want = dock.unwrap_or("");
    if now.eq_ignore_ascii_case(want) {
        return Ok(false);
    }
    e.remove_children("dock");
    if !want.is_empty() {
        e.push(Element::with_text("dock", want));
    } else {
        e.remove_children("deployed");
    }
    ch.dirty = true;
    Ok(true)
}

/// `SetDroneDeployed`: a drone out in the field, or back.
pub fn set_deployed(ch: &mut Character, drone: &str, out: bool) -> Result<bool, String> {
    let e = edit::find(ch, drone).filter(|d| d.name == "vehicle" && vehicle::is_drone(d)).ok_or("only a drone deploys")?;
    if e.get_bool("deployed").unwrap_or(false) == out {
        return Ok(false);
    }
    let e = super::find_by_guid_mut(&mut ch.doc, drone).ok_or("no such drone")?;
    e.remove_children("deployed");
    if out {
        e.push(Element::with_text("deployed", "True"));
    }
    ch.dirty = true;
    Ok(true)
}
