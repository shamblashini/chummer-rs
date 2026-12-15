//! Commands check what they are asked to do: in career mode nothing can be
//! bought for less than it is worth or sold for more than was paid, and
//! the placement and range rules hold whoever sends the command (the
//! authority server runs the same commands as the GUI).

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use chummer_core::career::ManualExpense;
use chummer_core::character::Character;
use chummer_core::command::{self, Command, Envelope, RecordRef};
use chummer_core::engine::Engine;
use chummer_core::items::{edit, Purchase};
use chummer_core::xml::Element;

fn load(name: &str) -> Character {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(format!("{name}.chum5"));
    Character::load(&p).unwrap()
}

fn engine() -> Engine {
    Engine::load().unwrap()
}

/// Apply a command with a fresh seed each time.
fn run(ch: &mut Character, e: &Engine, cmd: Command) -> Result<String, String> {
    static SEED: AtomicU64 = AtomicU64::new(1);
    let seed = SEED.fetch_add(1, Ordering::Relaxed);
    command::apply(ch, e, &Envelope::new(cmd, seed, 1_700_000_000_000, "test")).map(|a| a.message.unwrap_or(a.description)).map_err(|r| r.reason)
}

fn guids(e: &Element, out: &mut Vec<String>) {
    if edit::is_item(e) {
        out.push(e.get("guid"));
    }
    for c in e.elements() {
        guids(c, out);
    }
}

fn all_guids(ch: &Character) -> Vec<String> {
    let mut v = Vec::new();
    guids(&ch.doc, &mut v);
    v
}

/// Add an item; the guid of the new item when it was added.
fn add(ch: &mut Character, e: &Engine, tag: &str, name: &str, p: Purchase) -> Result<String, String> {
    let before = all_guids(ch);
    let msg = run(ch, e, Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase: p })?;
    all_guids(ch).into_iter().find(|g| !before.contains(g)).ok_or(msg)
}

fn one() -> Purchase {
    Purchase { qty: 1.0, cost_multiplier: 1.0, ..Default::default() }
}

fn into(parent: &str) -> Purchase {
    Purchase { parent: Some(parent.to_owned()), ..one() }
}

/// A career character with plenty of nuyen and karma.
fn career(e: &Engine) -> Character {
    let mut ch = load("Soma (Career)");
    assert!(ch.created);
    let m = ManualExpense { amount: 1_000_000.0, reason: "Run".into(), ..Default::default() };
    run(&mut ch, e, Command::ManualExpense { karma: false, gain: true, expense: m }).unwrap();
    let m = ManualExpense { amount: 500.0, reason: "Run".into(), ..Default::default() };
    run(&mut ch, e, Command::ManualExpense { karma: true, gain: true, expense: m }).unwrap();
    ch
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

// ---------------------------------------------------------------------------
// Vehicle mods and weapon mounts
// ---------------------------------------------------------------------------

#[test]
fn a_vehicle_mod_priced_by_the_vehicle_costs_what_it_adds_to_the_vehicle() {
    let e = engine();
    let mut ch = career(&e);
    let v = add(&mut ch, &e, "vehicle", "Dodge Scoot (Scooter)", one()).unwrap();
    let value_before = edit::total_cost(&ch, &e.store, &v);
    let nuyen = ch.nuyen;
    // Gecko Tips cost `1000 + 4000*number(Body >= 4)`.
    let m = add(&mut ch, &e, "mod", "Gecko Tips", into(&v)).unwrap();
    let paid = nuyen - ch.nuyen;
    let added = edit::total_cost(&ch, &e.store, &v) - value_before;
    assert!(paid > 0.0, "the mod was free");
    assert!(close(paid, added), "paid {paid}, the vehicle's value grew by {added}");
    assert!(close(edit::total_cost(&ch, &e.store, &m), paid));
    assert!(close(edit::sale_value(&ch, &e.store, &m, 1.0), paid));
}

#[test]
fn a_weapon_mount_bought_in_career_mode_is_paid_for() {
    let e = engine();
    let mut ch = career(&e);
    let v = add(&mut ch, &e, "vehicle", "Ford Americar (Sedan)", one()).unwrap();
    let value_before = edit::total_cost(&ch, &e.store, &v);
    let nuyen = ch.nuyen;
    run(&mut ch, &e, Command::AddWeaponMount { vehicle: v.clone(), size: "Standard [SR5]".into() }).unwrap();
    let paid = nuyen - ch.nuyen;
    let added = edit::total_cost(&ch, &e.store, &v) - value_before;
    assert!(paid > 0.0);
    assert!(close(paid, added), "paid {paid}, the vehicle's value grew by {added}");
}

// ---------------------------------------------------------------------------
// Plugins in a stack
// ---------------------------------------------------------------------------

#[test]
fn a_plugin_bought_into_a_stack_is_paid_for_every_unit_of_the_stack() {
    let e = engine();
    let mut ch = career(&e);
    let start = ch.nuyen;
    let jazz = add(&mut ch, &e, "gear", "Jazz", Purchase { qty: 100.0, ..one() }).unwrap();
    let value_before = edit::total_cost(&ch, &e.store, &jazz);
    let nuyen = ch.nuyen;
    let grade = add(&mut ch, &e, "gear", "Pharmaceutical", into(&jazz)).unwrap();
    let paid = nuyen - ch.nuyen;
    let added = edit::total_cost(&ch, &e.store, &jazz) - value_before;
    assert!(paid > 0.0);
    assert!(close(paid, added), "paid {paid}, the stack's value grew by {added}");
    assert!(close(edit::sale_value(&ch, &e.store, &grade, 1.0), paid), "selling the plugin returns what it cost");
    run(&mut ch, &e, Command::SellItem { guid: jazz, fraction: 1.0 }).unwrap();
    assert!(close(ch.nuyen, start), "buying and selling at full price comes out even");
}

#[test]
fn moving_a_plugin_that_would_change_its_value_is_refused_in_career_mode() {
    let e = engine();
    let mut ch = career(&e);
    let cheap = add(&mut ch, &e, "gear", "Jazz", one()).unwrap();
    let dear = add(&mut ch, &e, "gear", "Psyche", one()).unwrap();
    // Designer costs `Parent Cost * 5`.
    let designer = add(&mut ch, &e, "gear", "Designer", into(&cheap)).unwrap();
    let to = chummer_core::items::place::Dest::Item(dear.clone());
    let r = run(&mut ch, &e, Command::MoveItem { item: designer.clone(), to });
    assert!(r.is_err(), "the move was allowed: {r:?}");
    assert_eq!(edit::parent(&ch, &designer).map(|p| p.get("guid")), Some(cheap));
}

#[test]
fn moving_a_plugin_between_items_of_the_same_worth_is_allowed_in_career_mode() {
    let e = engine();
    let mut ch = career(&e);
    let a = add(&mut ch, &e, "gear", "Jazz", one()).unwrap();
    let b = add(&mut ch, &e, "gear", "Jazz", one()).unwrap();
    let designer = add(&mut ch, &e, "gear", "Designer", into(&a)).unwrap();
    let to = chummer_core::items::place::Dest::Item(b.clone());
    run(&mut ch, &e, Command::MoveItem { item: designer.clone(), to }).unwrap();
    assert_eq!(edit::parent(&ch, &designer).map(|p| p.get("guid")), Some(b));
}

// ---------------------------------------------------------------------------
// Undoing a purchase
// ---------------------------------------------------------------------------

/// The ledger entry whose undo names `object`.
fn entry_for(ch: &Character, object: &str) -> String {
    chummer_core::career::entries(ch).into_iter().find(|x| x.undo.as_ref().is_some_and(|u| u.object_id.eq_ignore_ascii_case(object))).map(|x| x.guid).expect("no entry for the purchase")
}

#[test]
fn a_purchase_cannot_be_undone_after_the_item_was_sold() {
    let e = engine();
    let mut ch = career(&e);
    let start = ch.nuyen;
    let jazz = add(&mut ch, &e, "gear", "Jazz", Purchase { qty: 10.0, ..one() }).unwrap();
    let entry = entry_for(&ch, &jazz);
    run(&mut ch, &e, Command::SellItem { guid: jazz, fraction: 1.0 }).unwrap();
    assert!(run(&mut ch, &e, Command::UndoExpense { entry }).is_err());
    assert!(close(ch.nuyen, start));
}

#[test]
fn an_ammunition_purchase_cannot_be_undone_after_some_of_it_was_loaded() {
    let e = engine();
    let mut ch = career(&e);
    let w = add(&mut ch, &e, "weapon", "Ares Predator V", one()).unwrap();
    let ammo = add(&mut ch, &e, "gear", "Ammo: Regular Ammo", Purchase { qty: 100.0, answer: Some("Heavy Pistols".into()), ..one() }).unwrap();
    let entry = entry_for(&ch, &ammo);
    run(&mut ch, &e, Command::Reload { weapon: w, ammo: Some(ammo), count: 15 }).unwrap();
    let nuyen = ch.nuyen;
    assert!(run(&mut ch, &e, Command::UndoExpense { entry }).is_err());
    assert!(close(ch.nuyen, nuyen));
}

#[test]
fn an_untouched_purchase_can_still_be_undone() {
    let e = engine();
    let mut ch = career(&e);
    let start = ch.nuyen;
    let jazz = add(&mut ch, &e, "gear", "Jazz", Purchase { qty: 10.0, ..one() }).unwrap();
    let entry = entry_for(&ch, &jazz);
    run(&mut ch, &e, Command::UndoExpense { entry }).unwrap();
    assert!(close(ch.nuyen, start));
    assert!(edit::find(&ch, &jazz).is_none());
}

#[test]
fn a_quality_purchase_cannot_be_undone_after_the_quality_was_removed() {
    let e = engine();
    let mut ch = career(&e);
    let karma = ch.karma;
    run(&mut ch, &e, Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: "Ambidextrous".into() }, purchase: one() }).unwrap();
    let q = ch.items("qualities", "quality").iter().find(|q| q.get("name") == "Ambidextrous").map(|q| q.get("guid")).unwrap();
    let entry = entry_for(&ch, &q);
    run(&mut ch, &e, Command::RemoveItem { container: "qualities".into(), guid: q }).unwrap();
    let after_removal = ch.karma;
    assert!(run(&mut ch, &e, Command::UndoExpense { entry }).is_err());
    assert_eq!(ch.karma, after_removal);
    assert!(ch.karma <= karma);
}

// ---------------------------------------------------------------------------
// Qualities
// ---------------------------------------------------------------------------

fn add_quality(ch: &mut Character, e: &Engine, name: &str, free: bool) -> String {
    run(ch, e, Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: name.into() }, purchase: Purchase { free, ..one() } }).unwrap();
    ch.items("qualities", "quality").iter().find(|q| q.get("name") == name).map(|q| q.get("guid")).unwrap()
}

#[test]
fn removing_a_quality_added_free_refunds_no_karma() {
    let e = engine();
    let mut ch = career(&e);
    let karma = ch.karma;
    // Latent Dracomorphosis refunds its karma when removed.
    let q = add_quality(&mut ch, &e, "Latent Dracomorphosis", true);
    assert_eq!(ch.karma, karma);
    run(&mut ch, &e, Command::RemoveItem { container: "qualities".into(), guid: q }).unwrap();
    assert_eq!(ch.karma, karma, "the free quality was refunded");
}

#[test]
fn removing_a_paid_quality_that_refunds_gives_its_karma_back() {
    let e = engine();
    let mut ch = career(&e);
    let karma = ch.karma;
    let q = add_quality(&mut ch, &e, "Latent Dracomorphosis", false);
    assert!(ch.karma < karma);
    run(&mut ch, &e, Command::RemoveItem { container: "qualities".into(), guid: q }).unwrap();
    assert_eq!(ch.karma, karma);
}
