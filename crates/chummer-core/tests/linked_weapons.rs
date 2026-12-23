//! Weapons that gear and ware bring, and real guns put into ware
//! (`items::linked`).

use chummer_core::chargen::{self, NewCharacter, Priorities};
use chummer_core::character::Character;
use chummer_core::command::{Command, RecordRef, Session};
use chummer_core::data;
use chummer_core::engine::Engine;
use chummer_core::items::place::{self, Dest};
use chummer_core::items::{self, avail, edit, linked, Purchase};

fn engine() -> &'static Engine {
    static E: std::sync::OnceLock<Engine> = std::sync::OnceLock::new();
    E.get_or_init(|| Engine::load().unwrap())
}

fn session() -> Session {
    let spec = NewCharacter { settings_id: "223a11ff-80e0-428b-89a9-6ef1c243b8b6".into(), metatype: "Human".into(), metavariant: None, priorities: Priorities(['D', 'E', 'A', 'B', 'C']), talent: "Mundane".into(), talent_skills: vec![], name: "Host".into() };
    Session::with_seed(chargen::create(engine(), &spec).unwrap(), 11)
}

fn try_buy(s: &mut Session, tag: &str, name: &str, parent: Option<&str>) -> Result<(), String> {
    let purchase = Purchase { rating: 1, qty: 1.0, cost_multiplier: 1.0, parent: parent.map(str::to_owned), ..Default::default() };
    s.apply(engine(), Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase }).map(|_| ()).map_err(|e| e.reason)
}

/// Buys it and returns the guid of the item with that name.
fn buy(s: &mut Session, tag: &str, name: &str, parent: Option<&str>) -> String {
    try_buy(s, tag, name, parent).unwrap_or_else(|e| panic!("{name}: {e}"));
    fn find(e: &chummer_core::xml::Element, tag: &str, name: &str) -> Option<String> {
        if e.name == tag && e.get("name") == name {
            return Some(e.get("guid"));
        }
        e.elements().find_map(|c| find(c, tag, name))
    }
    find(&s.ch().doc, if tag == "bioware" { "cyberware" } else { tag }, name).unwrap_or_else(|| panic!("{name} was added"))
}

fn weapon_names(ch: &Character) -> Vec<String> {
    ch.items("weapons", "weapon").iter().map(|w| w.get("name")).filter(|n| n != "Unarmed Attack").collect()
}

fn accessories(ch: &Character, weapon: &str) -> Vec<String> {
    let w = ch.items("weapons", "weapon").into_iter().find(|w| w.get("name") == weapon).unwrap();
    w.child("accessories").map(|a| a.elements().map(|a| a.get("name")).collect()).unwrap_or_default()
}

/// Every gear and ware record that names a weapon brings it, and takes it
/// away with it.
#[test]
fn every_item_brings_its_weapons() {
    let base = session();
    let store = &engine().store;
    for tag in ["cyberware", "bioware", "gear"] {
        let k = items::kind(tag).unwrap();
        let doc = store.doc(k.file).unwrap();
        for r in data::records(&doc, k.data_container, k.data_item).into_iter().filter(|r| !r.get("addweapon").trim().is_empty()) {
            let mut ch = base.ch().clone();
            let g = items::add(tag, &mut ch, store, r, &Purchase { rating: 1, qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() }).unwrap();
            assert!(!linked::weapons_of(&ch.doc, &g).is_empty(), "{tag} {} brings {}", r.name(), r.get("addweapon"));
            assert!(linked::without_weapon(&ch, store).is_empty(), "{}", r.name());
            edit::remove(&mut ch, &g);
            assert_eq!(weapon_names(&ch), weapon_names(base.ch()), "{}", r.name());
        }
    }
}

#[test]
fn a_cyberguns_accessories_are_on_its_gun() {
    let mut s = session();
    let smg = buy(&mut s, "cyberware", "Submachine Gun", None);
    assert_eq!(weapon_names(s.ch()), ["Cyber Submachine Gun"]);
    let sight = buy(&mut s, "cyberware", "Laser Sight", Some(&smg));
    assert!(accessories(s.ch(), "Cyber Submachine Gun").contains(&"Laser Sight".to_owned()));
    s.apply(engine(), Command::DeleteItem { guid: sight }).unwrap();
    assert!(!accessories(s.ch(), "Cyber Submachine Gun").contains(&"Laser Sight".to_owned()));
    // One from before: the command brings what it lacks, once.
    let mut ch = s.ch().clone();
    ch.items_mut("weapons").children.clear();
    let mut old = Session::with_seed(ch, 5);
    assert_eq!(linked::without_weapon(old.ch(), &engine().store).len(), 1);
    old.apply(engine(), Command::BringWeapon { from: smg }).unwrap();
    assert_eq!(weapon_names(old.ch()), ["Cyber Submachine Gun"]);
}

/// Chrome Flesh p. 90: a real gun as the implant, with its own stats.
#[test]
fn a_real_gun_goes_into_custom_ware() {
    let mut s = session();
    let store = &engine().store;
    let ware = buy(&mut s, "cyberware", "Custom Heavy Pistol", None);
    let takes = place::accepts(s.ch(), store, &ware);
    assert_eq!(takes[0].tag, "weapon");
    assert_eq!(takes[0].categories, ["Heavy Pistols", "Exotic Ranged Weapons"]);
    assert!(try_buy(&mut s, "weapon", "Ares Alpha", Some(&ware)).is_err(), "no rifle");
    let port = buy(&mut s, "cyberware", "External Clip Port", Some(&ware));
    let gun = buy(&mut s, "weapon", "Ares Predator V", Some(&ware));
    let get = |s: &Session| edit::find(s.ch(), &gun).unwrap().clone();
    let w = get(&s);
    assert!(linked::is_placed(&w) && w.get_bool("cyberware") == Some(true) && w.get_eq_ignore_case("parentid", &ware));
    assert!(w.get("cost") != "0" && !edit::is_included(s.ch(), &gun), "bought, and can be taken out");
    let acc = accessories(s.ch(), "Ares Predator V");
    assert!(acc.contains(&"Cyberimplanted".to_owned()) && acc.contains(&"External Clip Port".to_owned()), "{acc:?}");
    assert_eq!(avail::total(s.ch(), Some(store), &w).unwrap().value, 9, "5R and 4");
    assert!(place::accepts(s.ch(), store, &ware).iter().all(|a| a.tag != "weapon"), "one gun");
    // It is under the ware on the cyberware page.
    let sec = &chummer_core::sections::CYBERWARE;
    let tree = chummer_core::tree::section_tree(&s.ch().doc, sec);
    let rows = chummer_core::tree::flatten(&tree, &|_| true);
    let at = |n: &str| rows.iter().find(|r| matches!(&r.node.value, chummer_core::tree::Entry::Item { el, .. } if el.get("name") == n)).map(|r| r.depth);
    assert_eq!(at("Ares Predator V"), at("Custom Heavy Pistol").map(|d| d + 1));
    drop(tree);
    // Out again, and back in.
    s.apply(engine(), Command::MoveItem { item: gun.clone(), to: Dest::Top }).unwrap();
    let w = get(&s);
    assert!(!linked::is_placed(&w) && w.get_bool("cyberware") != Some(true) && w.get("parentid").is_empty());
    assert!(!accessories(s.ch(), "Ares Predator V").iter().any(|a| a == "Cyberimplanted" || a == "External Clip Port"));
    s.apply(engine(), Command::MoveItem { item: gun.clone(), to: Dest::Item(ware.clone()) }).unwrap();
    assert!(accessories(s.ch(), "Ares Predator V").contains(&"External Clip Port".to_owned()), "{port}");
    // The implant goes, the gun stays.
    s.apply(engine(), Command::DeleteItem { guid: ware }).unwrap();
    assert!(!linked::is_placed(&get(&s)));
}

/// What else holds things: a gun in a holster (not an implant), a drug in
/// a cybergland, nanoware in its hive, a synthlink in an instrument.
#[test]
fn other_holders_take_what_the_books_say() {
    let mut s = session();
    let arm = buy(&mut s, "cyberware", "Obvious Full Arm", None);
    let holster = buy(&mut s, "cyberware", "Cyber Holster", Some(&arm));
    let gun = buy(&mut s, "weapon", "Ares Predator V", Some(&holster));
    assert!(edit::find(s.ch(), &gun).unwrap().get_bool("cyberware") != Some(true));
    assert!(!accessories(s.ch(), "Ares Predator V").contains(&"Cyberimplanted".to_owned()));
    let gland = buy(&mut s, "cyberware", "Cybergland", None);
    buy(&mut s, "gear", "Jazz", Some(&gland));
    let hive = buy(&mut s, "cyberware", "Nanohive, Hard", None);
    buy(&mut s, "cyberware", "Markers", Some(&hive));
    let guitar = buy(&mut s, "gear", "Simple Instrument", None);
    buy(&mut s, "gear", "External Synthlink", Some(&guitar));
    assert!(try_buy(&mut s, "gear", "Medkit", Some(&guitar)).is_err());
}
