//! Critters' natural weapons, and critters a rigger controls.

use std::path::PathBuf;

use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, RecordRef};
use chummer_core::engine::Engine;
use chummer_core::gm::critter::{create, NewCritter};
use chummer_core::items::weapon::{self, natural_from_text};
use chummer_core::items::Purchase;
use chummer_core::play::biodrone::{self, Biodrone};
use chummer_core::play::rigging::{self, DronePool, Mode, Test};
use chummer_core::roll_targets;

fn run(ch: &mut Character, engine: &Engine, cmd: Command) -> bool {
    command::apply(ch, engine, &Envelope::new(cmd, 1, 0, "")).expect("the command runs").changed
}

fn dog(engine: &Engine) -> Character {
    create(engine, &NewCritter { settings_id: "223a11ff-80e0-428b-89a9-6ef1c243b8b6".into(), metatype: "Dog".into(), ..Default::default() }).unwrap()
}

fn fixture() -> Character {
    Character::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Mittens Chargen.chum5")).unwrap()
}

#[test]
fn natural_weapon_texts() {
    let of = |t: &str| natural_from_text(t).map(|n| ["name", "damage", "ap", "reach"].map(|k| n.get(k)).join("|"));
    assert_eq!(of("Claws/Bite: DV (STR+1)P, AP 0").as_deref(), Some("Claws/Bite|({STR}+1)P|0|0"));
    assert_eq!(of("Bite: DV ({STR} + 1)P, AP -2, Reach -1").as_deref(), Some("Bite|({STR}+1)P|-2|-1"));
    assert_eq!(of("Claws: DV ({STR} + 1)P, AP -, +1 Reach").as_deref(), Some("Claws|({STR}+1)P|0|1"));
    assert_eq!(of("Fist: DV (Force-1)S, AP -Force").as_deref(), Some("Fist|({MAG}-1)S|-{MAG}|0"));
    assert_eq!(of("Claws/Bite: DV 13P or 13S, AP -2").as_deref(), Some("Claws/Bite|13P|-2|0"));
    assert_eq!(of("DV (STR)P, AP -1").as_deref(), Some("Natural Weapon|({STR})P|-1|0"));
    assert_eq!(of("Quill: DV 3P, AP -2, Ranged"), None);
    assert_eq!(of("Bite"), None);
    // Every critter's text in the data, but the ranged quill.
    let data = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/data");
    for file in ["critters.xml", "metatypes.xml"] {
        let doc = chummer_core::xml::parse(&std::fs::read_to_string(data.join(file)).unwrap()).unwrap();
        let mut powers = Vec::new();
        doc.descendants("power", &mut powers);
        for p in powers.iter().filter(|p| p.text() == weapon::NATURAL_POWER) {
            let t = p.attr("select").unwrap_or_default();
            assert!(natural_from_text(t).is_some() || t.contains("Ranged") || !t.contains("DV"), "{file}: {t}");
        }
    }
}

#[test]
fn a_dogs_bite_is_a_weapon() {
    let engine = Engine::load().unwrap();
    let mut ch = dog(&engine);
    let bite = |ch: &Character| ch.items("weapons", "weapon").into_iter().filter(|w| w.get("name") == "Claws/Bite").cloned().collect::<Vec<_>>();
    let sheet = engine.sheet(&ch);
    let w = bite(&ch);
    assert_eq!(w.len(), 1);
    let st = weapon::stats(&ch, &sheet, &w[0]);
    let skill = sheet.skills.iter().find(|s| s.name == "Unarmed Combat").unwrap();
    assert_eq!((st.dice_pool, st.damage.as_str(), st.accuracy), (skill.pool, format!("{}P", sheet.attr("STR") + 1).as_str(), sheet.limit_physical));
    // A critter from before: the power, no weapon.
    let power = w[0].get("parentid");
    assert!(ch.remove_item("weapons", &w[0].get("guid")));
    assert_eq!(weapon::powers_without_weapon(&ch).len(), 1);
    assert!(run(&mut ch, &engine, Command::AddNaturalWeapon { power: power.clone() }));
    assert!(!run(&mut ch, &engine, Command::AddNaturalWeapon { power: power.clone() }), "once");
    assert_eq!(bite(&ch).len(), 1);
    // Without the power it is gone.
    run(&mut ch, &engine, Command::RemoveItem { container: "critterpowers".into(), guid: power });
    assert!(bite(&ch).is_empty());
    // Added from the catalog.
    let purchase = Purchase { answer: Some("Tail: DV (STR+2)S, AP 1, Reach 1".into()), ..Default::default() };
    run(&mut ch, &engine, Command::AddItem { tag: "critterpower".into(), record: RecordRef { name: weapon::NATURAL_POWER.into(), ..Default::default() }, purchase });
    let tail = ch.items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Tail").expect("its attack").clone();
    let st = weapon::stats(&ch, &sheet, &tail);
    assert_eq!((st.reach, st.damage), (1, format!("{}S", sheet.attr("STR") + 2)));
}

fn install(ch: &mut Character, engine: &Engine, names: &[&str]) {
    for n in names {
        let purchase = Purchase { free: true, rating: 1, ..Default::default() };
        run(ch, engine, Command::AddItem { tag: "cyberware".into(), record: RecordRef { name: (*n).into(), ..Default::default() }, purchase });
    }
}

#[test]
fn a_rigger_controls_a_biodrone() {
    let engine = Engine::load().unwrap();
    let rigger = fixture();
    let (rs, rig) = (engine.sheet(&rigger), rigging::rig(&rigger, false));
    let mut ch = dog(&engine);
    assert_eq!(biodrone::implants(&ch).modes(), [Mode::Autopilot]);
    let pools = |ch: &Character, mode: Mode| -> Vec<DronePool> {
        let sheet = engine.sheet(ch);
        biodrone::pools(&rs, &rig, &Biodrone { contact: "c", ch, sheet: &sheet, mode })
    };
    let get = |p: &[DronePool], title: &str| p.iter().find(|x| x.title == title).unwrap_or_else(|| panic!("{title}")).clone();
    install(&mut ch, &engine, &["Orientation Goad"]);
    let imp = biodrone::implants(&ch);
    assert_eq!(imp.modes(), [Mode::Autopilot, Mode::Remote]);
    let goad = pools(&ch, Mode::Remote);
    let dp = rigging::data_processing(&rs, &rig);
    let sheet = engine.sheet(&ch);
    assert_eq!(get(&goad, "Running").limit, Some(dp.min(sheet.limit_physical)));
    let own = get(&goad, "Claws/Bite");
    install(&mut ch, &engine, &["CAST", "TRACES", "SEIS"]);
    let imp = biodrone::implants(&ch);
    assert!(imp.jump_in());
    // TRACES: +2 to its bite and its defense, SEIS +2 to surprise.
    let auto = pools(&ch, Mode::Autopilot);
    let sheet = engine.sheet(&ch);
    assert_eq!(get(&auto, "Claws/Bite").dice, own.dice + 2);
    assert_eq!(get(&auto, "Defense").dice, sheet.attr("REA") + sheet.attr("INT") + 2);
    assert_eq!(get(&auto, "Surprise").dice, sheet.attr("REA") + sheet.attr("INT") + 2);
    // Jumped in: the rigger's skill at -1, its Agility and limit.
    let cold = pools(&ch, Mode::Cold);
    let skill = rs.skills.iter().find(|s| s.name == "Unarmed Combat").unwrap();
    let theirs = skill.pool - rs.attr("AGI") - rs.dice_modifier();
    let bite = get(&cold, "Claws/Bite");
    assert_eq!((bite.dice, bite.limit), ((theirs + sheet.attr("AGI") - 1 + 2).max(0), Some(sheet.limit_physical)), "{:?}", bite.parts);
    assert_eq!(get(&pools(&ch, Mode::Hot), "Claws/Bite").dice, (theirs + sheet.attr("AGI") + 2).max(0));
    let init = get(&cold, "Initiative");
    assert_eq!((init.dice, init.init_dice), (dp + rs.attr("INT"), 3));
    for p in auto.iter().chain(&cold).filter(|p| p.dice > 0) {
        assert_eq!(p.parts.iter().map(|x| x.value).sum::<i32>(), p.dice, "{}: {:?}", p.title, p.parts);
        assert!(p.test != Test::Skill || !p.title.is_empty());
    }
    // The battle map's attack is the same dice.
    let ridden = biodrone::ridden(&rs, &rig, &sheet, Mode::Cold);
    let w = ch.items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Claws/Bite").unwrap();
    let plan = chummer_core::combat::plan::attack(&ch, &ridden, w, &Default::default());
    assert_eq!(plan.pool.total().max(0), bite.dice, "{:?}", plan.pool);
    assert!(roll_targets::resolve(&ch, &sheet, "test:defense").unwrap().pool >= 2);
    // No control rig: nobody jumps in.
    let mut c = chummer_core::xml::Element::new("contact");
    c.set_child_text(rigging::MODE_FIELD, "hot");
    assert_eq!(biodrone::mode_of(&c, imp, &rig), Mode::Hot);
    assert_eq!(biodrone::mode_of(&c, imp, &Default::default()), Mode::Autopilot);
}
