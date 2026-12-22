//! Rigging: control modes and the dice pools of vehicles and drones.

use std::path::PathBuf;

use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope};
use chummer_core::engine::Engine;
use chummer_core::play::rigging::{self, Mode, Test};

fn fixture(name: &str) -> Character {
    Character::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

fn dump(ch: &Character, engine: &Engine) {
    let sheet = engine.sheet(ch);
    for d in &sheet.drones {
        let parts: Vec<String> = d.parts.iter().map(|p| format!("{} {}", p.label, p.value)).collect();
        let lim: Vec<String> = d.limit_parts.iter().map(|p| format!("{} {}", p.label, p.value)).collect();
        eprintln!("{:<60} {:?} {} = [{}] limit {:?} [{}] {:?}", d.label, d.mode, d.dice, parts.join(", "), d.limit, lim.join(", "), d.blocked);
    }
}

#[test]
fn drone_pools_follow_the_control_mode() {
    let engine = Engine::load().unwrap();
    let mut ch = fixture("Mittens Chargen.chum5");
    if std::env::var_os("RIG_DUMP").is_some() {
        dump(&ch, &engine);
    }
    let rig = rigging::rig(&ch, false);
    assert!(rig.control_rig > 0, "Mittens has a control rig");
    let drone = ch.items("vehicles", "vehicle").into_iter().find(|v| chummer_core::items::vehicle::is_drone(v)).expect("a drone").clone();
    let guid = drone.get("guid");
    let sheet = engine.sheet(&ch);
    let st = chummer_core::items::vehicle::stats(&drone);
    // A drone starts on autopilot: Pilot + an autosoft, limited by Handling.
    let auto = sheet.drones.iter().find(|d| d.vehicle == guid && d.test == Test::Vehicle).unwrap();
    assert_eq!(auto.mode, Mode::Autopilot);
    assert_eq!(auto.parts[0].value, st.pilot);
    assert_eq!(auto.limit, Some(st.handling.max(0)));
    // Jumped in (hot): the rigger's skill + Reaction, the control rig
    // and VR on the limit, +1 die for hot-sim.
    let set = Command::SetItemText { guid: guid.clone(), field: rigging::MODE_FIELD.into(), value: Mode::Hot.key().into() };
    command::apply(&mut ch, &engine, &Envelope::new(set, 1, 0, "")).expect("the mode is a rigging field");
    let sheet = engine.sheet(&ch);
    let hot = sheet.drones.iter().find(|d| d.vehicle == guid && d.test == Test::Vehicle).unwrap();
    assert_eq!(hot.mode, Mode::Hot);
    assert!(hot.parts.iter().any(|p| p.label == "Reaction" && p.value == sheet.attr("REA")), "{:?}", hot.parts);
    assert!(hot.parts.iter().any(|p| p.label == "Hot-sim" && p.value == 1));
    assert_eq!(hot.limit, Some((st.handling + 2 + rig.control_rig).max(0)), "{:?}", hot.limit_parts);
    // Initiative jumped in: the rigger's VR initiative, 4D6 hot.
    let init = sheet.drones.iter().find(|d| d.vehicle == guid && d.test == Test::Initiative).unwrap();
    assert_eq!(init.init_dice, 4);
    // Soak is Body + Armor in any mode.
    let soak = sheet.drones.iter().find(|d| d.vehicle == guid && d.test == Test::Soak).unwrap();
    assert_eq!(soak.dice, st.body + st.armor);
    // The drones are roll targets.
    let t = chummer_core::roll_targets::resolve(&ch, &sheet, &hot.key).expect("a roll target");
    assert_eq!(t.pool, hot.dice);
}

/// Wounds count once in a rigger's pool, and hot-sim's die is not added
/// to initiative (hot-sim gives 4D6 instead).
#[test]
fn wounds_count_once_and_hot_sim_skips_initiative() {
    let engine = Engine::load().unwrap();
    let mut ch = fixture("Mittens Chargen.chum5");
    let drone = ch.items("vehicles", "vehicle").into_iter().find(|v| chummer_core::items::vehicle::is_drone(v)).unwrap().get("guid");
    let run = |ch: &mut Character, cmd: Command, seed: u64| command::apply(ch, &engine, &Envelope::new(cmd, seed, 0, "")).unwrap();
    run(&mut ch, Command::SetItemText { guid: drone.clone(), field: rigging::MODE_FIELD.into(), value: Mode::Hot.key().into() }, 1);
    let well = engine.sheet(&ch);
    let pool = |s: &chummer_core::calc::Sheet, t: Test| s.drones.iter().find(|d| d.vehicle == drone && d.test == t).unwrap().clone();
    let before = pool(&well, Test::Sensor);
    run(&mut ch, Command::SetStunDamage { filled: 6 }, 2);
    let hurt = engine.sheet(&ch);
    let wound = hurt.wound_modifier;
    assert!(wound < 0, "6 stun gives a wound modifier");
    let after = pool(&hurt, Test::Sensor);
    assert_eq!(after.dice, (before.dice + wound).max(0), "{:?} → {:?}", before.parts, after.parts);
    let init = pool(&hurt, Test::Initiative);
    assert!(!init.parts.iter().any(|p| p.label == "Hot-sim"), "{:?}", init.parts);
}

/// An RCC's autosofts are found among its plugins.
#[test]
fn rcc_autosofts_are_found() {
    let ch = fixture("BLUE.chum5");
    let rig = rigging::rig(&ch, false);
    let rcc = rig.rcc.expect("BLUE has an RCC");
    assert!(!rcc.autosofts.is_empty(), "the RCC's autosofts: {rcc:?}");
}
