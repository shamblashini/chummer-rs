//! Custom items: made from parameters, bought as data records are, and
//! taking their place in what they go into.

use std::path::Path;

use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, RecordRef};
use chummer_core::engine::Engine;
use chummer_core::items::custom::{self, CustomSpec};
use chummer_core::items::{edit, Purchase};

fn load(name: &str) -> Character {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.chum5"));
    Character::load(&p).unwrap()
}

fn buy(ch: &mut Character, engine: &Engine, tag: &str, spec: CustomSpec, parent: Option<&str>) -> Result<String, String> {
    let before: Vec<String> = all_guids(ch);
    let cmd = Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: spec.name.clone() }, purchase: Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, parent: parent.map(str::to_owned), custom: Some(spec), rating: 2, ..Default::default() } };
    command::apply(ch, engine, &Envelope::new(cmd, 0, 0, "")).map_err(|e| e.reason)?;
    all_guids(ch).into_iter().find(|g| !before.contains(g)).ok_or_else(|| "nothing new".to_owned())
}

fn all_guids(ch: &Character) -> Vec<String> {
    let mut v = Vec::new();
    fn walk(e: &chummer_core::xml::Element, v: &mut Vec<String>) {
        if edit::is_item(e) {
            v.push(e.get("guid"));
        }
        for c in e.elements() {
            walk(c, v);
        }
    }
    walk(&ch.doc, &mut v);
    v
}

#[test]
fn a_custom_vehicle_takes_a_custom_mod_in_its_slots() {
    let Ok(engine) = Engine::load() else { return };
    let mut ch = load("Munin");
    let mut car = custom::blank("vehicle", "Homebuilt Van", "Cars");
    car.set("body", "8");
    car.set("modslots", "3");
    car.set("cost", "12000");
    let v = buy(&mut ch, &engine, "vehicle", car, None).unwrap();
    let saved = edit::find(&ch, &v).unwrap();
    assert_eq!(saved.get("name"), "Homebuilt Van");
    assert_eq!(saved.get("handling"), "4", "on-road handling (off-road is kept apart)");
    assert!(custom::is_custom(saved));
    // A mod that takes Rating slots: at rating 2, two of the three.
    let mut rack = custom::blank("mod", "Roof Rack", "Body");
    rack.set("rating", "3");
    rack.set("slots", "Rating");
    let m = buy(&mut ch, &engine, "mod", rack.clone(), Some(&v)).unwrap();
    assert_eq!(edit::parent(&ch, &m).map(|p| p.get("guid")).as_deref(), Some(v.as_str()));
    // Another one would need 2 more slots than the van has left.
    assert!(buy(&mut ch, &engine, "mod", rack, Some(&v)).is_err(), "the van's slots are full");
}

#[test]
fn a_custom_weapon_keeps_its_stats() {
    let Ok(engine) = Engine::load() else { return };
    let mut ch = load("Munin");
    let mut gun = custom::blank("weapon", "Predator V", "Heavy Pistols");
    gun.set("damage", "9P");
    gun.set("ap", "-2");
    gun.set("cost", "900");
    let w = buy(&mut ch, &engine, "weapon", gun, None).unwrap();
    let saved = edit::find(&ch, &w).unwrap();
    assert_eq!(saved.get("damage"), "9P");
    assert_eq!(saved.get("ap"), "-2");
}

#[test]
fn a_custom_item_survives_saving() {
    let Ok(engine) = Engine::load() else { return };
    let mut ch = load("Munin");
    let mut car = custom::blank("vehicle", "Homebuilt Van", "Cars");
    car.set("body", "8");
    car.set("modslots", "3");
    let v = buy(&mut ch, &engine, "vehicle", car, None).unwrap();
    let back = Character::from_str(&ch.to_xml_string()).unwrap();
    let saved = edit::find(&back, &v).expect("still there");
    assert_eq!(saved.get("name"), "Homebuilt Van");
    assert_eq!(saved.get("body"), "8");
    assert!(custom::is_custom(saved));
    assert_eq!(edit::capacity(&back, &v).map(|c| c.1), Some(3.0), "its mod slots");
}
