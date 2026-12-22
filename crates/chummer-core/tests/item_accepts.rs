//! What an owned item takes inside it (`items::place::accepts`): the
//! kinds its "Add …" commands offer and the Workspace catalog switches
//! to when it is selected, with the categories each takes.

use chummer_core::chargen::{self, NewCharacter, Priorities};
use chummer_core::character::Character;
use chummer_core::command::{Command, RecordRef, Session};
use chummer_core::engine::Engine;
use chummer_core::items::place::{self, Candidate, Dest};
use chummer_core::items::{edit, Purchase};

const STANDARD: &str = "223a11ff-80e0-428b-89a9-6ef1c243b8b6";

fn engine() -> &'static Engine {
    static E: std::sync::OnceLock<Engine> = std::sync::OnceLock::new();
    E.get_or_init(|| Engine::load().unwrap())
}

fn session() -> Session {
    let spec = NewCharacter {
        settings_id: STANDARD.into(),
        metatype: "Human".into(),
        metavariant: None,
        priorities: Priorities(['D', 'E', 'A', 'B', 'C']),
        talent: "Mundane".into(),
        talent_skills: Vec::new(),
        name: "Holder".into(),
    };
    Session::with_seed(chargen::create(engine(), &spec).unwrap(), 11)
}

fn guids(ch: &Character) -> Vec<String> {
    fn walk(e: &chummer_core::xml::Element, out: &mut Vec<String>) {
        if edit::is_item(e) {
            out.push(e.get("guid"));
        }
        for c in e.elements() {
            walk(c, out);
        }
    }
    let mut v = Vec::new();
    walk(&ch.doc, &mut v);
    v
}

/// Buy `name` of kind `tag`; returns the new item's guid.
fn buy(s: &mut Session, tag: &str, name: &str, rating: i32, parent: Option<&str>, answer: Option<&str>) -> String {
    let before = guids(s.ch());
    let purchase = Purchase { rating, qty: 1.0, parent: parent.map(str::to_owned), answer: answer.map(str::to_owned), cost_multiplier: 1.0, ..Default::default() };
    s.apply(engine(), Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase }).unwrap_or_else(|e| panic!("buying {name}: {}", e.reason));
    let new: Vec<String> = guids(s.ch()).into_iter().filter(|g| !before.contains(g)).collect();
    new.iter().find(|g| edit::parent(s.ch(), g).is_none_or(|p| !new.contains(&p.get("guid")))).cloned().unwrap_or_else(|| panic!("{name} was added"))
}

fn kinds(s: &Session, g: &str) -> Vec<&'static str> {
    let store = engine().store_for_character(s.ch());
    place::accepts(s.ch(), &store, g).iter().map(|a| a.tag).collect()
}

fn categories(s: &Session, g: &str, tag: &str) -> Vec<String> {
    let store = engine().store_for_character(s.ch());
    place::accepts(s.ch(), &store, g).into_iter().find(|a| a.tag == tag).map(|a| a.categories).unwrap_or_default()
}

#[test]
fn a_vehicle_takes_mods_weapon_mounts_and_gear() {
    let mut s = session();
    let car = buy(&mut s, "vehicle", "Ford Americar (Sedan)", 0, None, None);
    assert_eq!(kinds(&s, &car), ["mod", "weaponmount", "gear"]);
    // A weapon mount is bought like any other kind (`AddItem`), from its
    // size record; it then takes weapons of its categories.
    let mount = buy(&mut s, "weaponmount", "Standard [SR5]", 0, Some(&car), None);
    assert_eq!(edit::parent(s.ch(), &mount).map(|p| p.get("guid")).as_deref(), Some(car.as_str()));
    assert_eq!(kinds(&s, &mount), ["weapon"]);
    let cats = categories(&s, &mount, "weapon");
    assert!(cats.iter().any(|c| c == "Light Pistols") && !cats.iter().any(|c| c == "Missile Launchers"), "{cats:?}");
    let gun = buy(&mut s, "weapon", "Ares Predator V", 0, Some(&mount), None);
    assert_eq!(edit::parent(s.ch(), &gun).map(|p| p.get("guid")).as_deref(), Some(mount.as_str()));
    // Full: takes nothing more.
    assert!(kinds(&s, &mount).is_empty());
}

#[test]
fn a_weapon_mount_bought_from_the_catalog_matches_the_inspector_command() {
    let mut a = session();
    let car = buy(&mut a, "vehicle", "Ford Americar (Sedan)", 0, None, None);
    let mut b = session();
    let car_b = buy(&mut b, "vehicle", "Ford Americar (Sedan)", 0, None, None);
    let m1 = buy(&mut a, "weaponmount", "Heavy [SR5]", 0, Some(&car), None);
    let before = guids(b.ch());
    let size = engine().store_for_character(b.ch()).doc("vehicles.xml").unwrap().child("weaponmounts").unwrap().children_named("weaponmount").find(|m| m.get("name") == "Heavy [SR5]").unwrap().get("id");
    b.apply(engine(), Command::AddWeaponMount { vehicle: car_b, size }).unwrap();
    let m2 = guids(b.ch()).into_iter().find(|g| !before.contains(g)).unwrap();
    let (e1, e2) = (edit::find(a.ch(), &m1).unwrap(), edit::find(b.ch(), &m2).unwrap());
    for f in ["name", "category", "slots", "cost", "avail", "weaponmountcategories"] {
        assert_eq!(e1.get(f), e2.get(f), "{f}");
    }
    let store = engine().store_for_character(a.ch());
    assert_eq!(edit::total_cost(a.ch(), &store, &m1), edit::total_cost(b.ch(), &store, &m2));
    assert_eq!(a.ch().nuyen, b.ch().nuyen);
}

#[test]
fn a_weapon_takes_accessories_and_an_underbarrel_weapon() {
    let mut s = session();
    let pistol = buy(&mut s, "weapon", "Ares Predator V", 0, None, None);
    assert_eq!(kinds(&s, &pistol), ["accessory"]);
    let rifle = buy(&mut s, "weapon", "FN HAR", 0, None, None);
    assert_eq!(kinds(&s, &rifle), ["accessory", "weapon"]);
    assert_eq!(categories(&s, &rifle, "weapon"), ["Underbarrel Weapons"]);
}

#[test]
fn armor_takes_armor_mods_and_gear() {
    let mut s = session();
    let jacket = buy(&mut s, "armor", "Armor Jacket", 0, None, None);
    assert_eq!(kinds(&s, &jacket), ["armormod", "gear"]);
}

#[test]
fn a_commlink_takes_gear_and_plain_gear_nothing() {
    let mut s = session();
    let link = buy(&mut s, "gear", "Hermes Ikon", 0, None, None);
    assert_eq!(kinds(&s, &link), ["gear"]);
    // A Matrix device: what runs on it (programs, modules, accessories).
    let cats = categories(&s, &link, "gear");
    assert!(cats.iter().any(|c| c == "Common Programs") && !cats.iter().any(|c| c == "Biotech"), "{cats:?}");
    let torch = buy(&mut s, "gear", "Flashlight", 0, None, None);
    assert!(kinds(&s, &torch).is_empty(), "no capacity, no add-ons: no container");
}

#[test]
fn ware_takes_ware_by_subsystem_and_gear_by_allowgear() {
    let mut s = session();
    let arm = buy(&mut s, "cyberware", "Obvious Full Arm", 0, None, Some("Left"));
    assert_eq!(kinds(&s, &arm), ["cyberware", "gear"]);
    assert!(categories(&s, &arm, "cyberware").iter().any(|c| c == "Cyberlimb Accessory"));
    assert_eq!(categories(&s, &arm, "gear"), ["Custom", "Sensors"]);
    let eyes = buy(&mut s, "cyberware", "Cybereyes Basic System", 2, None, None);
    assert_eq!(kinds(&s, &eyes), ["cyberware", "gear"]);
    assert_eq!(categories(&s, &eyes, "gear"), ["Custom", "Sensors"]);
    // Commlink implant: room for a commlink only (`allowgear`), no ware.
    let implant = buy(&mut s, "cyberware", "Commlink", 0, None, None);
    assert_eq!(kinds(&s, &implant), ["gear"]);
    assert_eq!(categories(&s, &implant, "gear"), ["Commlinks"]);
    // The purchase rules check the same categories.
    let store = engine().store_for_character(s.ch());
    let gear = store.doc("gear.xml").unwrap();
    let rec = |name: &str| gear.child("gears").unwrap().children_named("gear").find(|g| g.get("name") == name).unwrap().clone();
    let ikon = rec("Hermes Ikon");
    let torch = rec("Flashlight");
    let at = Dest::Item(implant.clone());
    assert!(place::check(s.ch(), &store, Candidate::Record { tag: "gear", rec: &ikon, rating: 0 }, &at, false).is_ok());
    assert!(place::check(s.ch(), &store, Candidate::Record { tag: "gear", rec: &torch, rating: 0 }, &at, false).is_err());
    let ikon_in = buy(&mut s, "gear", "Hermes Ikon", 0, Some(&implant), None);
    assert_eq!(edit::parent(s.ch(), &ikon_in).map(|p| p.get("guid")).as_deref(), Some(implant.as_str()));
}

#[test]
fn a_weapon_mount_bought_in_career_costs_what_the_inspector_command_costs() {
    let load = || {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Munin_Career.chum5");
        let mut ch = Character::load(&p).unwrap();
        ch.nuyen = 100_000.0;
        Session::with_seed(ch, 3)
    };
    let expenses = |s: &Session| s.ch().doc.child("expenses").map_or(0, |e| e.elements().count());
    let (mut a, mut b) = (load(), load());
    let car_a = buy(&mut a, "vehicle", "Ford Americar (Sedan)", 0, None, None);
    let car_b = buy(&mut b, "vehicle", "Ford Americar (Sedan)", 0, None, None);
    let (na, ea) = (a.ch().nuyen, expenses(&a));
    buy(&mut a, "weaponmount", "Heavy [SR5]", 0, Some(&car_a), None);
    let size = engine().store_for_character(b.ch()).doc("vehicles.xml").unwrap().child("weaponmounts").unwrap().children_named("weaponmount").find(|m| m.get("name") == "Heavy [SR5]").unwrap().get("id");
    b.apply(engine(), Command::AddWeaponMount { vehicle: car_b, size }).unwrap();
    assert!(a.ch().nuyen < na, "career pays for it");
    assert_eq!(a.ch().nuyen, b.ch().nuyen);
    assert_eq!(expenses(&a), ea + 1);
    assert_eq!(expenses(&a), expenses(&b));
}

/// Ware that allows gear by name (`allowgear/gearname`), not only by
/// category: a Built-in Medkit takes the medkits and nothing else.
#[test]
fn ware_takes_gear_allowed_by_name() {
    let mut s = session();
    let arm = buy(&mut s, "cyberware", "Obvious Full Arm", 0, None, Some("Right"));
    let kit = buy(&mut s, "cyberware", "Built-in Medkit", 0, Some(&arm), None);
    let k = kinds(&s, &kit);
    let el = edit::find(s.ch(), &kit).unwrap().clone();
    assert!(k.contains(&"gear"), "{k:?} for {} ({})", el.name, el.to_xml_string().chars().take(400).collect::<String>());
    let medkit = buy(&mut s, "gear", "Medkit", 3, Some(&kit), None);
    assert_eq!(edit::parent(s.ch(), &medkit).map(|p| p.get("guid")), Some(kit.clone()));
    // The placement rules the catalog and Move check: medkits only.
    let store = engine().store_for_character(s.ch());
    let gear = store.doc("gear.xml").unwrap();
    let rec = |n: &str| chummer_core::data::find(&gear, "gears", "gear", n).unwrap().el().clone();
    let at = Dest::Item(kit.clone());
    assert!(place::check(s.ch(), &store, Candidate::Record { tag: "gear", rec: &rec("Medkit"), rating: 3 }, &at, false).is_ok());
    assert!(place::check(s.ch(), &store, Candidate::Record { tag: "gear", rec: &rec("Flashlight"), rating: 0 }, &at, false).is_err(), "a flashlight is not a medkit");
}

/// Whether a data record of kind `tag` named `name` (in `file`'s
/// `container`/`item`) may be bought into `into`.
fn fits(s: &Session, tag: &str, file: &str, container: &str, item: &str, name: &str, into: &str) -> Result<(), place::Misfit> {
    let doc = engine().store.doc(file).unwrap();
    let rec = chummer_core::data::find(&doc, container, item, name).unwrap_or_else(|| panic!("{name}"));
    place::check(s.ch(), &engine().store, Candidate::Record { tag, rec: rec.el(), rating: 1 }, &Dest::Item(into.into()), true)
}

/// Armor takes General mods, its own category's and name's, and its
/// `addmodcategory` (SelectArmorMod): the Ballistic Mask's "Customized"
/// option (a mod named "Ballistic Mask", no armor of its own) goes on a
/// mask, not on a jacket, where it added nothing.
#[test]
fn armor_mods_fit_their_armor() {
    let mut s = session();
    let jacket = buy(&mut s, "armor", "Armor Jacket", 0, None, None);
    let mask = buy(&mut s, "armor", "Ballistic Mask", 0, None, None);
    let m = |s: &Session, n: &str, into: &str| fits(s, "armormod", "armor.xml", "mods", "mod", n, into);
    assert!(matches!(m(&s, "Ballistic Mask", &jacket), Err(place::Misfit::Category(_))));
    assert!(m(&s, "Ballistic Mask", &mask).is_ok());
    assert!(m(&s, "Fire Resistance", &jacket).is_ok(), "a General mod");
    assert!(categories(&s, &jacket, "armormod").iter().any(|c| c == "General"));
    // A mod with armor of its own ("+3") adds it to the armor worn.
    let body = buy(&mut s, "armor", "Full Body Armor", 0, None, None);
    for a in [&jacket, &mask] {
        s.apply(engine(), Command::SetItemEquipped { guid: a.clone(), on: false }).unwrap();
    }
    let rules = chummer_core::calc::Rules::default();
    let before = chummer_core::calc::compute(s.ch(), &rules, Some(&engine().store), None).armor;
    let helmet = buy(&mut s, "armormod", "Full Body Armor: Helmet", 0, Some(&body), None);
    assert_eq!(edit::find(s.ch(), &helmet).unwrap().get("armor"), "3");
    assert_eq!(chummer_core::calc::compute(s.ch(), &rules, Some(&engine().store), None).armor, before + 3);
    assert_eq!(chummer_core::items::armor::display_value(edit::find(s.ch(), &body).unwrap()), "18", "15 and the helmet's 3");
}

/// Accessories check what the weapon must be (`weapondetails`): a bayonet
/// goes on rifle-sized weapons (Concealability above 0, RG p. 50), not on
/// a machine pistol. An accessory a weapon comes with on a named mount
/// holds that mount.
#[test]
fn accessories_check_the_weapon_and_integral_ones_hold_their_mount() {
    let mut s = session();
    let tmp = buy(&mut s, "weapon", "Steyr TMP", 0, None, None);
    let ak = buy(&mut s, "weapon", "AK-97", 0, None, None);
    let a = |s: &Session, n: &str, into: &str| fits(s, "accessory", "weapons.xml", "accessories", "accessory", n, into);
    assert_eq!(a(&s, "Bayonet", &tmp), Err(place::Misfit::Required));
    assert!(a(&s, "Bayonet", &ak).is_ok());
    // The TMP's laser sight is inside it: Top stays free.
    let w = edit::find(s.ch(), &tmp).unwrap();
    assert!(chummer_core::items::weapon::free_mounts(w).iter().any(|m| m == "Top"));
    assert!(chummer_core::items::weapon::internal(w).iter().any(|u| u.name == "Laser Sight" && u.integral));
    // The Alta's sits on Top (its entry names the mount).
    let alta = buy(&mut s, "weapon", "Morrissey Alta", 0, None, None);
    let w = edit::find(s.ch(), &alta).unwrap();
    let top = chummer_core::items::weapon::mount_map(w).into_iter().find(|m| m.mount == "Top").unwrap();
    assert!(top.by.as_ref().is_some_and(|u| u.name == "Laser Sight" && u.integral), "{top:?}");
}

/// A commlink takes what runs on it (programs, its accessories), not a
/// medkit; a custom bag that holds items takes anything, one apiece.
#[test]
fn a_commlink_takes_matrix_gear_and_a_bag_holds_anything() {
    let mut s = session();
    let link = buy(&mut s, "gear", "Hermes Ikon", 0, None, None);
    let g = |s: &Session, n: &str, into: &str| fits(s, "gear", "gear.xml", "gears", "gear", n, into);
    assert!(g(&s, "Sim Module", &link).is_ok());
    assert!(matches!(g(&s, "Medkit", &link), Err(place::Misfit::Category(_))));
    let mut rig = chummer_core::items::custom::blank("gear", "Mag Rig", "Miscellany");
    rig.set("holds", "Yes");
    rig.set("capacity", "2");
    let purchase = Purchase { qty: 1.0, cost_multiplier: 1.0, custom: Some(rig.clone()), ..Default::default() };
    let before = guids(s.ch());
    s.apply(engine(), Command::AddItem { tag: "gear".into(), record: RecordRef { id: String::new(), name: rig.name.clone() }, purchase }).unwrap();
    let bag = guids(s.ch()).into_iter().find(|x| !before.contains(x)).unwrap();
    let store = engine().store_for_character(s.ch());
    assert!(edit::is_gear_container(s.ch(), &store, &bag));
    buy(&mut s, "gear", "Medkit", 1, Some(&bag), None);
    assert_eq!(edit::capacity(s.ch(), &bag), Some((1.0, 2.0)));
}

/// Gear that holds gear only because its data put some there (an Agent's
/// program, a commlink's built-in parts) takes more of those kinds, not a
/// medkit.
#[test]
fn data_filled_gear_is_no_bag() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Munin.chum5");
    let ch = Character::load(&path).unwrap();
    let agent = ch.items("gears", "gear").iter().flat_map(|g| g.child("children").into_iter().flat_map(|c| c.children_named("gear"))).find(|g| g.get("name") == "Agent").map(|g| g.get("guid")).expect("Munin's Agent");
    let doc = engine().store.doc("gear.xml").unwrap();
    let kit = chummer_core::data::find(&doc, "gears", "gear", "Medkit").unwrap();
    let r = place::check(&ch, &engine().store, Candidate::Record { tag: "gear", rec: kit.el(), rating: 1 }, &Dest::Item(agent), true);
    assert!(matches!(r, Err(place::Misfit::Category(_))), "{r:?}");
}
