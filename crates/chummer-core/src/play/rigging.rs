//! Rigging at the table: how each vehicle or drone is controlled, and
//! the dice pools that follow from it (SR5 p. 183, 199-205, 264-270).
//!
//! Each vehicle keeps its control mode and whether it is slaved to the
//! character's rigger command console in two fields of its own element
//! (set with `Command::SetItemText`, so the GM and the server see them).
//! [`pools`] works out every test a vehicle can be asked for in that
//! mode, with a breakdown of where each die and each point of limit
//! comes from; [`crate::calc::Sheet::drones`] holds them for the roll
//! requests.
//!
//! Where the books disagree (hot-sim gives +1 die to vehicle actions on
//! p. 266 and +2 to Matrix actions on p. 230), the pool takes the later,
//! more specific rule (p. 266: +1) and says so in its notes.

use crate::calc::Sheet;
use crate::character::Character;
use crate::items::vehicle;
use crate::xml::Element;

/// The vehicle fields that hold its rigging state (set with
/// `Command::SetItemText`): how it is controlled, whether it is slaved
/// to the character's rigger command console, and the pilot skill used
/// for it when the guess from its category is wrong.
pub const STATE_FIELDS: [&str; 3] = [MODE_FIELD, SLAVED_FIELD, SKILL_FIELD];

/// How the vehicle is controlled ([`Mode::key`]).
pub const MODE_FIELD: &str = "riggermode";
/// "True" when slaved to the character's RCC.
pub const SLAVED_FIELD: &str = "riggerslaved";
/// The pilot skill the character uses for it ("Pilot Aircraft").
pub const SKILL_FIELD: &str = "riggerskill";
/// The character field that picks the simplified rules ("simple").
pub const RULES_FIELD: &str = "riggerrules";

/// The vehicle skills (SR5 p. 146).
pub const PILOT_SKILLS: [&str; 5] = ["Pilot Ground Craft", "Pilot Aircraft", "Pilot Watercraft", "Pilot Walker", "Pilot Exotic Vehicle"];

/// How a vehicle is controlled (SR5 p. 265), from the lowest priority
/// to the highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Its own Pilot program and autosofts.
    Autopilot,
    /// Physical controls (a driver in the seat).
    Manual,
    /// The Control Device action through a commlink or RCC, in AR.
    Remote,
    /// Jumped in with a control rig, cold-sim VR.
    Cold,
    /// Jumped in with a control rig, hot-sim VR.
    Hot,
}

impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Autopilot, Mode::Manual, Mode::Remote, Mode::Cold, Mode::Hot];

    pub fn key(self) -> &'static str {
        match self {
            Mode::Autopilot => "auto",
            Mode::Manual => "manual",
            Mode::Remote => "remote",
            Mode::Cold => "cold",
            Mode::Hot => "hot",
        }
    }

    pub fn from_key(k: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.key() == k)
    }

    /// English label (goes through `lang.tr`).
    pub fn label(self) -> &'static str {
        match self {
            Mode::Autopilot => "Autopilot",
            Mode::Manual => "Manual",
            Mode::Remote => "Remote",
            Mode::Cold => "Jumped in (cold)",
            Mode::Hot => "Jumped in (hot)",
        }
    }

    /// Short label for a segmented switch.
    pub fn short(self) -> &'static str {
        match self {
            Mode::Autopilot => "Auto",
            Mode::Manual => "Manual",
            Mode::Remote => "Remote",
            Mode::Cold => "Cold",
            Mode::Hot => "Hot",
        }
    }

    pub fn jumped_in(self) -> bool {
        matches!(self, Mode::Cold | Mode::Hot)
    }

    /// The character rolls (else the vehicle's Pilot does).
    pub fn rigger_rolls(self) -> bool {
        self != Mode::Autopilot
    }
}

/// The vehicle's control mode: the saved one, else Autopilot for a
/// drone and Manual for other vehicles.
pub fn mode_of(v: &Element) -> Mode {
    Mode::from_key(&v.get(MODE_FIELD)).unwrap_or(if vehicle::is_drone(v) { Mode::Autopilot } else { Mode::Manual })
}

/// Whether the vehicle is slaved to the character's RCC: as saved, else
/// a drone is and another vehicle is not.
pub fn slaved(v: &Element) -> bool {
    match v.get(SLAVED_FIELD).to_lowercase().as_str() {
        "true" => true,
        "false" => false,
        _ => vehicle::is_drone(v),
    }
}

/// The pilot skill for the vehicle: the one saved for it, else a guess
/// from its category and name (aircraft, boats, walkers, ground craft).
pub fn skill_of(v: &Element) -> &'static str {
    let saved = v.get(SKILL_FIELD);
    if let Some(s) = PILOT_SKILLS.iter().find(|s| s.eq_ignore_ascii_case(&saved)) {
        return s;
    }
    let cat = v.get("category").to_lowercase();
    let name = v.get("name").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| cat.contains(w) || name.contains(w));
    if has(&["rotorcraft", "fixed-wing", "vtol", "ltav", "aircraft", "roto", "fly", "wing", "copter", "kite", "hawk", "eagle", "dragonfly", "condor", "blimp", "zeppelin", "plane", "jet", "hover"]) && !name.contains("hovercraft") {
        return "Pilot Aircraft";
    }
    if has(&["boat", "submarine", "ship", "yacht", "watercraft", "hovercraft", "sub ", "seadragon", "jet ski", "jetski"]) {
        return "Pilot Watercraft";
    }
    if cat.contains("anthro") || has(&["walker", "spider", "crab", "legs"]) || v.child("mods").is_some_and(|m| m.children_named("mod").any(|x| x.get("name").contains("Drone Leg"))) {
        return "Pilot Walker";
    }
    "Pilot Ground Craft"
}

/// Autosoft kinds (SR5 p. 269).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Soft {
    Clearsight,
    ElectronicWarfare,
    Evasion,
    Maneuvering,
    Stealth,
    Targeting,
    /// [Weapon] Melee: a drone's melee weapon (Rigger 5.0).
    Melee,
}

impl Soft {
    pub fn label(self) -> &'static str {
        match self {
            Soft::Clearsight => "Clearsight",
            Soft::ElectronicWarfare => "Electronic Warfare",
            Soft::Evasion => "Evasion",
            Soft::Maneuvering => "Maneuvering",
            Soft::Stealth => "Stealth",
            Soft::Targeting => "Targeting",
            Soft::Melee => "Melee",
        }
    }

    /// A model ([Model]) or weapon ([Weapon]) autosoft works for one
    /// model or weapon only.
    pub fn for_one(self) -> bool {
        matches!(self, Soft::Evasion | Soft::Maneuvering | Soft::Stealth | Soft::Targeting | Soft::Melee)
    }

    fn of_name(name: &str) -> Option<Soft> {
        let n = name.to_lowercase();
        if !n.contains("autosoft") {
            return None;
        }
        [Soft::Clearsight, Soft::ElectronicWarfare, Soft::Evasion, Soft::Maneuvering, Soft::Stealth, Soft::Targeting, Soft::Melee].into_iter().find(|s| n.contains(&s.label().to_lowercase()))
    }
}

/// An autosoft a vehicle can run.
#[derive(Debug, Clone, PartialEq)]
pub struct Autosoft {
    pub kind: Soft,
    pub rating: i32,
    /// The model or weapon it is for (its `extra`), empty for the others.
    pub target: String,
    /// Run by the RCC (shared with slaved drones).
    pub shared: bool,
}

fn autosofts_under(e: &Element, shared: bool, out: &mut Vec<Autosoft>) {
    // A vehicle's gear is under <gears>; a gear's plugins under <children>.
    for g in ["gears", "children"].into_iter().filter_map(|c| e.child(c)).flat_map(|g| g.children_named("gear")) {
        if let Some(kind) = Soft::of_name(&g.get("name")) {
            out.push(Autosoft { kind, rating: g.get_i32("rating").unwrap_or(0).max(0), target: g.get("extra"), shared });
        }
        autosofts_under(g, shared, out);
    }
}

/// The autosofts installed in a vehicle (not the RCC's).
pub fn autosofts_in(v: &Element) -> Vec<Autosoft> {
    let mut out = Vec::new();
    autosofts_under(v, false, &mut out);
    out
}

/// The character's rigger command console.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rcc {
    pub guid: String,
    pub name: String,
    pub device_rating: i32,
    pub data_processing: i32,
    pub firewall: i32,
    /// The autosofts running on it, shared with slaved drones.
    pub autosofts: Vec<Autosoft>,
}

impl Rcc {
    /// How many drones it can have slaved (SR5 p. 267).
    pub fn max_slaved(&self) -> i32 {
        self.device_rating * 3
    }
}

/// What the character rigs with.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rig {
    /// The control rig's rating, 0 without one.
    pub control_rig: i32,
    pub rcc: Option<Rcc>,
    /// The commlink's (or RCC's) Firewall, for biofeedback.
    pub firewall: i32,
    /// The simplified rules: an autosoft works for any model or weapon,
    /// and a drone without one rolls Pilot alone (−1, defaulting).
    pub simple: bool,
}

pub(super) fn walk<'a>(e: &'a Element, f: &mut dyn FnMut(&'a Element)) {
    for c in e.elements() {
        f(c);
        walk(c, f);
    }
}

/// The character's control rig, RCC and Firewall.
/// `simple`: the house rule's simplified drone rules (`Rules::simple_drones`).
pub fn rig(ch: &Character, simple: bool) -> Rig {
    let mut r = Rig { simple, ..Default::default() };
    if let Some(cy) = ch.doc.child("cyberwares") {
        walk(cy, &mut |e| {
            // The rig itself (not a Control Rig Booster).
            let n = e.get("name");
            if e.name == "cyberware" && (n == "Control Rig" || n.starts_with("Control Rig (") || n.starts_with("Vehicle Control Rig")) {
                r.control_rig = r.control_rig.max(e.get_i32("rating").unwrap_or(1).max(1));
            }
        });
    }
    // The RCC: the active device when it is one, else the best one owned.
    let mut best: Option<&Element> = None;
    if let Some(gs) = ch.doc.child("gears") {
        walk(gs, &mut |e| {
            if e.name == "gear" && e.get("category") == "Rigger Command Consoles" {
                let active = e.get("active").eq_ignore_ascii_case("true");
                let better = best.is_none_or(|b| active || (!b.get("active").eq_ignore_ascii_case("true") && e.get_i32("devicerating").unwrap_or(0) > b.get_i32("devicerating").unwrap_or(0)));
                if better {
                    best = Some(e);
                }
            }
        });
    }
    if let Some(e) = best {
        let mut autosofts = Vec::new();
        autosofts_under(e, true, &mut autosofts);
        let rcc = Rcc {
            guid: e.get("guid"),
            name: e.get("name"),
            device_rating: e.get_i32("devicerating").unwrap_or(0),
            data_processing: e.get_i32("dataprocessing").unwrap_or(0),
            firewall: e.get_i32("firewall").unwrap_or(0),
            autosofts,
        };
        r.firewall = rcc.firewall;
        r.rcc = Some(rcc);
    } else if let Some(fw) = ch.doc.child("gears").and_then(|gs| {
        let mut fw = None;
        walk(gs, &mut |e| {
            if e.name == "gear" && e.get("active").eq_ignore_ascii_case("true") {
                fw = e.get_i32("firewall");
            }
        });
        fw
    }) {
        r.firewall = fw;
    }
    r
}

/// The tests a vehicle can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Test {
    /// A Vehicle Test: maneuvering, chases, stunts (SR5 p. 199).
    Vehicle,
    /// Firing one of its weapons (SR5 p. 183).
    Attack,
    /// A Sensor Test: spotting, locking on (SR5 p. 184, 270).
    Sensor,
    /// Sneaking past sensors (SR5 p. 270).
    Stealth,
    /// Defending against an attack (SR5 p. 205, Sensor Defense p. 184).
    Defense,
    /// Resisting damage: Body + Armor (SR5 p. 199).
    Soak,
    /// Initiative (SR5 p. 266, 270).
    Initiative,
    /// A biodrone's own skill (Perception, Running).
    Skill,
}

impl Test {
    pub fn key(self) -> &'static str {
        match self {
            Test::Vehicle => "vehicle",
            Test::Attack => "attack",
            Test::Sensor => "sensor",
            Test::Stealth => "stealth",
            Test::Defense => "defense",
            Test::Soak => "soak",
            Test::Initiative => "init",
            Test::Skill => "skill",
        }
    }

    /// For a tile.
    pub fn short(self) -> &'static str {
        match self {
            Test::Vehicle => "Maneuver",
            Test::Soak => "Soak",
            t => t.label(),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Test::Vehicle => "Vehicle test",
            Test::Attack => "Attack",
            Test::Sensor => "Sensor",
            Test::Stealth => "Stealth",
            Test::Defense => "Defense",
            Test::Soak => "Damage resistance",
            Test::Initiative => "Initiative",
            Test::Skill => "Skill",
        }
    }
}

/// One term of a pool or limit: "Pilot 3", "Control rig +2".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub label: String,
    pub value: i32,
}

pub(super) fn part(label: impl Into<String>, value: i32) -> Part {
    Part { label: label.into(), value }
}

/// One test of one vehicle, in its current control mode.
#[derive(Debug, Clone, PartialEq)]
pub struct DronePool {
    /// `drone:<vehicle guid>:<test>[:<weapon guid>]`.
    pub key: String,
    pub vehicle: String,
    pub vehicle_name: String,
    pub test: Test,
    /// The weapon fired (attacks).
    pub weapon: Option<(String, String)>,
    pub mode: Mode,
    /// "Steel Lynx · Attack (Ares Alpha)".
    pub label: String,
    /// Its name on a tile ("Maneuver", a biodrone's "Sneaking").
    pub title: String,
    pub dice: i32,
    pub parts: Vec<Part>,
    pub limit: Option<i32>,
    pub limit_parts: Vec<Part>,
    /// Initiative: the dice (the score is `dice`).
    pub init_dice: i32,
    /// Rules notes shown with the roll (a threshold reduction, a choice
    /// left to the GM).
    pub notes: Vec<String>,
    /// Why it cannot be rolled as it stands ("No Targeting autosoft for
    /// the Ares Alpha"); the pool is still given.
    pub blocked: Option<String>,
}

pub(super) fn sum(parts: &[Part]) -> i32 {
    parts.iter().map(|p| p.value).sum()
}

/// The skill's dice with `attribute` in place of its own: rating and
/// modifiers, or −1 defaulting (0 when it cannot default).
fn skill_dice(sheet: &Sheet, skill: &str) -> (i32, String) {
    match sheet.skills.iter().find(|s| s.name.eq_ignore_ascii_case(skill) && !s.disabled) {
        // The sheet's pool has wounds and sustained spells in; the pools
        // add them once.
        Some(s) if s.rating > 0 => (s.pool - sheet.attr(&s.attribute) - sheet.dice_modifier(), skill.to_owned()),
        Some(s) if s.default => (-1, format!("{skill} (defaulting)")),
        _ => (0, format!("{skill} (untrained)")),
    }
}

/// The best autosoft of `kind` the vehicle can run for `target` (its
/// model, or the weapon's name): its own first; the RCC's when it is
/// slaved and runs none of its own (SR5 p. 267).
fn best_soft(own: &[Autosoft], rig: &Rig, slaved: bool, kind: Soft, target: &str) -> Option<Autosoft> {
    let fits = |a: &&Autosoft| a.kind == kind && (rig.simple || !kind.for_one() || a.target.is_empty() || a.target.eq_ignore_ascii_case(target) || target.to_lowercase().starts_with(&a.target.to_lowercase()));
    let mine = own.iter().filter(fits).max_by_key(|a| a.rating);
    if mine.is_some() || !own.is_empty() {
        return mine.cloned();
    }
    if slaved {
        return rig.rcc.as_ref().and_then(|r| r.autosofts.iter().filter(fits).max_by_key(|a| a.rating).cloned());
    }
    None
}

/// The weapons a vehicle carries (in its mounts, on it, in its mods).
pub fn weapons_of(v: &Element) -> Vec<&Element> {
    let mut out = Vec::new();
    walk(v, &mut |e| {
        if e.name == "weapon" {
            out.push(e);
        }
    });
    out
}

/// The vehicle's damage modifier: −1 per 3 boxes filled.
pub fn damage_modifier(v: &Element) -> i32 {
    -(super::vehicle::filled(v) / 3)
}

/// Every test a vehicle can be asked for in its current mode.
pub fn pools(ch: &Character, sheet: &Sheet, v: &Element, rig: &Rig) -> Vec<DronePool> {
    let st = vehicle::stats_with(v, &sheet.vehicle_rules);
    let mode = mode_of(v);
    let guid = v.get("guid");
    let vname = {
        let n = v.get("vehiclename");
        if n.is_empty() { v.get("name") } else { n }
    };
    let model = v.get("name");
    let own = autosofts_in(v);
    let slaved = slaved(v) && rig.rcc.is_some();
    let jumped = mode.jumped_in() && rig.control_rig > 0;
    let cr = if jumped { rig.control_rig } else { 0 };
    // The rigger's own state: wounds and sustained spells.
    let (wound, sustain) = if mode.rigger_rolls() { (sheet.wound_modifier.min(0), sheet.sustain_modifier) } else { (0, 0) };
    let dmg = damage_modifier(v);
    let pilot = st.pilot;
    let (skill, _) = (skill_of(v), ());
    let mut out = Vec::new();
    let mut push = |test: Test, weapon: Option<(String, String)>, mut parts: Vec<Part>, limit_parts: Vec<Part>, mut notes: Vec<String>, blocked: Option<String>| {
        if wound != 0 && test != Test::Soak {
            parts.push(part("Your wounds", wound));
        }
        if sustain != 0 && test != Test::Soak {
            parts.push(part("Your sustained spells", sustain));
        }
        if mode == Mode::Hot && jumped && !matches!(test, Test::Soak | Test::Defense | Test::Initiative) {
            parts.push(part("Hot-sim", 1));
            notes.push("Hot-sim: +1 die to vehicle actions (SR5 p. 266).".into());
        }
        if mode.jumped_in() && rig.control_rig == 0 {
            notes.push("No control rig: you cannot jump in; rolled as remote control.".into());
        }
        let limit = (!limit_parts.is_empty()).then(|| sum(&limit_parts).max(0));
        let label = match &weapon {
            Some((_, w)) => format!("{}: {vname} ({w})", test.label()),
            None => format!("{}: {vname}", test.label()),
        };
        let key = match &weapon {
            Some((g, _)) => format!("drone:{guid}:{}:{g}", test.key()),
            None => format!("drone:{guid}:{}", test.key()),
        };
        out.push(DronePool { key, vehicle: guid.clone(), vehicle_name: vname.clone(), title: test.short().to_owned(), test, weapon, mode, label, dice: sum(&parts).max(0), parts, limit, limit_parts, init_dice: 0, notes, blocked });
    };
    let soft = |kind: Soft, target: &str| best_soft(&own, rig, slaved, kind, target);
    // Limits: Handling (less damage), +2 in VR and the control rig when
    // jumped in (SR5 p. 201, 266).
    let handling = |extra: &mut Vec<Part>| {
        extra.push(part("Handling", st.handling));
        if dmg != 0 {
            extra.push(part("Damage", dmg));
        }
        if jumped {
            extra.push(part("VR", 2));
            extra.push(part("Control rig", cr));
        } else if mode == Mode::Remote {
            extra.push(part("AR", 1));
        }
    };
    let threshold_note = |notes: &mut Vec<String>| {
        if jumped {
            notes.push(format!("Jumped in: thresholds −{cr} (control rig, minimum 1; SR5 p. 199)."));
        }
    };

    // Vehicle test.
    {
        let mut lim = Vec::new();
        handling(&mut lim);
        let mut notes = Vec::new();
        threshold_note(&mut notes);
        let (parts, blocked) = if mode.rigger_rolls() {
            let (d, l) = skill_dice(sheet, skill);
            (vec![part(l, d), part("Reaction", sheet.attr("REA"))], None)
        } else {
            match soft(Soft::Maneuvering, &model) {
                Some(a) => (vec![part("Pilot", pilot), part(format!("Maneuvering autosoft {}", a.rating), a.rating)], None),
                None => (vec![part("Pilot", pilot), part("No Maneuvering autosoft", -1)], None),
            }
        };
        push(Test::Vehicle, None, parts, lim, notes, blocked);
    }

    // Attacks, one per weapon.
    for w in weapons_of(v) {
        let wg = w.get("guid");
        let wname = {
            let n = w.get("weaponname");
            if n.is_empty() { w.get("name") } else { n }
        };
        let ws = crate::items::weapon::stats(ch, sheet, w);
        let mut lim = vec![part("Accuracy", ws.accuracy)];
        if jumped {
            lim.push(part("Control rig", cr));
        }
        let mut notes = Vec::new();
        if st.sensor > ws.accuracy + cr {
            notes.push(format!("Passive targeting: Sensor {} as the limit instead (SR5 p. 184).", st.sensor));
        }
        let (parts, blocked) = match mode {
            Mode::Autopilot => {
                // A melee weapon needs a Melee autosoft, a gun a Targeting one.
                let (kind, name) = if ws.ranges.short.is_empty() { (Soft::Melee, "Melee") } else { (Soft::Targeting, "Targeting") };
                match soft(kind, &w.get("name")) {
                    Some(a) => (vec![part("Pilot", pilot), part(format!("{name} autosoft {}", a.rating), a.rating)], None),
                    None if rig.simple => (vec![part("Pilot", pilot), part(format!("No {name} autosoft"), -1)], None),
                    None => (vec![part("Pilot", pilot)], Some(format!("No {name} autosoft for the {wname}: drones cannot attack untrained (SR5 p. 183)."))),
                }
            }
            Mode::Manual => {
                let (d, l) = skill_dice(sheet, "Gunnery");
                (vec![part(l, d), part("Agility", sheet.attr("AGI"))], None)
            }
            _ => {
                let (d, l) = skill_dice(sheet, "Gunnery");
                (vec![part(l, d), part("Logic", sheet.attr("LOG"))], None)
            }
        };
        push(Test::Attack, Some((wg, wname)), parts, lim, notes, blocked);
    }

    // Sensor test.
    {
        let mut lim = vec![part("Sensor", st.sensor)];
        if jumped {
            lim.push(part("Control rig", cr));
        }
        let parts = if mode.rigger_rolls() {
            let (d, l) = skill_dice(sheet, "Perception");
            vec![part(l, d), part("Intuition", sheet.attr("INT"))]
        } else {
            match soft(Soft::Clearsight, &model) {
                Some(a) => vec![part("Pilot", pilot), part(format!("Clearsight autosoft {}", a.rating), a.rating)],
                None => vec![part("Pilot", pilot), part("No Clearsight autosoft", -1)],
            }
        };
        push(Test::Sensor, None, parts, lim, vec!["Signature: drones −3, micro-drones −6 to the dice (SR5 p. 184).".into()], None);
    }

    // Stealth.
    {
        let mut lim = Vec::new();
        handling(&mut lim);
        let mut notes = Vec::new();
        let parts = match mode {
            Mode::Autopilot => match soft(Soft::Stealth, &model) {
                Some(a) => vec![part("Pilot", pilot), part(format!("Stealth autosoft {}", a.rating), a.rating)],
                None => vec![part("Pilot", pilot), part("No Stealth autosoft", -1)],
            },
            Mode::Cold | Mode::Hot if jumped => {
                let (d, l) = skill_dice(sheet, "Sneaking");
                vec![part(l, d), part("Intuition", sheet.attr("INT"))]
            }
            _ => {
                // Infiltration (vehicle): no more dice than the vehicle skill.
                let (d, l) = skill_dice(sheet, "Sneaking");
                let (vd, _) = skill_dice(sheet, skill);
                if d > vd {
                    notes.push(format!("Sneaking dice capped at your {skill} (SR5 p. 184)."));
                }
                vec![part(l, d.min(vd.max(0))), part("Reaction", sheet.attr("REA"))]
            }
        };
        push(Test::Stealth, None, parts, lim, notes, None);
    }

    // Defense: a drone on autopilot evades with Pilot + Evasion; a
    // driven vehicle with the driver's skill + Reaction.
    {
        let mut lim = Vec::new();
        handling(&mut lim);
        let parts = if mode.rigger_rolls() {
            let (d, l) = skill_dice(sheet, skill);
            vec![part(l, d), part("Reaction", sheet.attr("REA"))]
        } else {
            match soft(Soft::Evasion, &model) {
                Some(a) => vec![part("Pilot", pilot), part(format!("Evasion autosoft {}", a.rating), a.rating)],
                None => vec![part("Pilot", pilot), part("No Evasion autosoft", -1)],
            }
        };
        push(Test::Defense, None, parts, lim, vec!["Full defense: add the Pilot (or your Willpower) again.".into()], None);
    }

    // Damage resistance.
    push(Test::Soak, None, vec![part("Body", st.body), part("Armor", st.armor)], Vec::new(), vec!["Less the attack's AP. Damage that does not exceed the Armor does nothing (SR5 p. 199).".into()], None);

    // Initiative.
    let (score_parts, dice, note) = match mode {
        Mode::Autopilot => (vec![part("Pilot × 2", pilot * 2)], 4, "Autonomous: Pilot × 2 + 4D6 (SR5 p. 270)."),
        Mode::Cold | Mode::Hot if jumped => {
            // Without an RCC: the commlink's Data Processing (the sheet's
            // cold-sim score less Intuition and the wounds it holds).
            let dp = data_processing(sheet, rig);
            (vec![part("Data Processing", dp), part("Intuition", sheet.attr("INT"))], if mode == Mode::Hot { 4 } else { 3 }, "Jumped in: your VR initiative (SR5 p. 266).")
        }
        _ => (vec![part("Reaction", sheet.attr("REA")), part("Intuition", sheet.attr("INT"))], sheet.initiative_dice, "Your own initiative while you control it."),
    };
    push(Test::Initiative, None, score_parts, Vec::new(), vec![note.into()], None);
    if let Some(p) = out.last_mut() {
        p.init_dice = dice;
    }
    out
}

/// The Data Processing the rigger controls with: the RCC's, else the
/// commlink's.
pub fn data_processing(sheet: &Sheet, rig: &Rig) -> i32 {
    rig.rcc.as_ref().map_or(sheet.matrix_cold_initiative - sheet.attr("INT") - sheet.wound_modifier.min(0), |r| r.data_processing)
}

/// Every vehicle's tests.
pub fn all_pools(ch: &Character, sheet: &Sheet, simple: bool) -> Vec<DronePool> {
    let vehicles = ch.items("vehicles", "vehicle");
    if vehicles.is_empty() {
        return Vec::new();
    }
    let rig = rig(ch, simple);
    vehicles.into_iter().flat_map(|v| pools(ch, sheet, v, &rig)).collect()
}

/// The biofeedback a rigger jumped into a vehicle takes when it takes
/// `boxes` of Physical damage: half (rounded up), Stun in cold-sim and
/// Physical in hot-sim, resisted with Willpower + Firewall (SR5 p. 229,
/// 266). `None` when nothing is taken.
pub fn biofeedback(mode: Mode, boxes: i32) -> Option<(i32, bool)> {
    (mode.jumped_in() && boxes > 0).then(|| ((boxes + 1) / 2, mode == Mode::Hot))
}

/// Dumpshock when a jumped-in vehicle is destroyed: 6 DV biofeedback
/// (SR5 p. 229, 266).
pub const DUMPSHOCK_DV: i32 = 6;

/// The biofeedback resistance pool: Willpower + Firewall.
pub fn biofeedback_pool(sheet: &Sheet, rig: &Rig) -> Vec<Part> {
    vec![part("Willpower", sheet.attr("WIL")), part("Firewall", rig.firewall)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_round_trip() {
        for m in Mode::ALL {
            assert_eq!(Mode::from_key(m.key()), Some(m));
        }
        assert_eq!(biofeedback(Mode::Hot, 5), Some((3, true)));
        assert_eq!(biofeedback(Mode::Cold, 1), Some((1, false)));
        assert_eq!(biofeedback(Mode::Remote, 4), None);
    }

    #[test]
    fn pilot_skill_guesses() {
        let v = |cat: &str, name: &str| {
            let mut e = Element::new("vehicle");
            e.set_child_text("category", cat);
            e.set_child_text("name", name);
            e
        };
        assert_eq!(skill_of(&v("Drones: Medium", "MCT-Nissan Roto-Drone")), "Pilot Aircraft");
        assert_eq!(skill_of(&v("Drones: Large", "Steel Lynx Combat Drone (Large)")), "Pilot Ground Craft");
        assert_eq!(skill_of(&v("Boats", "Zodiac Scorpio")), "Pilot Watercraft");
        assert_eq!(skill_of(&v("Drones: Anthro", "Ares Duelist")), "Pilot Walker");
        let mut saved = v("Cars", "X");
        saved.set_child_text(SKILL_FIELD, "Pilot Exotic Vehicle");
        assert_eq!(skill_of(&saved), "Pilot Exotic Vehicle");
    }
}
