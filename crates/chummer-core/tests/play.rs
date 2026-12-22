//! In-play tracking (`play`): Edge, ammunition, device matrix monitors,
//! the active commlink and vehicle damage. Each change survives a save
//! and reload under Chummer5a's element names.

use std::path::PathBuf;

use chummer_core::calc::{self, Rules};
use chummer_core::character::Character;
use chummer_core::data::{self, DataStore};
use chummer_core::items::{self, edit, vehicle as vcalc, Purchase};
use chummer_core::career;
use chummer_core::play::{ammo, matrix, vehicle};
use chummer_core::xml::Element;

fn fixture(name: &str) -> Character {
    Character::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

fn reload(ch: &Character) -> Character {
    Character::from_str(&ch.to_xml_string()).unwrap()
}

fn sheet(ch: &Character) -> calc::Sheet {
    calc::compute(ch, &Rules::default(), None, None)
}

fn qty(ch: &Character, guid: &str) -> Option<f64> {
    edit::find(ch, guid).and_then(|g| g.get_f64("qty"))
}

#[test]
fn edge_boxes_and_refresh() {
    let mut ch = fixture("Barrett.chum5");
    ch.doc.remove_children("edgeused");
    let total = sheet(&ch).attr("EDG");
    assert!(total >= 2, "EDG {total}");
    assert!(career::set_edge_used(&mut ch, total, 2));
    assert!(!career::set_edge_used(&mut ch, total, 2));
    assert_eq!(reload(&ch).doc.get("edgeused"), "2");
    // Clamped to the Edge total.
    assert!(career::set_edge_used(&mut ch, total, total + 5));
    assert_eq!(ch.doc.get_i32("edgeused"), Some(total));
    assert!(career::refresh_edge(&mut ch));
    assert!(!career::refresh_edge(&mut ch));
    assert_eq!(reload(&ch).doc.get("edgeused"), "0");
}

/// A character with an Ares Predator V and 50 regular rounds for it.
fn gun_and_ammo(store: &DataStore) -> (Character, String, String) {
    let mut ch = fixture("Barrett.chum5");
    let wdoc = store.doc("weapons.xml").unwrap();
    let gdoc = store.doc("gear.xml").unwrap();
    let gun = data::find(&wdoc, "weapons", "weapon", "Ares Predator V").unwrap();
    let w = items::add("weapon", &mut ch, store, gun, &Purchase::default()).unwrap();
    let rec = data::find(&gdoc, "gears", "gear", "Ammo: Regular Ammo").unwrap();
    let a = items::add("gear", &mut ch, store, rec, &Purchase { qty: 50.0, answer: Some("Heavy Pistols".into()), ..Default::default() }).unwrap();
    (ch, w, a)
}

#[test]
fn reload_fire_and_unload() {
    let store = DataStore::discover().unwrap();
    let (mut ch, w, a) = gun_and_ammo(&store);
    assert_eq!(qty(&ch, &a), Some(50.0));
    let wel = edit::find(&ch, &w).unwrap().clone();
    assert_eq!(ammo::reload_counts(&ch, &wel), vec!["15".to_owned()]);
    assert_eq!(ammo::clips(&wel).len(), 1);
    assert_eq!(ammo::remaining(&wel), 0);
    let choices = ammo::reloadable(&ch, Some(&store), &w);
    assert_eq!(choices.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), vec![a.as_str()]);

    // Reloading splits 15 rounds off the stack.
    ammo::reload(&mut ch, &w, Some(&a), 15).unwrap();
    assert_eq!(qty(&ch, &a), Some(35.0));
    let wel = edit::find(&ch, &w).unwrap().clone();
    assert_eq!(ammo::remaining(&wel), 15);
    let loaded = ammo::loaded(&ch, &wel).unwrap().get("guid");
    assert_ne!(loaded, a);
    assert_eq!(qty(&ch, &loaded), Some(15.0));
    // Loaded rounds are not offered again.
    assert_eq!(ammo::reloadable(&ch, Some(&store), &w).len(), 1);

    // Semi-automatic: single shots and short bursts, no full auto.
    assert!(ammo::allows(&ch, &wel, ammo::FireMode::SingleShot));
    assert!(ammo::allows(&ch, &wel, ammo::FireMode::ShortBurst));
    assert!(!ammo::allows(&ch, &wel, ammo::FireMode::FullBurst));
    assert_eq!(ammo::fire(&mut ch, &w, ammo::FireMode::ShortBurst), ammo::Fired::Fired(3));
    assert_eq!(ammo::fire(&mut ch, &w, ammo::FireMode::SingleShot), ammo::Fired::Fired(1));
    assert_eq!(qty(&ch, &loaded), Some(11.0));

    // Saved as Chummer does: <clips><clip><count/><location/><id/>.
    let mut back = reload(&ch);
    let wel = edit::find(&back, &w).unwrap();
    let clip = wel.child("clips").unwrap().child("clip").unwrap();
    let names: Vec<&str> = clip.elements().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["count", "location", "id"]);
    assert_eq!(clip.get("count"), "11");
    assert_eq!(clip.get("location"), "loaded");
    assert_eq!(clip.get("id"), loaded);
    let pos = |n: &str| wel.elements().position(|e| e.name == n).unwrap();
    assert_eq!(pos("clips"), pos("activeammoslot") + 1);
    assert_eq!(ammo::remaining(wel), 11);

    // Not enough for a long burst: Chummer asks first; nothing is used yet.
    ammo::set_remaining(&mut back, &w, 4);
    assert_eq!(ammo::fire(&mut back, &w, ammo::FireMode::LongBurst), ammo::Fired::Confirm("Not enough Ammunition. Treat as shortened Long Burst?"));
    assert_eq!(ammo::remaining(edit::find(&back, &w).unwrap()), 4);
    // Firing the last rounds deletes the loaded gear.
    ammo::set_remaining(&mut back, &w, 0);
    assert!(edit::find(&back, &loaded).is_none());
    assert!(edit::find(&back, &w).unwrap().child("clips").is_none());
    assert_eq!(ammo::fire(&mut back, &w, ammo::FireMode::SingleShot), ammo::Fired::OutOfAmmo);

    // Unloading puts the rounds back on the identical stack.
    assert!(ammo::unload(&mut ch, &w));
    assert!(edit::find(&ch, &loaded).is_none());
    assert_eq!(qty(&ch, &a), Some(46.0));
    assert_eq!(ammo::remaining(edit::find(&ch, &w).unwrap()), 0);
}

#[test]
fn topping_up_and_switching_clips() {
    let store = DataStore::discover().unwrap();
    let (mut ch, w, a) = gun_and_ammo(&store);
    ammo::reload(&mut ch, &w, Some(&a), 15).unwrap();
    ammo::fire(&mut ch, &w, ammo::FireMode::ShortBurst);
    let loaded = ammo::loaded(&ch, edit::find(&ch, &w).unwrap()).unwrap().get("guid");
    // Same ammunition: the loaded gear is topped up from the stack.
    ammo::reload(&mut ch, &w, Some(&a), 15).unwrap();
    assert_eq!(qty(&ch, &loaded), Some(15.0));
    assert_eq!(qty(&ch, &a), Some(32.0));
    assert_eq!(ammo::remaining(edit::find(&ch, &w).unwrap()), 15);

    // A second slot (as an accessory would add) keeps its position.
    items::find_by_guid_mut(&mut ch.doc, &w).unwrap().set_child_text("ammoslots", "2");
    assert!(ammo::set_active_slot(&mut ch, &w, 2));
    ammo::reload(&mut ch, &w, Some(&a), 10).unwrap();
    let back = reload(&ch);
    let wel = edit::find(&back, &w).unwrap();
    let cs = ammo::clips(wel);
    assert_eq!(cs.iter().map(|c| c.count).collect::<Vec<_>>(), vec![15, 10]);
    assert_eq!(ammo::active_slot(wel), 2);
    assert_eq!(qty(&back, &a), Some(22.0));
}

#[test]
fn charges_for_weapons_without_ammunition() {
    let store = DataStore::discover().unwrap();
    let (mut ch, w, _) = gun_and_ammo(&store);
    items::find_by_guid_mut(&mut ch.doc, &w).unwrap().set_child_text("requireammo", "False");
    assert!(ammo::reloadable(&ch, Some(&store), &w).is_empty());
    assert!(ammo::set_charges(&mut ch, &w, 40));
    assert_eq!(ammo::remaining(edit::find(&ch, &w).unwrap()), 15);
    assert_eq!(ammo::fire(&mut ch, &w, ammo::FireMode::SingleShot), ammo::Fired::Fired(1));
    let back = reload(&ch);
    let wel = edit::find(&back, &w).unwrap();
    assert_eq!(ammo::remaining(wel), 14);
    assert_eq!(wel.child("clips").unwrap().child("clip").unwrap().get("id"), ammo::EMPTY_GUID);
}

fn add_gear(ch: &mut Character, store: &DataStore, name: &str) -> String {
    let gdoc = store.doc("gear.xml").unwrap();
    let rec = data::find(&gdoc, "gears", "gear", name).unwrap();
    items::add("gear", ch, store, rec, &Purchase::default()).unwrap()
}

#[test]
fn commlink_matrix_monitor_and_active_commlink() {
    let store = DataStore::discover().unwrap();
    let mut ch = fixture("Barrett.chum5");
    let ikon = add_gear(&mut ch, &store, "Hermes Ikon");
    let avalon = add_gear(&mut ch, &store, "Transys Avalon");
    let e = edit::find(&ch, &ikon).unwrap().clone();
    assert!(matrix::is_commlink(&e));
    assert!(matrix::has_matrix(&e));
    assert_eq!(matrix::total(&e, "Device Rating"), 5);
    assert_eq!(matrix::total(&e, "Data Processing"), 5);
    assert_eq!(matrix::total(&e, "Attack"), 0);
    // 8 + ⌈5 / 2⌉.
    assert_eq!(matrix::condition_monitor(&e), 11);

    assert!(matrix::set_filled(&mut ch, &ikon, 4));
    assert!(matrix::set_filled(&mut ch, &avalon, 99));
    let back = reload(&ch);
    assert_eq!(matrix::filled(edit::find(&back, &ikon).unwrap()), 4);
    // Clamped to the Avalon's 8 + 3 boxes.
    assert_eq!(matrix::filled(edit::find(&back, &avalon).unwrap()), 11);

    let active = |ch: &Character| {
        let mut v = Vec::new();
        ch.doc.descendants("active", &mut v);
        v.iter().filter(|e| e.text() == "True").count()
    };
    matrix::set_active(&mut ch, &ikon, true);
    matrix::set_active(&mut ch, &avalon, true);
    assert_eq!(active(&ch), 1);
    let back = reload(&ch);
    assert_eq!(matrix::active_commlink(&back).map(|c| c.get("guid")), Some(avalon.clone()));
    // Matrix initiative uses the active commlink's Data Processing.
    let s = sheet(&back);
    let int = s.attr("INT");
    assert_eq!(s.matrix_cold_initiative - s.wound_modifier, int + 6 + back.improvements.val_int("MatrixInitiative", None));
    matrix::set_active(&mut ch, &avalon, false);
    assert!(matrix::active_commlink(&ch).is_none());
    // Only devices that can form a persona can be active.
    let other = add_gear(&mut ch, &store, "Ammo: Regular Ammo");
    assert!(!matrix::set_active(&mut ch, &other, true));
}

fn vehicle_rec<'a>(doc: &'a Element, pred: impl Fn(&Element) -> bool) -> data::Record<'a> {
    data::records(doc, "vehicles", "vehicle").into_iter().find(|r| pred(r.el())).unwrap()
}

#[test]
fn vehicle_and_drone_damage() {
    let store = DataStore::discover().unwrap();
    let vdoc = store.doc("vehicles.xml").unwrap();
    let mut ch = fixture("Barrett.chum5");
    let car = items::add("vehicle", &mut ch, &store, data::find(&vdoc, "vehicles", "vehicle", "GMC Bulldog Step-Van (Van)").unwrap(), &Purchase::default()).unwrap();
    let drone = items::add("vehicle", &mut ch, &store, vehicle_rec(&vdoc, |e| e.get("category") == "Drones: Small"), &Purchase::default()).unwrap();
    let rules = vcalc::VehicleRules::default();
    for (g, base) in [(&car, 12), (&drone, 6)] {
        let v = edit::find(&ch, g).unwrap();
        let body = vcalc::stats(v).body;
        assert_eq!(vehicle::condition_monitor(v, &rules), base + (body + 1) / 2, "{}", v.get("name"));
        assert_eq!(matrix::condition_monitor(v), 8 + (vcalc::stats(v).device_rating + 1) / 2);
    }
    assert!(vehicle::set_filled(&mut ch, &car, 3, &rules));
    assert!(!vehicle::set_filled(&mut ch, &car, 3, &rules));
    assert!(vehicle::set_filled(&mut ch, &drone, 100, &rules));
    assert!(matrix::set_filled(&mut ch, &drone, 2));
    let back = reload(&ch);
    assert_eq!(edit::find(&back, &car).unwrap().get("physicalcmfilled"), "3");
    let d = edit::find(&back, &drone).unwrap();
    assert_eq!(vehicle::filled(d), vehicle::condition_monitor(d, &rules));
    assert_eq!(d.get("matrixcmfilled"), "2");
}

#[test]
fn ware_device_rating_comes_from_the_grade_data() {
    // LB-31: the grade's <devicerating> (SR5 p. 234); bioware grades have 0.
    let ware = |grade: &str, source: &str| {
        chummer_core::xml::parse(&format!("<cyberware><name>Test</name><grade>{grade}</grade><improvementsource>{source}</improvementsource></cyberware>")).unwrap()
    };
    assert_eq!(matrix::total(&ware("Standard", "Cyberware"), "Device Rating"), 2);
    assert_eq!(matrix::total(&ware("Betaware", "Cyberware"), "Device Rating"), 4);
    assert_eq!(matrix::total(&ware("Gammaware (Adapsin)", "Cyberware"), "Device Rating"), 6);
    assert_eq!(matrix::total(&ware("Betaware", "Bioware"), "Device Rating"), 0);
    assert_eq!(matrix::total(&ware("Standard", "Bioware"), "Device Rating"), 0);
}

/// Shotgun choke (`play::choke`, `Command::SetChoke`): which weapons have
/// one, setting and clearing it, undo, and a save and reload.
#[test]
fn shotgun_choke_is_set_undone_and_saved() {
    use chummer_core::command::{Command, Session};
    use chummer_core::play::choke::{self, Choke};
    let store = DataStore::discover().unwrap();
    let engine = chummer_core::engine::Engine::load().unwrap();
    let mut ch = fixture("Barrett.chum5");
    let wdoc = store.doc("weapons.xml").unwrap();
    let mut add = |name: &str| items::add("weapon", &mut ch, &store, data::find(&wdoc, "weapons", "weapon", name).unwrap(), &Purchase::default()).unwrap();
    let shotgun = add("Remington 990");
    let sweeper = add("Remington Roomsweeper");
    let pistol = add("Ares Predator V");
    let has = |ch: &Character, g: &str| choke::has_choke(edit::find(ch, g).unwrap());
    assert!(has(&ch, &shotgun) && has(&ch, &sweeper));
    assert!(!has(&ch, &pistol));
    let get = |ch: &Character, g: &str| choke::choke(edit::find(ch, g).unwrap());
    assert_eq!(get(&ch, &shotgun), None, "not set: slugs");

    let mut s = Session::with_seed(ch, 3);
    s.apply(&engine, Command::SetChoke { weapon: shotgun.clone(), choke: Some(Choke::Medium) }).unwrap();
    assert_eq!(get(s.ch(), &shotgun), Some(Choke::Medium));
    assert_eq!(edit::find(s.ch(), &shotgun).unwrap().get("choke"), "Medium");
    assert_eq!(get(&reload(s.ch()), &shotgun), Some(Choke::Medium), "saved in the file");
    // A pistol has no choke: nothing changes.
    let before = s.ch().to_xml_string();
    let _ = s.apply(&engine, Command::SetChoke { weapon: pistol.clone(), choke: Some(Choke::Wide) });
    assert_eq!(s.ch().to_xml_string(), before);
    assert_eq!(edit::find(s.ch(), &pistol).unwrap().get("choke"), "");
    assert!(s.undo().is_some());
    assert_eq!(get(s.ch(), &shotgun), None, "undo clears it again");
    s.apply(&engine, Command::SetChoke { weapon: sweeper.clone(), choke: Some(Choke::Wide) }).unwrap();
    s.apply(&engine, Command::SetChoke { weapon: sweeper.clone(), choke: None }).unwrap();
    assert_eq!(get(s.ch(), &sweeper), None);
    assert!(!s.ch().to_xml_string().contains("<choke>"), "cleared: no element left");
}

/// Sustained spells (`play::sustain`, SR5 p. 281): −2 dice on every pool
/// per spell, once (wounds were counted twice in roll targets and attack
/// plans); released, the dice come back. Only Sustained spells, and a
/// focus only when one can hold it.
#[test]
fn sustained_spells_cost_dice_once() {
    use chummer_core::command::{Command, Session};
    use chummer_core::play::sustain;
    let engine = chummer_core::engine::Engine::load().unwrap();
    let mut s = Session::new(fixture("Munin_Career.chum5"));
    let spell = |s: &Session, n: &str| s.ch().items("spells", "spell").into_iter().find(|x| x.get("name") == n).unwrap().get("guid");
    let pistols = |sh: &calc::Sheet| sh.skills.iter().find(|x| x.name == "Pistols").unwrap().pool;
    let target = |s: &Session, sh: &calc::Sheet| chummer_core::roll_targets::resolve(s.ch(), sh, "skill:Pistols").unwrap().pool;
    let attr = |s: &Session, sh: &calc::Sheet| chummer_core::roll_targets::resolve(s.ch(), sh, "attr:AGI").unwrap().pool;
    let before = engine.sheet(s.ch());
    assert_eq!(target(&s, &before), pistols(&before), "a skill's target is its pool");

    let inv = spell(&s, "Invisibility");
    s.apply(&engine, Command::SustainSpell { spell: inv.clone(), force: 4, focus: None }).unwrap();
    let on = engine.sheet(s.ch());
    assert_eq!(on.sustain_modifier, -sustain::PENALTY);
    assert_eq!(on.sustained.len(), 1);
    assert_eq!((on.sustained[0].name.as_str(), on.sustained[0].force), ("Invisibility", 4));
    assert_eq!(pistols(&on), pistols(&before) - 2);
    assert_eq!(target(&s, &on), pistols(&on), "counted once");
    assert_eq!(attr(&s, &on), attr(&s, &before) - 2);
    // A second one: cumulative.
    let shape = spell(&s, "Shapechange");
    s.apply(&engine, Command::SustainSpell { spell: shape, force: 2, focus: None }).unwrap();
    assert_eq!(engine.sheet(s.ch()).sustain_modifier, -4);
    // Wounds too, once.
    s.apply(&engine, Command::SetStunDamage { filled: 6 }).unwrap();
    let hurt = engine.sheet(s.ch());
    assert_eq!(target(&s, &hurt), pistols(&hurt));
    assert_eq!(pistols(&hurt), pistols(&before) - 4 + hurt.wound_modifier.min(0));
    // Not sustained: refused; no focus here: refused.
    let bolt = spell(&s, "Lightning Bolt");
    assert!(s.apply(&engine, Command::SustainSpell { spell: bolt, force: 3, focus: None }).is_err());
    assert!(s.apply(&engine, Command::SustainSpell { spell: inv.clone(), force: 3, focus: Some("nope".into()) }).is_err());
    // Released: the dice come back.
    let entry = engine.sheet(s.ch()).sustained[0].guid.clone();
    s.apply(&engine, Command::ReleaseSpell { entry: entry.clone() }).unwrap();
    assert_eq!(engine.sheet(s.ch()).sustain_modifier, -2);
    assert!(s.apply(&engine, Command::ReleaseSpell { entry }).is_err());
    // A bonded sustaining focus of the spell's category holds it: no dice.
    let p = Purchase { qty: 1.0, rating: 4, cost_multiplier: 1.0, free: true, ..Default::default() };
    s.apply(&engine, Command::AddItem { tag: "gear".into(), record: chummer_core::command::RecordRef { id: String::new(), name: "Sustaining Focus, Illusion".into() }, purchase: p }).unwrap();
    let focus = s.ch().items("gears", "gear").into_iter().find(|g| g.get("name") == "Sustaining Focus, Illusion").unwrap().get("guid");
    let karma = chummer_core::career::ManualExpense { amount: 20.0, reason: "Run".into(), date: None, refund: false, force_career_visible: false, exchange: false };
    s.apply(&engine, Command::ManualExpense { karma: true, gain: true, expense: karma }).unwrap();
    s.apply(&engine, Command::BindFocus { gear: focus.clone() }).unwrap();
    let inv_el = s.ch().items("spells", "spell").into_iter().find(|x| x.get("guid") == inv).unwrap().clone();
    assert_eq!(sustain::foci_for(s.ch(), &inv_el, 4).len(), 1);
    assert!(sustain::foci_for(s.ch(), &inv_el, 5).is_empty(), "Force above the focus's");
    s.apply(&engine, Command::SustainSpell { spell: inv.clone(), force: 4, focus: Some(focus.clone()) }).unwrap();
    assert_eq!(engine.sheet(s.ch()).sustain_modifier, -2, "the focus holds it");
    assert!(sustain::foci_for(s.ch(), &inv_el, 4).is_empty(), "busy now");
    // Saved and read back.
    let back = reload(s.ch());
    assert_eq!(sustain::list(&back).len(), 2);
}

/// Focused Concentration (SR5 p. 74): one sustained spell with a Force
/// up to the quality's rating is free, the highest such; soak loses the
/// sustained spells' dice too (not wounds); a note says on whom.
#[test]
fn focused_concentration_frees_one_spell() {
    use chummer_core::command::{Command, RecordRef, Session};
    use chummer_core::play::sustain;
    let engine = chummer_core::engine::Engine::load().unwrap();
    let mut s = Session::new(fixture("Munin_Career.chum5"));
    let spell = |s: &Session, n: &str| s.ch().items("spells", "spell").into_iter().find(|x| x.get("name") == n).unwrap().get("guid");
    let soak = |s: &Session, sh: &calc::Sheet| chummer_core::roll_targets::resolve(s.ch(), sh, "test:soak").unwrap().pool;
    let soak0 = soak(&s, &engine.sheet(s.ch()));
    let (inv, shape) = (spell(&s, "Invisibility"), spell(&s, "Shapechange"));
    s.apply(&engine, Command::SustainSpell { spell: inv.clone(), force: 5, focus: None }).unwrap();
    s.apply(&engine, Command::SustainSpell { spell: shape.clone(), force: 2, focus: None }).unwrap();
    let sh = engine.sheet(s.ch());
    assert_eq!(sh.sustain_modifier, -4);
    assert_eq!(soak(&s, &sh), soak0 - 4, "soak loses them too");
    // Rating 3.
    let p = Purchase { qty: 1.0, rating: 3, cost_multiplier: 1.0, free: true, ..Default::default() };
    s.apply(&engine, Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: sustain::CONCENTRATION.into() }, purchase: p }).unwrap();
    assert_eq!(sustain::concentration(s.ch()), 3);
    let l = sustain::list(s.ch());
    let free: Vec<&str> = l.iter().filter(|x| x.concentration).map(|x| x.name.as_str()).collect();
    assert_eq!(free, ["Shapechange"], "Force 5 is above the rating");
    assert_eq!(engine.sheet(s.ch()).sustain_modifier, -2);
    // A Force 3 one: the highest that qualifies is free now.
    s.apply(&engine, Command::SustainSpell { spell: inv.clone(), force: 3, focus: None }).unwrap();
    let l = sustain::list(s.ch());
    assert_eq!(l.iter().filter(|x| x.concentration).map(|x| x.force).collect::<Vec<_>>(), [3]);
    assert_eq!(engine.sheet(s.ch()).sustain_modifier, -4);
    // On whom: saved with the entry, one undo step while typing.
    let e = l[0].guid.clone();
    s.apply(&engine, Command::SetSustainedNote { entry: e.clone(), note: "Sam".into() }).unwrap();
    s.apply(&engine, Command::SetSustainedNote { entry: e.clone(), note: "Samantha".into() }).unwrap();
    assert_eq!(sustain::list(&reload(s.ch()))[0].note, "Samantha");
}
