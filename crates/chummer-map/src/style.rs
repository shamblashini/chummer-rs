//! The map style: dark, flat fills with the colour on edges and on the
//! few things that matter. One place for the city map, the battle map
//! generator and the battle canvas.
//!
//! Colours are sRGB `[r, g, b]`.

pub type Rgb = [u8; 3];

const fn hex(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// The page, outside the map.
pub const BG: Rgb = hex(0x05070d);
/// Battle-map ground, token fill.
pub const INK: Rgb = hex(0x0b0e16);
/// Labels, rulers.
pub const TEXT: Rgb = hex(0xd8f6ff);
/// Secondary text, grid labels, fences.
pub const DIM: Rgb = hex(0x8a97c0);
/// Friend, the grid.
pub const CYAN: Rgb = hex(0x19e3ff);
/// Hostile, strikes, cameras, lasers.
pub const RED: Rgb = hex(0xff3355);
/// Neutral, walking.
pub const GREEN: Rgb = hex(0x7dff9a);
/// Unknown, landmarks, the north arrow.
pub const GOLD: Rgb = hex(0xffd23f);
/// Explosives, sensors, arterial roads, centre lines, hazard stripes.
pub const AMBER: Rgb = hex(0xffae1a);
/// Magic: spells, wards, astral.
pub const VIOLET: Rgb = hex(0xb48bff);
/// Corp-owned places.
pub const MAGENTA: Rgb = hex(0xff5ce1);
/// Trams.
pub const TRAM: Rgb = hex(0xff2bd6);
/// Rail.
pub const RAIL: Rgb = hex(0x9aa3b5);
/// Building edges.
pub const BUILDING_EDGE: Rgb = hex(0x6ff3ff);
/// Water edges and rivers.
pub const WATER_EDGE: Rgb = hex(0x19c8ff);
/// Smoke.
pub const SMOKE: Rgb = hex(0x9aa3b5);
/// Thermal smoke, cycleways.
pub const TEAL: Rgb = hex(0x2fb8a8);
/// Tree canopy: fill, edge, inner outline.
pub const CANOPY: Rgb = hex(0x0e3320);
pub const CANOPY_EDGE: Rgb = hex(0x3ddc84);
pub const CANOPY_INNER: Rgb = hex(0x2fa866);

/// The roof ramp, low to high.
const RAMP: [Rgb; 6] = [hex(0x130b26), hex(0x2a1659), hex(0x3b2d9e), hex(0x0d8bd9), hex(0x19e3ff), hex(0xc8fbff)];

/// A roof's colour by floors: the ramp on a log scale from 1 to `top`
/// floors, at most `cap` of the way up, times `shade`.
pub fn roof(floors: f64, top: f64, cap: f64, shade: f64) -> Rgb {
    let f = floors.max(1.0);
    let t = (f.ln() / top.max(1.01).ln()).clamp(0.0, cap);
    let x = t * (RAMP.len() - 1) as f64;
    let i = (x.floor() as usize).min(RAMP.len() - 2);
    let u = x - i as f64;
    let (a, b) = (RAMP[i], RAMP[i + 1]);
    let mix = |k: usize| ((a[k] as f64 * (1.0 - u) + b[k] as f64 * u) * shade).round().clamp(0.0, 255.0) as u8;
    [mix(0), mix(1), mix(2)]
}

/// The city map's roof colour (1 to 60 floors).
pub fn city_roof(floors: f64) -> Rgb {
    roof(floors, 60.0, 1.0, 1.0)
}

/// A battle map's roof colour (1 to 40 floors, at most 72 %, darker).
pub fn battle_roof(floors: f64) -> Rgb {
    roof(floors, 40.0, 0.72, 0.55)
}

/// A place's label colour by its owner.
pub fn owner(owner: &str) -> Rgb {
    match owner {
        "corp" => MAGENTA,
        "independent" => hex(0x9fe8ff),
        "city" => GREEN,
        "landmark" => GOLD,
        _ => hex(0xc9ced6),
    }
}

/// The security codes' colours, Z (worst) to AAA.
pub const SECURITY: [Rgb; 8] = [hex(0x7a0019), hex(0xc1121f), hex(0xf15a24), hex(0xf7a400), hex(0xe8e337), hex(0x64d26b), hex(0x1fb5ff), hex(0xb48bff)];

/// The city map's area fills (and the water edge), by area class.
pub fn city_area(class: &str) -> Option<(Rgb, Option<Rgb>)> {
    Some(match class {
        "farmland" => (hex(0x0d0f0a), None),
        "forest" => (hex(0x0a1a12), None),
        "green" => (hex(0x0b1d14), None),
        "industrial" => (hex(0x1c130a), None),
        "commercial" => (hex(0x141022), None),
        "paved" => (hex(0x10141f), None),
        "water" => (hex(0x071f2e), Some(WATER_EDGE)),
        _ => return None,
    })
}

/// How the city map draws a road class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoadClass {
    /// Motorway to secondary: a dark casing with an amber core.
    Major,
    /// Tertiary, residential and the like: a casing with a grey-blue core.
    Mid,
    /// Service roads, paths, tracks: one thin line.
    Minor,
}

pub fn road_class(highway: &str) -> RoadClass {
    match highway {
        "motorway" | "trunk" | "primary" | "secondary" | "motorway_link" | "trunk_link" | "primary_link" => RoadClass::Major,
        "tertiary" | "secondary_link" | "tertiary_link" | "unclassified" | "residential" | "living_street" => RoadClass::Mid,
        _ => RoadClass::Minor,
    }
}

pub const ROAD_CASING: Rgb = hex(0x1b2236);
pub const ROAD_CORE: Rgb = hex(0x46557f);
pub const ROAD_MINOR: Rgb = hex(0x222a40);
/// Mid roads on the region overview.
pub const ROAD_REGION: Rgb = hex(0x2b3550);

/// The credit every map view shows.
pub const CREDIT: &str = "© OpenStreetMap contributors (ODbL)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roofs_climb_the_ramp() {
        assert_eq!(city_roof(1.0), RAMP[0]);
        assert_eq!(city_roof(60.0), RAMP[5]);
        let low = battle_roof(2.0);
        let high = battle_roof(30.0);
        assert!(high.iter().map(|v| *v as u32).sum::<u32>() > low.iter().map(|v| *v as u32).sum::<u32>());
        // Darkened and capped: never the brightest colour.
        assert!(battle_roof(500.0)[0] < 120);
    }
}
