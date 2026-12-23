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

fn take_quality(ch: &mut Character, e: &Engine, name: &str, rating: i32) -> Result<String, String> {
    run(ch, e, Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: name.into() }, purchase: Purchase { rating, ..one() } })
}

fn copies(ch: &Character, name: &str) -> usize {
    ch.items("qualities", "quality").iter().filter(|q| q.get("name") == name).count()
}

#[test]
fn a_quality_needs_its_requirements_and_a_copy_left_in_career_mode() {
    let e = engine();
    let mut ch = career(&e);
    // Soma is an adept: Magician is forbidden with Adept, and Technomancer
    // with magic.
    for q in ["Magician", "Technomancer"] {
        let karma = ch.karma;
        assert!(take_quality(&mut ch, &e, q, 0).is_err(), "{q} taken");
        assert_eq!((copies(&ch, q), ch.karma), (0, karma));
    }
    // No <limit> number: one copy.
    take_quality(&mut ch, &e, "Ambidextrous", 0).unwrap();
    let karma = ch.karma;
    assert!(take_quality(&mut ch, &e, "Ambidextrous", 0).is_err());
    assert_eq!((copies(&ch, "Ambidextrous"), ch.karma), (1, karma));
    // Levels: up to the limit (3), not past it.
    take_quality(&mut ch, &e, "Will to Live", 2).unwrap();
    take_quality(&mut ch, &e, "Will to Live", 9).unwrap();
    assert_eq!(copies(&ch, "Will to Live"), 3);
    assert!(take_quality(&mut ch, &e, "Will to Live", 0).is_err());
    assert_eq!(copies(&ch, "Will to Live"), 3);
    // Not free either.
    assert!(run(&mut ch, &e, Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: "Ambidextrous".into() }, purchase: Purchase { free: true, ..one() } }).is_err());
    assert_eq!(copies(&ch, "Ambidextrous"), 1);
}

#[test]
fn a_quality_needs_its_requirements_and_a_copy_left_while_creating() {
    let e = engine();
    let mut ch = mundane(&e);
    // Adept needs no magic but forbids Magician; Magician then refused.
    take_quality(&mut ch, &e, "Adept", 0).unwrap();
    assert!(take_quality(&mut ch, &e, "Magician", 0).is_err());
    take_quality(&mut ch, &e, "Ambidextrous", 0).unwrap();
    assert!(take_quality(&mut ch, &e, "Ambidextrous", 0).is_err());
    take_quality(&mut ch, &e, "Will to Live", 9).unwrap();
    assert_eq!(copies(&ch, "Will to Live"), 3);
    assert!(take_quality(&mut ch, &e, "Will to Live", 0).is_err());
    assert_eq!((copies(&ch, "Magician"), copies(&ch, "Ambidextrous")), (0, 1));
}

#[test]
fn a_character_that_ignores_the_rules_takes_any_quality() {
    let e = engine();
    let mut ch = mundane(&e);
    // (Not a command: SetField does not set rule flags.)
    ch.set_field("ignorerules", "True".to_owned());
    take_quality(&mut ch, &e, "Adept", 0).unwrap();
    take_quality(&mut ch, &e, "Magician", 0).unwrap();
    take_quality(&mut ch, &e, "Ambidextrous", 0).unwrap();
    take_quality(&mut ch, &e, "Ambidextrous", 0).unwrap();
    assert_eq!((copies(&ch, "Magician"), copies(&ch, "Ambidextrous")), (1, 2));
}

// ---------------------------------------------------------------------------
// Placement and capacity
// ---------------------------------------------------------------------------

#[test]
fn an_item_is_not_bought_into_a_place_that_does_not_take_it() {
    let e = engine();
    let mut ch = career(&e);
    let pistol = add(&mut ch, &e, "weapon", "Ares Predator V", one()).unwrap();
    let nuyen = ch.nuyen;
    assert!(add(&mut ch, &e, "armormod", "Fire Resistance", Purchase { rating: 1, ..into(&pistol) }).is_err());
    assert!(close(ch.nuyen, nuyen));
}

#[test]
fn an_item_is_not_bought_into_a_full_parent() {
    let e = engine();
    let mut ch = career(&e);
    let jacket = add(&mut ch, &e, "armor", "Armor Jacket", one()).unwrap();
    let six = Purchase { rating: 6, ..into(&jacket) };
    add(&mut ch, &e, "armormod", "Fire Resistance", six.clone()).unwrap();
    add(&mut ch, &e, "armormod", "Fire Resistance", six.clone()).unwrap();
    assert_eq!(edit::capacity(&ch, &jacket), Some((12.0, 12.0)));
    assert!(add(&mut ch, &e, "armormod", "Fire Resistance", six).is_err());
    assert_eq!(edit::capacity(&ch, &jacket), Some((12.0, 12.0)));
}

#[test]
fn a_rating_is_not_raised_past_the_parents_capacity() {
    let e = engine();
    let mut ch = load("Barrett");
    let jacket = add(&mut ch, &e, "armor", "Armor Jacket", one()).unwrap();
    add(&mut ch, &e, "armormod", "Fire Resistance", Purchase { rating: 6, ..into(&jacket) }).unwrap();
    add(&mut ch, &e, "armormod", "Fire Resistance", Purchase { rating: 5, ..into(&jacket) }).unwrap();
    let small = add(&mut ch, &e, "armormod", "Fire Resistance", Purchase { rating: 1, ..into(&jacket) }).unwrap();
    assert_eq!(edit::capacity(&ch, &jacket), Some((12.0, 12.0)));
    assert!(run(&mut ch, &e, Command::SetItemRating { guid: small.clone(), rating: 6 }).is_err());
    assert_eq!(edit::find(&ch, &small).unwrap().get("rating"), "1");
}

#[test]
fn a_rating_may_be_raised_into_free_capacity() {
    let e = engine();
    let mut ch = load("Barrett");
    let jacket = add(&mut ch, &e, "armor", "Armor Jacket", one()).unwrap();
    let m = add(&mut ch, &e, "armormod", "Fire Resistance", Purchase { rating: 1, ..into(&jacket) }).unwrap();
    run(&mut ch, &e, Command::SetItemRating { guid: m.clone(), rating: 6 }).unwrap();
    assert_eq!(edit::find(&ch, &m).unwrap().get("rating"), "6");
}

#[test]
fn vehicle_mods_and_weapon_mounts_need_free_slots() {
    let e = engine();
    let mut ch = career(&e);
    let v = add(&mut ch, &e, "vehicle", "Dodge Scoot (Scooter)", one()).unwrap();
    let (_, slots) = edit::capacity(&ch, &v).unwrap();
    // Gecko Tips take 4 slots on a Body 4 vehicle.
    while edit::capacity(&ch, &v).unwrap().0 + 4.0 <= slots {
        add(&mut ch, &e, "mod", "Gecko Tips", into(&v)).unwrap();
    }
    let nuyen = ch.nuyen;
    assert!(add(&mut ch, &e, "mod", "Gecko Tips", into(&v)).is_err());
    assert!(run(&mut ch, &e, Command::AddWeaponMount { vehicle: v.clone(), size: "Heavy [SR5]".into() }).is_err());
    assert!(edit::capacity(&ch, &v).unwrap().0 <= slots);
    assert!(close(ch.nuyen, nuyen));
}

// ---------------------------------------------------------------------------
// Rating, quantity and selling
// ---------------------------------------------------------------------------

/// The first data-included item of a character that has a rating range.
fn included_with_rating(ch: &Character, e: &Engine) -> String {
    all_guids(ch).into_iter().find(|g| edit::is_included(ch, g) && edit::rating_range(ch, &e.store, g).is_some_and(|(lo, hi)| hi > lo)).expect("an included item with a rating")
}

#[test]
fn in_career_mode_a_quantity_can_be_lowered_for_free_but_not_raised() {
    let e = engine();
    let mut ch = career(&e);
    let jazz = add(&mut ch, &e, "gear", "Jazz", Purchase { qty: 5.0, ..one() }).unwrap();
    let nuyen = ch.nuyen;
    // Using one up: no refund.
    run(&mut ch, &e, Command::SetItemQuantity { guid: jazz.clone(), qty: 4.0 }).unwrap();
    assert_eq!(edit::find(&ch, &jazz).unwrap().get_f64("qty"), Some(4.0));
    assert!(close(ch.nuyen, nuyen));
    // Raising is buying more: refused here.
    assert!(run(&mut ch, &e, Command::SetItemQuantity { guid: jazz.clone(), qty: 10.0 }).is_err());
    // The last one is removed, not set to 0.
    assert!(run(&mut ch, &e, Command::SetItemQuantity { guid: jazz.clone(), qty: 0.0 }).is_err());
    assert_eq!(edit::find(&ch, &jazz).unwrap().get_f64("qty"), Some(4.0));
    assert!(close(ch.nuyen, nuyen));
}

#[test]
fn rating_and_quantity_cannot_be_set_in_career_mode() {
    let e = engine();
    let mut ch = career(&e);
    let medkit = add(&mut ch, &e, "gear", "Medkit", Purchase { rating: 1, ..one() }).unwrap();
    let jazz = add(&mut ch, &e, "gear", "Jazz", one()).unwrap();
    let nuyen = ch.nuyen;
    assert!(run(&mut ch, &e, Command::SetItemRating { guid: medkit.clone(), rating: 6 }).is_err());
    assert!(run(&mut ch, &e, Command::SetItemQuantity { guid: jazz.clone(), qty: 1000.0 }).is_err());
    assert_eq!(edit::find(&ch, &medkit).unwrap().get("rating"), "1");
    assert_eq!(edit::find(&ch, &jazz).unwrap().get_f64("qty"), Some(1.0));
    assert!(close(ch.nuyen, nuyen));
}

#[test]
fn an_included_item_keeps_its_rating() {
    let e = engine();
    let mut ch = load("Munin");
    assert!(!ch.created);
    let g = included_with_rating(&ch, &e);
    let before = edit::find(&ch, &g).unwrap().get("rating");
    let (_, max) = edit::rating_range(&ch, &e.store, &g).unwrap();
    let to = if before == max.to_string() { max - 1 } else { max };
    assert!(run(&mut ch, &e, Command::SetItemRating { guid: g.clone(), rating: to }).is_err());
    assert_eq!(edit::find(&ch, &g).unwrap().get("rating"), before);
}

#[test]
fn a_quantity_is_a_whole_number_of_at_least_one() {
    let e = engine();
    let mut ch = load("Barrett");
    assert!(!ch.created);
    let jazz = add(&mut ch, &e, "gear", "Jazz", one()).unwrap();
    for bad in [-5.0, 0.0, 0.5, 2.5] {
        assert!(run(&mut ch, &e, Command::SetItemQuantity { guid: jazz.clone(), qty: bad }).is_err(), "{bad} was taken");
    }
    run(&mut ch, &e, Command::SetItemQuantity { guid: jazz.clone(), qty: 3.0 }).unwrap();
    assert_eq!(edit::find(&ch, &jazz).unwrap().get_f64("qty"), Some(3.0));
}

#[test]
fn a_currency_quantity_may_have_decimals() {
    let e = engine();
    let mut ch = load("Barrett");
    let cash = add(&mut ch, &e, "gear", "Nuyen (¥)", one()).unwrap();
    run(&mut ch, &e, Command::SetItemQuantity { guid: cash.clone(), qty: 2.5 }).unwrap();
    assert_eq!(edit::find(&ch, &cash).unwrap().get_f64("qty"), Some(2.5));
    assert!(run(&mut ch, &e, Command::SetItemQuantity { guid: cash, qty: -1.0 }).is_err());
}

#[test]
fn an_item_sells_for_no_more_than_its_value_and_never_below_nothing() {
    let e = engine();
    let mut ch = career(&e);
    let jazz = add(&mut ch, &e, "gear", "Jazz", one()).unwrap();
    let nuyen = ch.nuyen;
    for bad in [1000.0, 1.01, -10.0] {
        assert!(run(&mut ch, &e, Command::SellItem { guid: jazz.clone(), fraction: bad }).is_err(), "sold at {bad}");
    }
    assert!(close(ch.nuyen, nuyen));
    run(&mut ch, &e, Command::SellItem { guid: jazz, fraction: 0.5 }).unwrap();
    assert!(ch.nuyen > nuyen);
}

#[test]
fn an_included_item_cannot_be_sold_on_its_own() {
    let e = engine();
    let mut ch = load("Serpent");
    assert!(ch.created);
    let mount = all_guids(&ch).into_iter().find(|g| edit::is_included(&ch, g) && edit::find(&ch, g).unwrap().name == "weaponmount").unwrap();
    let nuyen = ch.nuyen;
    assert!(run(&mut ch, &e, Command::SellItem { guid: mount.clone(), fraction: 1.0 }).is_err());
    assert!(edit::find(&ch, &mount).is_some());
    assert!(close(ch.nuyen, nuyen));
}

// ---------------------------------------------------------------------------
// Creation-only setters
// ---------------------------------------------------------------------------

#[test]
fn points_and_karma_levels_are_not_set_in_career_mode() {
    let e = engine();
    let mut ch = career(&e);
    let skill = ch.skills.iter().find(|s| s.base + s.karma < 6).unwrap().guid.clone();
    let group = ch.skill_groups.first().map(|g| g.name.clone());
    let mut refused = vec![
        Command::SetSkillKarma { skill: skill.clone(), value: 12 },
        Command::SetSkillBase { skill, value: 6 },
        Command::SetAttributeKarma { attribute: "BOD".into(), value: 20 },
        Command::SetAttributeBase { attribute: "BOD".into(), value: 5 },
        Command::AddKnowledgeSkill { name: "Free".into(), kind: "Street".into(), native: true },
    ];
    if let Some(s) = ch.skills.iter().find(|s| s.base + s.karma > 0) {
        refused.push(Command::AddSpecialization { skill: s.guid.clone(), name: "Free spec".into() });
    }
    if let Some(k) = ch.knowledge_skills.first().map(|k| k.guid.clone()) {
        refused.push(Command::SetKnowledgeBase { skill: k.clone(), value: 6 });
        refused.push(Command::SetKnowledgeKarma { skill: k, value: 6 });
    }
    if let Some(g) = group {
        refused.push(Command::SetGroupBase { group: g.clone(), value: 6 });
        refused.push(Command::SetGroupKarma { group: g, value: 6 });
    }
    let before = command::canonical(&ch);
    for cmd in refused {
        let what = format!("{cmd:?}");
        assert!(run(&mut ch, &e, cmd).is_err(), "{what} was taken in career mode");
    }
    assert_eq!(command::canonical(&ch), before);
}

#[test]
fn points_and_karma_levels_stay_within_their_range_while_creating() {
    let e = engine();
    let mut ch = load("Barrett");
    assert!(!ch.created);
    let skill = ch.skills.iter().find(|s| s.base + s.karma > 0).unwrap().guid.clone();
    for bad in [-10, -1, 30] {
        assert!(run(&mut ch, &e, Command::SetSkillKarma { skill: skill.clone(), value: bad }).is_err(), "skill karma {bad}");
        assert!(run(&mut ch, &e, Command::SetSkillBase { skill: skill.clone(), value: bad }).is_err(), "skill points {bad}");
        assert!(run(&mut ch, &e, Command::SetAttributeKarma { attribute: "BOD".into(), value: bad }).is_err(), "attribute karma {bad}");
        assert!(run(&mut ch, &e, Command::SetAttributeBase { attribute: "BOD".into(), value: bad }).is_err(), "attribute points {bad}");
    }
    // In range is fine.
    run(&mut ch, &e, Command::SetAttributeKarma { attribute: "BOD".into(), value: 1 }).unwrap();
    run(&mut ch, &e, Command::SetSkillKarma { skill: skill.clone(), value: 1 }).unwrap();
}

// ---------------------------------------------------------------------------
// Ware ratings
// ---------------------------------------------------------------------------

#[test]
fn ware_with_a_rating_is_bought_at_rating_1_or_more() {
    let e = engine();
    for asked in [0, -3] {
        let mut ch = career(&e);
        let nuyen = ch.nuyen;
        // Muscle Replacement has a rating but no <minrating>.
        let g = add(&mut ch, &e, "cyberware", "Muscle Replacement", Purchase { rating: asked, ..one() }).unwrap();
        assert_eq!(edit::find(&ch, &g).unwrap().get("rating"), "1", "asked for {asked}");
        assert!(nuyen - ch.nuyen > 0.0, "it was free at {asked}");
        assert_eq!(edit::rating_range(&ch, &e.store, &g).map(|r| r.0), Some(1));
    }
}

/// Ware that would take Essence below 0 is refused (Essence 0 itself is
/// left to the creation issues; SR5 p. 52: at 0 the character dies).
#[test]
fn ware_cannot_take_essence_below_zero() {
    let e = engine();
    // Career: Wired Reflexes 3 costs 5 Essence; Soma has 6.
    let mut ch = career(&e);
    add(&mut ch, &e, "cyberware", "Wired Reflexes", Purchase { rating: 3, ..one() }).unwrap();
    let (essence, nuyen) = (e.sheet(&ch).essence, ch.nuyen);
    assert!(essence >= 0.0);
    assert!(add(&mut ch, &e, "cyberware", "Wired Reflexes", Purchase { rating: 3, ..one() }).is_err());
    assert_eq!((e.sheet(&ch).essence, ch.nuyen), (essence, nuyen));
    assert!(add(&mut ch, &e, "bioware", "Synaptic Booster", Purchase { rating: 3, ..one() }).is_err());

    // Creation: neither by adding nor by raising a rating.
    let mut ch = mundane(&e);
    let wr = add(&mut ch, &e, "cyberware", "Wired Reflexes", Purchase { rating: 2, ..one() }).unwrap();
    // 3 + 0.5 + 1.5 Essence: 1 left.
    add(&mut ch, &e, "cyberware", "Cybereyes Basic System", Purchase { rating: 4, ..one() }).unwrap();
    add(&mut ch, &e, "bioware", "Synaptic Booster", Purchase { rating: 3, ..one() }).unwrap();
    assert!(add(&mut ch, &e, "cyberware", "Wired Reflexes", Purchase { rating: 3, ..one() }).is_err());
    assert!(run(&mut ch, &e, Command::SetItemRating { guid: wr.clone(), rating: 3 }).is_err());
    assert_eq!(edit::find(&ch, &wr).unwrap().get("rating"), "2");
    assert!(e.sheet(&ch).essence >= 0.0);

    // Unless the character ignores the rules.
    ch.set_field("ignorerules", "True".to_owned());
    add(&mut ch, &e, "cyberware", "Wired Reflexes", Purchase { rating: 3, ..one() }).unwrap();
    assert!(e.sheet(&ch).essence < 0.0);
}

// ---------------------------------------------------------------------------
// New GUIDs
// ---------------------------------------------------------------------------

#[test]
fn a_reused_seed_does_not_give_a_guid_the_character_has() {
    let e = engine();
    let mut ch = load("Barrett");
    let cmd = || Command::AddItem { tag: "gear".into(), record: RecordRef { id: String::new(), name: "Jazz".into() }, purchase: one() };
    let env = Envelope::new(cmd(), 42, 1_700_000_000_000, "test");
    let before = all_guids(&ch);
    command::apply(&mut ch, &e, &env).unwrap();
    command::apply(&mut ch, &e, &env).unwrap();
    let new: Vec<String> = all_guids(&ch).into_iter().filter(|g| !before.contains(g)).collect();
    assert_eq!(new.len(), 2);
    assert!(!new[0].eq_ignore_ascii_case(&new[1]), "both got {}", new[0]);
    // The same state and envelope still give the same result.
    let mut a = load("Barrett");
    let mut b = load("Barrett");
    command::apply(&mut a, &e, &env).unwrap();
    command::apply(&mut b, &e, &env).unwrap();
    assert_eq!(command::state_hash(&a), command::state_hash(&b));
}

// ---------------------------------------------------------------------------
// Ammunition
// ---------------------------------------------------------------------------

/// Rounds of regular ammunition the character carries, loaded or not.
fn rounds(ch: &Character) -> f64 {
    let mut gear = Vec::new();
    ch.doc.descendants("gear", &mut gear);
    gear.iter().filter(|g| g.get("name") == "Ammo: Regular Ammo").map(|g| g.get_f64("qty").unwrap_or(0.0)).sum()
}

#[test]
fn setting_the_rounds_left_does_not_make_rounds() {
    use chummer_core::play::ammo;
    let e = engine();
    let mut ch = career(&e);
    let w = add(&mut ch, &e, "weapon", "Ares Predator V", one()).unwrap();
    let a = add(&mut ch, &e, "gear", "Ammo: Regular Ammo", Purchase { qty: 15.0, answer: Some("Heavy Pistols".into()), ..one() }).unwrap();
    let carried = rounds(&ch);
    run(&mut ch, &e, Command::Reload { weapon: w.clone(), ammo: Some(a), count: 15 }).unwrap();
    let _ = run(&mut ch, &e, Command::SetAmmoRemaining { weapon: w.clone(), count: 5000 });
    assert_eq!(rounds(&ch), carried);
    assert_eq!(ammo::remaining(edit::find(&ch, &w).unwrap()), 15);
    run(&mut ch, &e, Command::SetAmmoRemaining { weapon: w.clone(), count: 10 }).unwrap();
    assert_eq!(ammo::remaining(edit::find(&ch, &w).unwrap()), 10);
    assert_eq!(rounds(&ch), carried - 5.0);
}

#[test]
fn only_a_weapon_with_an_external_source_loads_from_it() {
    use chummer_core::play::ammo;
    let e = engine();
    let mut ch = career(&e);
    let pistol = add(&mut ch, &e, "weapon", "Ares Predator V", one()).unwrap();
    assert!(run(&mut ch, &e, Command::Reload { weapon: pistol.clone(), ammo: None, count: 15 }).is_err());
    assert_eq!(ammo::remaining(edit::find(&ch, &pistol).unwrap()), 0);
    let laser = add(&mut ch, &e, "weapon", "Ares Lancer MP Laser", one()).unwrap();
    run(&mut ch, &e, Command::Reload { weapon: laser.clone(), ammo: None, count: 9999 }).unwrap();
    let w = edit::find(&ch, &laser).unwrap();
    let most = ammo::reload_counts(&ch, w).iter().filter_map(|c| c.trim().parse::<i32>().ok()).max().unwrap();
    let left = ammo::remaining(w);
    assert!(left > 0 && left <= most, "{left} rounds from a source that holds {most}");
}

// ---------------------------------------------------------------------------
// Cost multiplier
// ---------------------------------------------------------------------------

#[test]
fn only_the_black_market_discount_changes_the_price() {
    let e = engine();
    let mut ch = career(&e);
    for m in [0.001, -1.0, 0.5, 1000.0, 0.9] {
        let r = add(&mut ch, &e, "gear", "Medkit", Purchase { rating: 6, cost_multiplier: m, ..one() });
        assert!(r.is_err(), "bought at {m}");
    }
    let nuyen = ch.nuyen;
    add(&mut ch, &e, "gear", "Medkit", Purchase { rating: 6, ..one() }).unwrap();
    let full = nuyen - ch.nuyen;
    add(&mut ch, &e, "gear", "Medkit", Purchase { rating: 6, cost_multiplier: 0.0, ..one() }).unwrap();
    assert!(close(nuyen - ch.nuyen, 2.0 * full), "0 means no multiplier");
}

#[test]
fn a_black_market_pipeline_gives_the_discount() {
    let e = engine();
    let mut ch = career(&e);
    run(&mut ch, &e, Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: "Black Market Pipeline".into() }, purchase: Purchase { answer: Some("Electronics".into()), ..one() } }).unwrap();
    // A commlink is electronics: 10% off, and the ledger says why.
    let nuyen = ch.nuyen;
    add(&mut ch, &e, "gear", "Meta Link", Purchase { cost_multiplier: 0.9, ..one() }).unwrap();
    assert!(close(nuyen - ch.nuyen, 90.0), "paid {}", nuyen - ch.nuyen);
    let last = ch.doc.child("expenses").and_then(|x| x.elements().last()).map(|x| x.get("reason")).unwrap_or_default();
    assert!(last.contains("black-market"), "{last}");
    // A medkit is not (the pipeline covers drugs and biotech under Drugs).
    assert!(add(&mut ch, &e, "gear", "Medkit", Purchase { rating: 6, cost_multiplier: 0.9, ..one() }).is_err());
}

// ---------------------------------------------------------------------------
// Fields
// ---------------------------------------------------------------------------

fn set_field(ch: &mut Character, e: &Engine, key: &str, value: &str) -> Result<String, String> {
    run(ch, e, Command::SetField { key: key.into(), value: value.into() })
}

/// A new priority character (human, creation mode) with the talent given.
fn creating(e: &Engine, talent: &str, priorities: [char; 5]) -> Character {
    use chummer_core::chargen::{self, NewCharacter, Priorities};
    let n = NewCharacter {
        settings_id: "223a11ff-80e0-428b-89a9-6ef1c243b8b6".into(),
        metatype: "Human".into(),
        metavariant: None,
        priorities: Priorities(priorities),
        talent: talent.into(),
        talent_skills: vec![],
        name: "Test".into(),
    };
    chargen::create(e, &n).unwrap()
}

fn mundane(e: &Engine) -> Character {
    creating(e, "Mundane", ['D', 'E', 'A', 'B', 'C'])
}

#[test]
fn set_field_only_sets_the_fields_the_character_page_edits() {
    let e = engine();
    let mut ch = career(&e);
    let before = command::state_hash(&ch);
    // Rule values and flags are not free text, in career or creation.
    for (k, v) in [("initiativedice", "5"), ("magsplitadept", "6"), ("ignorerules", "True"), ("created", "False"), ("karma", "999"), ("metatype", "Troll"), ("nuyenbp", "5")] {
        assert!(set_field(&mut ch, &e, k, v).is_err(), "{k} was set in career mode");
    }
    // Reputation is a whole number; the rigging rules one of two choices.
    assert!(set_field(&mut ch, &e, "streetcred", "-3").is_err());
    assert!(set_field(&mut ch, &e, "notoriety", "lots").is_err());
    assert!(set_field(&mut ch, &e, "riggerrules", "anything").is_err());
    assert_eq!(command::state_hash(&ch), before);
    // What the character page edits still works.
    for (k, v) in [("alias", "Ghost"), ("name", "Jane"), ("background", "Barrens"), ("gamenotes", "x"), ("streetcred", "3"), ("publicawareness", "1"), ("riggerrules", "simple"), ("riggerrules", "")] {
        set_field(&mut ch, &e, k, v).unwrap();
    }
    assert_eq!(ch.field("alias"), "Ghost");

    // While creating: still no rule flags; the karma for nuyen up to the
    // settings' maximum.
    let mut ch = mundane(&e);
    assert!(set_field(&mut ch, &e, "ignorerules", "True").is_err());
    assert!(!ch.flag("ignorerules"));
    set_field(&mut ch, &e, "nuyenbp", "5").unwrap();
    assert!(set_field(&mut ch, &e, "nuyenbp", "500").is_err(), "more karma for nuyen than the settings allow");
}

// ---------------------------------------------------------------------------
// Weapons and accessories
// ---------------------------------------------------------------------------

fn accessory_mounts(ch: &Character, weapon: &str) -> Vec<(String, String)> {
    let w = edit::find(ch, weapon).unwrap();
    w.child("accessories").map(|a| a.elements().map(|x| (x.get("name"), x.get("mount"))).collect()).unwrap_or_default()
}

#[test]
fn an_accessory_goes_only_on_a_mount_it_fits() {
    let e = engine();
    let mut ch = mundane(&e);
    let pistol = add(&mut ch, &e, "weapon", "Ares Predator V", one()).unwrap();
    // An imaging scope fits the top mount, not the barrel.
    let barrel = add(&mut ch, &e, "accessory", "Imaging Scope", Purchase { answer: Some("Barrel".into()), ..into(&pistol) });
    assert!(barrel.is_err(), "scope on the barrel");
    assert!(!accessory_mounts(&ch, &pistol).iter().any(|(n, _)| n == "Imaging Scope"));
    add(&mut ch, &e, "accessory", "Imaging Scope", Purchase { answer: Some("Top".into()), ..into(&pistol) }).unwrap();
    assert!(accessory_mounts(&ch, &pistol).contains(&("Imaging Scope".into(), "Top".into())));
    // The top mount is taken now.
    assert!(add(&mut ch, &e, "accessory", "Imaging Scope", Purchase { answer: Some("Top".into()), ..into(&pistol) }).is_err());
}

#[test]
fn a_weapon_goes_under_a_weapon_or_into_a_mount_but_not_into_a_vehicle() {
    use chummer_core::items;
    let e = engine();
    let mut ch = mundane(&e);
    let car = add(&mut ch, &e, "vehicle", "Ford Americar (Sedan)", one()).unwrap();
    // The data layer itself refuses a vehicle (or any non-weapon) as parent.
    let store = e.store_for_character(&ch);
    let doc = store.doc("weapons.xml").unwrap();
    let rec = chummer_core::data::find(&doc, "weapons", "weapon", "Ares Predator V").unwrap();
    assert!(items::add("weapon", &mut ch, &store, rec, &into(&car)).is_err());
    let v = edit::find(&ch, &car).unwrap();
    assert!(v.child("underbarrel").is_none());
    let armor = add(&mut ch, &e, "armor", "Armor Jacket", one()).unwrap();
    assert!(items::add("weapon", &mut ch, &store, rec, &into(&armor)).is_err());
    // A weapon mount still takes one, in its weapons.
    run(&mut ch, &e, Command::AddWeaponMount { vehicle: car.clone(), size: "Standard [SR5]".into() }).unwrap();
    let mount = edit::find(&ch, &car).unwrap().child("weaponmounts").unwrap().elements().next().unwrap().get("guid");
    let gun = add(&mut ch, &e, "weapon", "Ares Predator V", into(&mount)).unwrap();
    let m = edit::find(&ch, &mount).unwrap();
    assert!(m.child("weapons").is_some_and(|w| w.elements().any(|x| x.get("guid") == gun)));
    assert!(m.child("underbarrel").is_none());
}

// ---------------------------------------------------------------------------
// Adept powers
// ---------------------------------------------------------------------------

#[test]
fn an_adept_power_is_not_set_above_its_maximum_level() {
    let e = engine();
    let mut ch = career(&e);
    // Soma's Improved Reflexes: at most 3 levels (and MAG).
    let ir = "570d9892-9b2a-4ea4-b945-9d4caff2cd29";
    let level = |ch: &Character| ch.items("powers", "power").into_iter().find(|p| p.get("guid") == ir).unwrap().get_i32("rating").unwrap();
    let was = level(&ch);
    let dice = e.sheet(&ch).initiative_dice;
    assert!(run(&mut ch, &e, Command::SetPowerRating { power: ir.into(), rating: 9 }).is_err());
    assert_eq!(level(&ch), was);
    assert_eq!(e.sheet(&ch).initiative_dice, dice);
}

// ---------------------------------------------------------------------------
// Spells
// ---------------------------------------------------------------------------

fn add_spell(ch: &mut Character, e: &Engine, name: &str) -> Result<String, String> {
    run(ch, e, Command::AddSpell { record: RecordRef { id: String::new(), name: name.into() }, answer: None, options: Default::default() })
}

fn spell_issue(e: &Engine, ch: &Character) -> Option<String> {
    use chummer_core::chargen::{self, issues};
    let rules = e.rules_for(ch);
    let store = e.store_for_character(ch);
    let sheet = chummer_core::calc::compute(ch, &rules, Some(&store), Some(&e.catalog));
    let lib = e.settings();
    let settings = lib.resolve(&ch.field("settings")).unwrap();
    let b = chargen::budget_with(ch, &sheet, &rules, settings, Some(&store));
    issues::issues(ch, &b, &sheet, settings, Some(&store)).into_iter().find(|i| i.kind == issues::IssueKind::TooManySpells).map(|i| i.message())
}

#[test]
fn while_creating_spells_stop_at_twice_the_spellcasting_rating() {
    let e = engine();
    let mut ch = creating(&e, "Magician", ['D', 'A', 'B', 'C', 'E']);
    let sc = e.sheet(&ch).skills.iter().find(|s| s.name == "Spellcasting").unwrap().guid.clone();
    run(&mut ch, &e, Command::SetSkillBase { skill: sc.clone(), value: 1 }).unwrap();
    // Spellcasting 1: two spells.
    add_spell(&mut ch, &e, "Manabolt").unwrap();
    add_spell(&mut ch, &e, "Heal").unwrap();
    assert!(add_spell(&mut ch, &e, "Stunbolt").is_err());
    assert_eq!(ch.items("spells", "spell").len(), 2);
    assert_eq!(spell_issue(&e, &ch), None, "at the limit is fine");
    // The rating lowered afterwards: over the limit, an issue.
    run(&mut ch, &e, Command::SetSkillBase { skill: sc, value: 0 }).unwrap();
    assert_eq!(spell_issue(&e, &ch).as_deref(), Some("2 spells, rituals or alchemical preparations, only 0 allowed"));
}

/// Points in a skill's group stand in place of the skill's own: those
/// cannot be raised then, and the ones there cost nothing until the group
/// is back at 0.
#[test]
fn group_points_stand_in_place_of_a_skills_own() {
    let e = engine();
    let mut ch = creating(&e, "Magician", ['D', 'A', 'B', 'C', 'E']);
    let guid = |ch: &Character, name: &str| ch.skills.iter().find(|s| e.catalog.get(&s.suid).is_some_and(|d| d.name == name)).unwrap().guid.clone();
    let mech = guid(&ch, "Automotive Mechanic");
    let look = |ch: &Character| {
        let sheet = e.sheet(ch);
        let v = sheet.skills.iter().find(|s| s.guid == mech).unwrap();
        let used: i32 = ch.skills.iter().map(|s| sheet.own_points(s)).sum();
        (v.rating, used)
    };
    let before = look(&ch).1;
    run(&mut ch, &e, Command::SetSkillBase { skill: mech.clone(), value: 3 }).unwrap();
    assert_eq!(look(&ch), (3, before + 3));
    run(&mut ch, &e, Command::SetGroupBase { group: "Engineering".into(), value: 1 }).unwrap();
    assert_eq!(look(&ch), (1, before), "the group's, and its own cost nothing");
    assert!(run(&mut ch, &e, Command::SetSkillBase { skill: mech.clone(), value: 4 }).is_err());
    run(&mut ch, &e, Command::SetSkillKarma { skill: mech.clone(), value: 1 }).unwrap();
    assert_eq!(look(&ch), (2, before), "karma raises it");
    run(&mut ch, &e, Command::SetGroupBase { group: "Engineering".into(), value: 0 }).unwrap();
    assert_eq!(look(&ch), (4, before + 3), "its own are back");
}

/// A lifestyle's qualities are bought into it like a weapon's accessories:
/// what the lifestyle needs, rules out or has already is refused, career
/// mode pays by the month (nothing now), and removing one takes back what
/// it did to the cost.
#[test]
fn lifestyle_qualities_are_items_inside_their_lifestyle() {
    use chummer_core::items::{edit, lifestyle, place};
    let e = engine();
    let mut ch = creating(&e, "Magician", ['D', 'A', 'B', 'C', 'E']);
    let buy = |ch: &mut Character, tag: &str, name: &str, parent: Option<&str>, answer: Option<&str>, free: bool| {
        let purchase = Purchase { qty: 1.0, cost_multiplier: 1.0, parent: parent.map(str::to_owned), answer: answer.map(str::to_owned), free, ..Default::default() };
        run(ch, &e, Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase })
    };
    buy(&mut ch, "lifestyle", "Bolt Hole", None, Some("Basement"), false).unwrap();
    let home = ch.items("lifestyles", "lifestyle")[0].get("guid");
    let cost = |ch: &Character| lifestyle::monthly_cost(ch, edit::find(ch, &home).unwrap());
    let base = cost(&ch);
    assert_eq!(place::accepts(&ch, &e.store, &home).iter().map(|a| a.tag).collect::<Vec<_>>(), ["lifestylequality"]);
    assert!(buy(&mut ch, "lifestylequality", "Dug a Hole", None, None, false).is_err(), "nowhere to put it");
    buy(&mut ch, "lifestylequality", "Dug a Hole", Some(&home), None, false).unwrap();
    assert_eq!(cost(&ch), base + 2000.0);
    assert!(buy(&mut ch, "lifestylequality", "Dug a Hole", Some(&home), None, false).unwrap_err().contains("already has"));
    assert!(buy(&mut ch, "lifestylequality", "Thrifty", Some(&home), None, false).unwrap_err().contains("Traveler"));
    assert!(buy(&mut ch, "lifestylequality", "Safety Third", Some(&home), None, false).unwrap_err().contains("Garage"));
    // Two garages, the second free.
    let garage = "Garage (Car (Body 5 or More))";
    buy(&mut ch, "lifestylequality", garage, Some(&home), None, false).unwrap();
    buy(&mut ch, "lifestylequality", garage, Some(&home), None, true).unwrap();
    assert_eq!(cost(&ch), base + 2100.0);
    buy(&mut ch, "lifestylequality", "Safety Third", Some(&home), None, false).unwrap();
    // Career: nothing is paid when it is added.
    ch.created = true;
    let (nuyen, before) = (ch.nuyen, cost(&ch));
    buy(&mut ch, "lifestylequality", "Workshop/Facility", Some(&home), Some("Demolitions"), false).unwrap();
    assert_eq!((ch.nuyen, cost(&ch)), (nuyen, before + 2500.0));
    let shop = edit::children(&ch, &home).into_iter().find(|(_, _, n)| n == "Workshop/Facility").unwrap().0;
    assert_eq!(edit::find(&ch, &shop).unwrap().get("extra"), "Demolitions");
    run(&mut ch, &e, Command::DeleteItem { guid: shop }).unwrap();
    assert_eq!(cost(&ch), before);
}
