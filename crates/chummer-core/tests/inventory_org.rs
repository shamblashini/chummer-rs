//! Inventory organisation (docs/design/inventory-organisation.md):
//! containers, order, loadouts, a rigger's racks.

use chummer_core::chargen::{self, NewCharacter, Priorities};
use chummer_core::character::Character;
use chummer_core::command::{Command, RecordRef, Session};
use chummer_core::engine::Engine;
use chummer_core::items::{dock, edit, loadout, Purchase};

const STANDARD: &str = "223a11ff-80e0-428b-89a9-6ef1c243b8b6";

fn engine() -> &'static Engine {
    static E: std::sync::OnceLock<Engine> = std::sync::OnceLock::new();
    E.get_or_init(|| Engine::load().unwrap())
}

fn session() -> Session {
    let spec = NewCharacter { settings_id: STANDARD.into(), metatype: "Human".into(), metavariant: None, priorities: Priorities(['D', 'E', 'A', 'B', 'C']), talent: "Mundane".into(), talent_skills: Vec::new(), name: "Holder".into() };
    Session::with_seed(chargen::create(engine(), &spec).unwrap(), 7)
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

fn buy(s: &mut Session, tag: &str, name: &str, parent: Option<&str>) -> String {
    let before = guids(s.ch());
    let purchase = Purchase { rating: 1, qty: 1.0, parent: parent.map(str::to_owned), cost_multiplier: 1.0, ..Default::default() };
    s.apply(engine(), Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase }).unwrap_or_else(|e| panic!("buying {name}: {}", e.reason));
    let new: Vec<String> = guids(s.ch()).into_iter().filter(|g| !before.contains(g)).collect();
    new.iter().find(|g| edit::parent(s.ch(), g).is_none_or(|p| !new.contains(&p.get("guid")))).cloned().unwrap()
}

/// A bought backpack holds items once marked so, counting them against
/// its capacity; it lets go of the mark only when empty. Armor takes
/// only what fits its capacity.
#[test]
fn a_backpack_holds_items() {
    let mut s = session();
    let bag = buy(&mut s, "gear", "Backpack (Good)", None);
    s.apply(engine(), Command::SetHoldsItems { guid: bag.clone(), on: true, capacity: Some(2) }).unwrap();
    let kit = buy(&mut s, "gear", "Medkit", None);
    s.apply(engine(), Command::MoveItem { item: kit, to: chummer_core::items::place::Dest::Item(bag.clone()) }).unwrap();
    assert_eq!(edit::capacity(s.ch(), &bag), Some((1.0, 2.0)));
    assert!(s.apply(engine(), Command::SetHoldsItems { guid: bag.clone(), on: false, capacity: None }).is_err(), "not while it holds a medkit");
    let jacket = buy(&mut s, "armor", "Armor Jacket", None);
    let torch = buy(&mut s, "gear", "Flashlight", None);
    assert!(s.apply(engine(), Command::MoveItem { item: torch, to: chummer_core::items::place::Dest::Item(jacket) }).is_err(), "a torch is not an armor upgrade");
}

/// Reordering moves the item in its list and numbers the sort order.
#[test]
fn reorder_moves_an_item_among_its_siblings() {
    let mut s = session();
    let a = buy(&mut s, "gear", "Medkit", None);
    let b = buy(&mut s, "gear", "Flashlight", None);
    s.apply(engine(), Command::ReorderItem { item: b.clone(), before: Some(a.clone()) }).unwrap();
    let order: Vec<String> = s.ch().items("gears", "gear").iter().map(|g| g.get("guid")).filter(|g| *g == a || *g == b).collect();
    assert_eq!(order, [b.clone(), a.clone()]);
    assert!(edit::find(s.ch(), &a).unwrap().get_i32("sortorder").unwrap() > edit::find(s.ch(), &b).unwrap().get_i32("sortorder").unwrap());
}

/// A loadout remembers what is equipped; applying another switches armor
/// (and so the sheet); equipping while one is active changes it; an item
/// it does not name keeps its state.
#[test]
fn loadouts_switch_what_is_equipped() {
    let mut s = session();
    let jacket = buy(&mut s, "armor", "Armor Jacket", None);
    s.apply(engine(), Command::SaveLoadout { name: "Heavy".into() }).unwrap();
    let heavy = loadout::active(s.ch()).unwrap();
    s.apply(engine(), Command::SaveLoadout { name: "Street".into() }).unwrap();
    let street = loadout::active(s.ch()).unwrap();
    s.apply(engine(), Command::SetItemEquipped { guid: jacket.clone(), on: false }).unwrap();
    assert_eq!(loadout::state_of(s.ch(), &jacket), Some(false), "the active loadout follows");
    let kit = buy(&mut s, "gear", "Medkit", None);
    s.apply(engine(), Command::ApplyLoadout { loadout: heavy.clone() }).unwrap();
    let eq = |s: &Session, g: &str| edit::find(s.ch(), g).unwrap().get_bool("equipped").unwrap_or(true);
    assert!(eq(&s, &jacket) && eq(&s, &kit), "Heavy wears the jacket; the medkit keeps its state");
    s.apply(engine(), Command::ApplyLoadout { loadout: street }).unwrap();
    assert!(!eq(&s, &jacket));
    s.apply(engine(), Command::RemoveLoadout { loadout: heavy }).unwrap();
    assert_eq!(loadout::list(s.ch()).len(), 1);
}

/// A drone goes in a rack its size or larger, one per rack, and home
/// again; launched, its rack stays its.
#[test]
fn drones_ride_in_racks_their_size() {
    let mut s = session();
    let van = buy(&mut s, "vehicle", "Chrysler-Nissan Bobcat", None);
    let racks = dock::racks(s.ch(), &van);
    assert!(racks.len() >= 2, "{racks:?}");
    let small = racks.iter().find(|r| dock::SIZES[r.size] == "Small").unwrap().guid.clone();
    let micro = racks.iter().find(|r| dock::SIZES[r.size] == "Micro").unwrap().guid.clone();
    let dog = buy(&mut s, "vehicle", "Ares Cheetah (Medium)", None);
    let snake = buy(&mut s, "vehicle", "Festo Sewer Snake (Small)", None);
    assert!(s.apply(engine(), Command::DockDrone { drone: snake.clone(), dock: Some(micro) }).is_err(), "too small");
    assert!(s.apply(engine(), Command::DockDrone { drone: dog.clone(), dock: Some(small.clone()) }).is_err(), "a medium drone in a small rack");
    s.apply(engine(), Command::DockDrone { drone: snake.clone(), dock: Some(small.clone()) }).unwrap();
    assert_eq!(dock::dock_of(s.ch(), &snake).map(|d| d.2), Some(Some(small.clone())));
    s.apply(engine(), Command::SetDroneDeployed { drone: snake.clone(), out: true }).unwrap();
    assert!(dock::racks(s.ch(), &van).iter().any(|r| r.guid == small && r.out));
    s.apply(engine(), Command::DockDrone { drone: snake.clone(), dock: None }).unwrap();
    assert!(dock::dock_of(s.ch(), &snake).is_none());
}
