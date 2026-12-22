//! The item pages show the selected item's details in a dock under the
//! table, with no side panel.

use super::*;

/// A drone on the Vehicles page: a click selects it and the dock under
/// the table shows it (condition, notes, what can be bought into
/// it); nothing above moves. A double click on another row from a selected one selects
/// that row (the rows stay where they were). The name renamed in place; the chevron folds it; Esc drops the selection. Then a ware item,
/// and the light theme.
#[test]
fn item_details_in_the_dock() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let car = buy_item(&mut h, i, "vehicle", "Ford Americar (Sedan)", None, None);
    let bike = buy_item(&mut h, i, "vehicle", "Dodge Scoot (Scooter)", None, None);
    h.frames(2);
    assert!(h.find_text(&h.app.lang.tr("Select an item to see its details here.")).is_some(), "the empty dock: {:?}", h.on_screen());
    let row = inventory_row(&h, "Ford Americar (Sedan)");
    h.click_at(row.center());
    h.frames(4);
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(car.as_str()));
    assert!(h.find_text("CONDITION").is_some() && h.find_text("Vehicle mod…").is_some(), "the dock shows it: {:?}", h.on_screen());
    assert!(h.find_text("Karma Summary").is_none(), "no side panel: {:?}", h.on_screen());
    assert_eq!(inventory_row(&h, "Ford Americar (Sedan)").min, row.min, "nothing moved");
    let field = h.find_text("CONDITION").unwrap();
    assert!(field.top() > inventory_row(&h, "Dodge Scoot (Scooter)").bottom(), "the dock is under the table");
    h.shot("dark-item-details-vehicle");
    // A double click on another row: that row, selected; nothing moved.
    let other = inventory_row(&h, "Dodge Scoot (Scooter)");
    h.frames(12);
    h.click_at(other.center());
    h.click_at(other.center());
    h.frames(4);
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(bike.as_str()), "the double click selected the other row");
    assert_eq!(inventory_row(&h, "Dodge Scoot (Scooter)").min, other.min, "nothing moved");
    // Back to the car; its name, clicked and typed over.
    h.frames(12);
    h.click_at(row.center());
    h.frames(3);
    // (The lowest one: the dock's title.)
    let title = |h: &Harness, n: &str| h.texts.iter().filter(|(t, _)| t == n).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("{n}: {:?}", h.on_screen()));
    let at = title(&h, "Ford Americar (Sedan)");
    // Esc leaves the name as it was (and the item selected).
    h.click_at(at.center());
    h.frames(2);
    h.type_text("Nope");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(car.as_str()), "Esc only left the name");
    h.click_at(title(&h, "Ford Americar (Sedan)").center());
    h.frames(2);
    h.type_text("Old Faithful");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    let name = h.app.views[i].ch().items("vehicles", "vehicle").iter().find(|v| v.get("guid") == car).map(|v| v.get("vehiclename")).unwrap_or_default();
    assert_eq!(name, "Old Faithful");
    // The chevron folds the dock to its head line (and opens it again).
    // (The lowest chevron above the dock's blocks.)
    let field = h.find_text("CONDITION").unwrap();
    let fold = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::CARET_DOWN && r.top() < field.top() && r.left() < field.left() + 20.0).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("the dock's chevron: {:?}", h.on_screen()));
    h.click_at(fold.center());
    h.frames(3);
    assert!(h.find_text("CONDITION").is_none(), "folded: {:?}", h.on_screen());
    let open = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::CARET_RIGHT && r.left() > 210.0).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).expect("the folded chevron");
    h.click_at(open.center());
    h.frames(3);
    assert!(h.find_text("CONDITION").is_some(), "open again");
    // Esc (keys not in a text box) drops the selection.
    h.click_at(inventory_row(&h, "Dodge Scoot (Scooter)").center());
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert!(h.app.views[i].item_editor_guid().is_none(), "Esc drops the selection");
    // The side panel comes back with its button (and stays on these pages).
    h.app.ws.inspector_items = Some(true);
    h.frames(3);
    assert!(h.find_text("Karma Summary").is_some(), "{:?}", h.on_screen());
    h.app.ws.inspector_items = None;
    // A ware item, in the light theme.
    h.set_kind(ThemeKind::Light);
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.frames(3);
    let ware = h.app.views[i].ch().items("cyberwares", "cyberware").first().map(|c| c.get("guid")).expect("Munin has ware");
    h.app.views[i].ws_open_details(&ware);
    h.frames(4);
    assert!(h.find_text("NOTES").is_some(), "{:?}", h.on_screen());
    h.shot("light-item-details-ware");
}

/// Career mode: Sell is in the row's ⋯ menu only; it opens a dialog
/// that picks the share (or another percentage) before selling.
#[test]
fn item_details_career_sell() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let v = h.app.views[i].ch().items("vehicles", "vehicle").first().map(|v| v.get("guid")).expect("a vehicle");
    let name = h.app.views[i].ch().items("vehicles", "vehicle").first().map(|v| v.get("name")).unwrap();
    h.app.views[i].ws_select_item((Tab::Vehicles, 0), &v);
    h.frames(4);
    assert!(h.find_where(|t| t.starts_with("Sell for") || t.ends_with("%")).is_none(), "no Sell in the details: {:?}", h.on_screen());
    h.shot("dark-item-details-career");
    // Right-click the row: its menu; Sell… opens the dialog.
    let row = inventory_row(&h, &name);
    let pos = row.center();
    h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
    h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
    h.frames(2);
    assert_eq!(h.texts.iter().filter(|(t, _)| t.ends_with("Sell…")).count(), 1, "one Sell entry: {:?}", h.on_screen());
    h.click_where("Sell…", |t| t.ends_with("Sell…"));
    h.frames(2);
    assert!(h.find_where(|t| t.starts_with("Sell for")).is_some(), "the dialog: {:?}", h.on_screen());
    h.click_text("75 %");
    h.frames(2);
    h.shot("dark-sell-dialog");
    let nuyen = |h: &Harness| h.app.views[i].ch().nuyen;
    let before = nuyen(&h);
    h.click_where("Sell for", |t| t.starts_with("Sell for"));
    h.frames(3);
    assert!(chummer_core::items::edit::find(h.app.views[i].ch(), &v).is_none(), "sold: {:?}", h.app.status);
    assert!(nuyen(&h) > before, "the money came in");
}

/// An item selected first, then the catalog opened from the page's
/// switch: the catalog adds into it, as when it is selected with the
/// catalog open (R36).
#[test]
fn catalog_opened_after_selecting_adds_into_it() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let car = buy_item(&mut h, i, "vehicle", "Ford Americar (Sedan)", None, None);
    h.frames(2);
    h.click_at(inventory_row(&h, "Ford Americar (Sedan)").center());
    h.frames(2);
    assert!(h.app.views[i].ws_catalog_target_guid().is_none(), "no catalog yet");
    super::click_catalog_strip(&mut h);
    h.frames(3);
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(car.as_str()), "the catalog adds into the selected car: {:?}", h.on_screen());
}

/// A weapon on a vehicle reloads from the vehicle's gear: ammunition in
/// the character's own gear is named with a button that moves it in, and
/// "Buy ammunition…" buys into the vehicle.
#[test]
fn vehicle_weapon_ammo_comes_from_the_vehicle() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    // Creation (buying is not limited by the nuyen on hand).
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let drone = buy_item(&mut h, i, "vehicle", "Steel Lynx Combat Drone (Large)", None, None);
    let mount = chummer_core::items::edit::children(h.app.views[i].ch(), &drone).into_iter().find(|(_, t, _)| t == "weaponmount").map(|(g, _, _)| g).expect("the drone's weapon mount");
    let gun = buy_item(&mut h, i, "weapon", "Ares Predator V", Some(&mount), None);
    // Ammunition for it, in the character's own gear.
    let ammo = buy_item(&mut h, i, "gear", "Ammo: Regular Ammo", None, Some("Heavy Pistols"));
    h.app.views[i].ws_open_details(&gun);
    h.frames(4);
    let moved = h.app.lang.tr("Move into the vehicle");
    assert!(h.find_text(&moved).is_some(), "the move button: {:?}", h.on_screen());
    h.shot("dark-vehicle-weapon-ammo");
    h.click_text(&moved);
    h.frames(3);
    assert_eq!(parent_guid(&h, i, &ammo).as_deref(), Some(drone.as_str()), "moved into the drone ({:?})", h.app.status);
    assert!(!chummer_core::play::ammo::reloadable(h.app.views[i].ch(), None, &gun).is_empty(), "now it can reload");
    // Buying more: into the drone.
    h.click_text(&h.app.lang.tr("Buy ammunition…"));
    h.frames(4);
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(drone.as_str()), "buys into the drone: {:?}", h.on_screen());
    h.shot("dark-vehicle-weapon-buy-ammo");
}

/// The place field: typing a new name and Enter makes that location
/// and puts the item there; a vehicle's name and Enter stows gear in it;
/// "No location" takes it out again.
#[test]
fn place_field_picks_or_creates() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let drone = buy_item(&mut h, i, "vehicle", "Steel Lynx Combat Drone (Large)", None, None);
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(2);
    let ammo = buy_item(&mut h, i, "gear", "Ammo: Regular Ammo", None, Some("Heavy Pistols"));
    h.app.views[i].ws_open_details(&ammo);
    h.frames(4);
    let place = |h: &Harness| chummer_core::items::place::place_of(h.app.views[i].ch(), &ammo).map(|p| p.label().to_owned());
    let field = |h: &Harness| h.texts.iter().filter(|(t, _)| t == &h.app.lang.tr("No location") || t == "Stash" || t == "Steel Lynx Combat Drone (Large)").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("the place field: {:?}", h.on_screen()));
    // A new name: Enter makes it.
    h.click_at(field(&h).center());
    h.frames(2);
    h.type_text("Stash");
    h.frames(2);
    h.shot("dark-place-field-create");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(place(&h).as_deref(), Some("Stash"), "{:?}", h.app.status);
    // A vehicle: Enter takes the first match.
    h.click_at(field(&h).center());
    h.frames(2);
    h.type_text("lynx");
    h.frames(2);
    h.shot("dark-place-field-pick");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(parent_guid(&h, i, &ammo).as_deref(), Some(drone.as_str()), "stowed in the drone ({:?})", h.app.status);
    // Back out: no location.
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.app.views[i].ws_open_details(&ammo);
    h.frames(4);
    h.click_at(field(&h).center());
    h.frames(2);
    h.type_text("no loc");
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert!(parent_guid(&h, i, &ammo).is_none() && place(&h).is_none(), "out again ({:?})", h.app.status);
}

/// Custom items from the catalog: "Make a custom vehicle…" opens its
/// card with its parameters; renamed and bought, it is on the sheet with
/// them. Selected, it is the target: a custom mod made then goes into it.
#[test]
fn custom_vehicle_and_mod_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    h.app.views[i].ws_open_catalog((Tab::Vehicles, 0), "vehicle");
    h.frames(3);
    h.click_where("the custom row", |t| t.starts_with("Make a custom vehicle"));
    h.frames(4);
    assert!(h.find_text("Your custom item").is_some() && h.find_text("Mod slots").is_some(), "the custom card: {:?}", h.on_screen());
    // Its name: the field showing "Custom vehicle".
    let name_field = h.texts.iter().filter(|(t, _)| t == "Custom vehicle").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).expect("the name field");
    h.click_at(name_field.center());
    h.frames(1);
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("Homebuilt Van");
    h.key(Key::Tab, Modifiers::NONE);
    h.frames(4);
    h.shot("dark-custom-vehicle-card");
    h.click_where("Add", |t| t == "Add");
    h.frames(4);
    let van = h.app.views[i].ch().items("vehicles", "vehicle").iter().find(|v| v.get("name") == "Homebuilt Van").map(|v| v.get("guid"));
    let van = van.unwrap_or_else(|| panic!("bought ({:?})", h.app.status));
    assert!(chummer_core::items::custom::is_custom(chummer_core::items::edit::find(h.app.views[i].ch(), &van).unwrap()));
    // Selected: the catalog adds into it; a custom mod goes in.
    h.frames(12);
    h.click_at(inventory_row(&h, "Homebuilt Van").center());
    h.frames(4);
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(van.as_str()));
    h.click_where("the custom mod row", |t| t.starts_with("Make a custom vehicle mod"));
    h.frames(4);
    h.shot("dark-custom-mod-card");
    h.click_where("Add", |t| t == "Add");
    h.frames(4);
    let kids = chummer_core::items::edit::children(h.app.views[i].ch(), &van);
    assert!(kids.iter().any(|(_, t, n)| t == "mod" && n.starts_with("Custom vehicle mod")), "the mod is in the van: {kids:?} ({:?})", h.app.status);
}

/// A custom quality from "Add Quality…": its name, Negative, the karma
/// and nuyen it gives and a description; Add puts it on the sheet.
#[test]
fn custom_quality_from_add_quality() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.size = Vec2::new(1600.0, 2600.0);
    h.frames(2);
    h.click_text(&h.app.lang.tr("Add Quality…"));
    h.frames(2);
    h.click_where("Make a custom quality", |t| t.starts_with("Make a custom quality"));
    h.frames(3);
    let name_field = h.texts.iter().filter(|(t, _)| t == "Custom quality").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("the name field: {:?}", h.on_screen()));
    h.click_at(name_field.center());
    h.frames(1);
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("Owes the Yakuza");
    h.key(Key::Tab, Modifiers::NONE);
    h.frames(3);
    h.shot("dark-custom-quality");
    let add = h.app.lang.tr("Add");
    h.click_where("Add", |t| t == add);
    h.frames(3);
    let q = h.app.views[i].doc().items("qualities", "quality").iter().find(|q| q.get("name") == "Owes the Yakuza").map(|q| q.get("bp"));
    assert!(q.is_some(), "on the sheet ({:?})", h.app.status);
}

/// "Make a custom gear…" gives the new item's name field the keys, its
/// text selected: a name typed at once names it, and Enter takes the name
/// without buying (it bought "Custom gear" before). The same in "Add
/// Quality…".
#[test]
fn a_new_custom_item_takes_its_name_and_enter_does_not_buy() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(2);
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 0), "gear");
    h.frames(3);
    let before = h.app.views[i].ch().items("gears", "gear").len();
    h.click_where("the custom row", |t| t.starts_with("Make a custom"));
    h.frames(4);
    for c in "Mag Rig".chars() {
        h.type_text(&c.to_string());
        h.frames(1);
    }
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(4);
    assert_eq!(h.app.views[i].ch().items("gears", "gear").len(), before, "nothing bought ({:?})", h.app.status);
    assert!(h.find_text("Your custom item").is_some(), "the card stays: {:?}", h.on_screen());
    assert!(h.texts.iter().any(|(t, _)| t == "Mag Rig"), "the name typed: {:?}", h.on_screen());
    // A custom quality in "Add Quality…".
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.frames(2);
    h.click_text(&h.app.lang.tr("Add Quality…"));
    h.frames(2);
    let qualities = h.app.views[i].doc().items("qualities", "quality").len();
    h.click_where("Make a custom quality", |t| t.starts_with("Make a custom quality"));
    h.frames(3);
    for c in "Owes".chars() {
        h.type_text(&c.to_string());
        h.frames(1);
    }
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(4);
    assert_eq!(h.app.views[i].doc().items("qualities", "quality").len(), qualities, "no quality added on Enter ({:?})", h.app.status);
    assert!(h.texts.iter().any(|(t, _)| t == "Owes"), "the quality's name typed: {:?}", h.on_screen());
}

/// A weapon's details show its mounts: what sits on each (a lock on what
/// came with it), the free ones, what is inside. A click on a taken mount
/// selects what is on it; the accessory's menu moves it to another free
/// mount it fits.
#[test]
fn weapon_mount_map() {
    for theme in [ThemeKind::Dark, ThemeKind::Light] {
        let mut h = Harness::new(theme);
        h.size = TALL;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Gear(2));
        h.frames(2);
        let gun = buy_item(&mut h, i, "weapon", "Morrissey Alta", None, None);
        buy_item(&mut h, i, "accessory", "Silencer/Suppressor", Some(&gun), None);
        h.frames(3);
        h.click_at(inventory_row(&h, "Morrissey Alta").center());
        h.frames(4);
        let t = |h: &Harness, s: &str| h.find_text(s).is_some();
        assert!(t(&h, "MOUNTS") && t(&h, "Top") && t(&h, "Barrel") && t(&h, "free"), "the mount map: {:?}", h.on_screen());
        let name = if theme == ThemeKind::Dark { "dark-weapon-mounts" } else { "light-weapon-mounts" };
        h.shot(name);
    }
}
