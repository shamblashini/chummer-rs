//! Ranged attacks (SR5 p. 173-185): range bands, the environment,
//! firing modes and recoil, and the attack's formulas.

use super::state::{Conditions, TokenState};
use super::{Formula, Term};

/// Range category (SR5 p. 185).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Band {
    Short,
    Medium,
    Long,
    Extreme,
}

impl Band {
    pub const ALL: [Band; 4] = [Band::Short, Band::Medium, Band::Long, Band::Extreme];

    /// Its row in the environment table (0 short .. 3 extreme).
    pub fn level(self) -> u8 {
        self as u8
    }

    pub fn label(self) -> &'static str {
        match self {
            Band::Short => "Short range",
            Band::Medium => "Medium range",
            Band::Long => "Long range",
            Band::Extreme => "Extreme range",
        }
    }
}

/// The band a target `distance` metres away is in, from the far ends of
/// the weapon's short, medium, long and extreme ranges (0: none). `None`
/// beyond extreme range.
pub fn band(distance: f64, ends: [f64; 4]) -> Option<Band> {
    if ends.iter().all(|e| *e <= 0.0) {
        return Some(Band::Short);
    }
    Band::ALL.into_iter().zip(ends).find(|(_, end)| *end > 0.0 && distance <= *end + 0.5).map(|(b, _)| b)
}

/// The far end of each band from Chummer's range strings ("0-5",
/// "6-15", ...).
pub fn ends(ranges: &crate::items::weapon::Ranges) -> [f64; 4] {
    let top = |s: &str| s.rsplit('-').next().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0);
    [top(&ranges.short), top(&ranges.medium), top(&ranges.long), top(&ranges.extreme)]
}

/// The dice modifier of an environment row (SR5 p. 173): 0, −1, −3, −6;
/// row 4 is "two or more at −6": −10.
pub fn row_modifier(row: u8) -> i32 {
    match row {
        0 => 0,
        1 => -1,
        2 => -3,
        3 => -6,
        _ => -10,
    }
}

/// What helps the shooter see (SR5 p. 175).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Vision {
    pub low_light: bool,
    pub thermographic: bool,
    pub flare_compensation: bool,
    pub smartlink: bool,
    pub ultrasound: bool,
    /// Image magnification, used after taking aim.
    pub magnification: bool,
}

/// The environment's one modifier (SR5 p. 173): the worst condition
/// (range among them) after the shooter's gear compensates; two or more
/// at that worst level move it one row worse. Returns the modifier and
/// what made it ("Medium range, dim light").
pub fn environment(c: Conditions, band: Band, v: Vision, aimed: bool) -> (i32, Vec<&'static str>) {
    let mut visibility = c.visibility;
    let mut light = c.light;
    let mut wind = c.wind;
    let mut glare = c.glare;
    let mut range = band.level();
    if v.low_light && (1..=2).contains(&light) {
        light = 0;
    }
    if v.thermographic {
        visibility = visibility.saturating_sub(1);
        light = light.saturating_sub(1);
    }
    if v.ultrasound {
        visibility = visibility.saturating_sub(1);
        light = 0;
    }
    if v.flare_compensation {
        glare = glare.saturating_sub(2);
    }
    if v.smartlink {
        wind = wind.saturating_sub(1);
    }
    if v.magnification && aimed {
        range = range.saturating_sub(1);
    }
    const NAMES: [[&str; 4]; 5] = [
        ["", "light rain or fog", "moderate rain or fog", "heavy rain or fog"],
        ["", "partial light", "dim light", "darkness"],
        ["", "light wind", "moderate wind", "strong wind"],
        ["", "weak glare", "moderate glare", "blinding glare"],
        ["Short range", "Medium range", "Long range", "Extreme range"],
    ];
    let rows = [visibility, light, wind, glare, range];
    let worst = *rows.iter().max().unwrap_or(&0);
    if worst == 0 {
        return (0, Vec::new());
    }
    let at: Vec<&'static str> = rows.iter().enumerate().filter(|(_, r)| **r == worst).map(|(i, r)| NAMES[i][*r as usize]).collect();
    let row = if at.len() >= 2 { worst + 1 } else { worst };
    (row_modifier(row), at)
}

/// A firing mode (SR5 p. 178-180).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    SingleShot,
    SemiAuto,
    SemiAutoBurst,
    BurstFire,
    LongBurst,
    FullAutoSimple,
    FullAutoComplex,
    Suppressive,
}

impl Mode {
    pub const ALL: [Mode; 8] = [Mode::SingleShot, Mode::SemiAuto, Mode::SemiAutoBurst, Mode::BurstFire, Mode::LongBurst, Mode::FullAutoSimple, Mode::FullAutoComplex, Mode::Suppressive];

    pub fn key(self) -> &'static str {
        match self {
            Mode::SingleShot => "SS",
            Mode::SemiAuto => "SA",
            Mode::SemiAutoBurst => "SB",
            Mode::BurstFire => "BF",
            Mode::LongBurst => "LB",
            Mode::FullAutoSimple => "FA",
            Mode::FullAutoComplex => "FAC",
            Mode::Suppressive => "SF",
        }
    }

    pub fn from_key(k: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key().eq_ignore_ascii_case(k))
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::SingleShot => "Single shot",
            Mode::SemiAuto => "Semi-auto",
            Mode::SemiAutoBurst => "Semi-auto burst",
            Mode::BurstFire => "Burst fire",
            Mode::LongBurst => "Long burst",
            Mode::FullAutoSimple => "Full auto",
            Mode::FullAutoComplex => "Full auto (complex)",
            Mode::Suppressive => "Suppressive fire",
        }
    }

    /// Rounds it fires.
    pub fn rounds(self) -> u32 {
        match self {
            Mode::SingleShot | Mode::SemiAuto => 1,
            Mode::SemiAutoBurst | Mode::BurstFire => 3,
            Mode::LongBurst | Mode::FullAutoSimple => 6,
            Mode::FullAutoComplex => 10,
            Mode::Suppressive => 20,
        }
    }

    /// The target's defense modifier (SR5 p. 180), fewer by one per round
    /// short.
    pub fn defense(self, rounds: u32) -> i32 {
        let full = match self {
            Mode::SingleShot | Mode::SemiAuto | Mode::Suppressive => 0,
            Mode::SemiAutoBurst | Mode::BurstFire => -2,
            Mode::LongBurst | Mode::FullAutoSimple => -5,
            Mode::FullAutoComplex => -9,
        };
        let short = self.rounds().saturating_sub(rounds) as i32;
        (full + short).min(0)
    }

    /// A Complex Action (else Simple).
    pub fn complex(self) -> bool {
        matches!(self, Mode::SemiAutoBurst | Mode::LongBurst | Mode::FullAutoComplex | Mode::Suppressive)
    }

    /// The modes a weapon's mode text ("SA/BF/FA") allows.
    pub fn of_weapon(modes: &str) -> Vec<Mode> {
        let m = modes.to_ascii_uppercase();
        let has = |k: &str| m.split(|c: char| !c.is_ascii_alphanumeric()).any(|p| p == k);
        let mut out = Vec::new();
        if has("SS") {
            out.push(Mode::SingleShot);
        }
        if has("SA") {
            out.extend([Mode::SemiAuto, Mode::SemiAutoBurst]);
        }
        if has("BF") {
            out.extend([Mode::BurstFire, Mode::LongBurst]);
        }
        if has("FA") {
            out.extend([Mode::FullAutoSimple, Mode::FullAutoComplex, Mode::Suppressive]);
        }
        if out.is_empty() {
            out.push(Mode::SingleShot);
        }
        out
    }

    /// The ammunition button that uses as many rounds.
    pub fn ammo(self) -> crate::play::ammo::FireMode {
        use crate::play::ammo::FireMode;
        match self.rounds() {
            1 => FireMode::SingleShot,
            3 => FireMode::ShortBurst,
            6 => FireMode::LongBurst,
            10 => FireMode::FullBurst,
            _ => FireMode::Suppressive,
        }
    }
}

/// Recoil compensation (SR5 p. 175): 1, Strength / 3 rounded up, and
/// the weapon's own.
pub fn recoil_compensation(strength: i32, weapon_rc: i32) -> i32 {
    1 + (strength.max(0) + 2) / 3 + weapon_rc
}

/// The recoil modifier of firing `rounds` with `before` fired since the
/// last other action (SR5 p. 175-176): single shots do not build up,
/// suppressive fire ignores recoil.
pub fn recoil(rc: i32, before: u32, rounds: u32, mode: Mode) -> i32 {
    let fired = match mode {
        Mode::Suppressive => return 0,
        Mode::SingleShot => rounds,
        _ => before + rounds,
    };
    (rc - fired as i32).min(0)
}

/// The first number of a weapon's RC text ("3", "3 (5)").
pub fn weapon_rc(rc: &str) -> i32 {
    let t: String = rc.trim().chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
    t.parse().unwrap_or(0)
}

/// Options the attacker can pick for one attack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// A called shot at the vitals: −4 dice, +2 DV (SR5 p. 195).
    pub vitals: bool,
    /// Another called shot (−4 dice, the GM rules the effect).
    pub called: bool,
    /// Firing blind: −6 in place of the environment (SR5 p. 178).
    pub blind: bool,
    /// The off hand (SR5 p. 187).
    pub off_hand: bool,
    /// Firing a weapon in hand from a moving vehicle (SR5 p. 183).
    pub from_moving_vehicle: bool,
    /// The attacker is in melee (SR5 p. 178).
    pub in_melee: bool,
}

impl Options {
    pub const KEYS: [&'static str; 6] = ["vitals", "called", "blind", "offhand", "vehicle", "melee"];

    pub fn keys(&self) -> Vec<String> {
        let on = [self.vitals, self.called, self.blind, self.off_hand, self.from_moving_vehicle, self.in_melee];
        Options::KEYS.iter().zip(on).filter(|(_, o)| *o).map(|(k, _)| (*k).to_owned()).collect()
    }

    pub fn from_keys(keys: &[String]) -> Options {
        let has = |k: &str| keys.iter().any(|x| x == k);
        Options { vitals: has("vitals"), called: has("called"), blind: has("blind"), off_hand: has("offhand"), from_moving_vehicle: has("vehicle"), in_melee: has("melee") }
    }
}

/// The situational modifiers of a ranged attack (SR5 p. 176-178), after
/// the base pool: the environment, recoil, aim, running and the options.
#[allow(clippy::too_many_arguments)]
pub fn situation(pool: &mut Formula, env: (i32, Vec<&'static str>), band: Band, recoil_mod: i32, st: &TokenState, running: bool, sprinting: bool, opts: Options, shocked: bool) {
    if opts.blind {
        pool.push(Term::rule("Blind fire", -6, "SR5 p. 178"));
    } else if env.0 != 0 {
        let what = env.1.join(", ");
        let label = if env.1.len() == 1 && env.1[0] == band.label() { what } else { format!("Conditions: {what}") };
        pool.push(Term::rule(label, env.0, "SR5 p. 173"));
    }
    pool.push(Term::rule("Recoil", recoil_mod, "SR5 p. 175"));
    pool.push(Term::rule(format!("Aimed \u{d7}{}", st.aims), st.aims as i32, "SR5 p. 166"));
    if running && !sprinting {
        pool.push(Term::rule("Running", -2, "SR5 p. 162"));
    }
    if opts.in_melee {
        pool.push(Term::rule("In melee", -3, "SR5 p. 178"));
    }
    if opts.vitals || opts.called {
        pool.push(Term::rule("Called shot", -4, "SR5 p. 195"));
    }
    if opts.off_hand {
        pool.push(Term::rule("Off hand", -2, "SR5 p. 187"));
    }
    if opts.from_moving_vehicle {
        pool.push(Term::rule("From a moving vehicle", -2, "SR5 p. 183"));
    }
    if shocked {
        pool.push(Term::rule("Shocked", -1, "SR5 p. 170"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worst_condition_counts_and_ties_move_it_up() {
        let c = Conditions { visibility: 1, light: 2, wind: 2, glare: 0 };
        // Light fog −1, dim −3, moderate wind −3, medium range −1: two
        // at −3 make −6 (SR5 p. 176 example).
        assert_eq!(environment(c, Band::Medium, Vision::default(), false).0, -6);
        // A smartlink takes the wind a row down: dim light alone, −3.
        assert_eq!(environment(c, Band::Medium, Vision { smartlink: true, ..Default::default() }, false).0, -3);
        assert_eq!(environment(Conditions::default(), Band::Short, Vision::default(), false).0, 0);
        assert_eq!(environment(Conditions::default(), Band::Long, Vision::default(), false).0, -3);
    }

    #[test]
    fn recoil_builds_up_except_single_shots() {
        // RC 5: a long burst (6) is −1, then a burst (3 more) −4 (SR5 p. 176).
        assert_eq!(recoil(5, 0, 6, Mode::LongBurst), -1);
        assert_eq!(recoil(5, 6, 3, Mode::BurstFire), -4);
        assert_eq!(recoil(1, 10, 1, Mode::SingleShot), 0);
        assert_eq!(recoil_compensation(4, 2), 5);
    }

    #[test]
    fn bands_and_modes() {
        let pistol = [5.0, 20.0, 40.0, 60.0];
        assert_eq!(band(3.0, pistol), Some(Band::Short));
        assert_eq!(band(21.0, pistol), Some(Band::Long));
        assert_eq!(band(61.0, pistol), None);
        assert_eq!(Mode::of_weapon("SA/BF").len(), 4);
        assert_eq!(Mode::LongBurst.defense(5), -4);
    }
}
