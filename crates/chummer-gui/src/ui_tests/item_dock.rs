//! The details dock under the item tables, for one item of each sort, in
//! both themes, with the catalog closed and open: it shows everything it
//! has without scrolling (the shots: target/shots/*-dock-*).

use super::*;
use chummer_core::command::Command;

/// `h` with only `name` open, on `page`.
fn on(h: &mut Harness, name: &str, page: Section) -> usize {
    h.close_all();
    let i = h.open(&fixture(name));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(page);
    h.frames(2);
    // (The import's toast lies over the dock.)
    h.app.status = None;
    i
}

fn item(h: &Harness, i: usize, container: &str, tag: &str, name: &str) -> String {
    let ch = h.app.views[i].ch();
    ch.items(container, tag).iter().find(|e| e.get("name") == name).map(|e| e.get("guid")).unwrap_or_else(|| panic!("{name}"))
}

/// Shoot the details of `guid`, with the catalog closed and open.
fn shoot(h: &mut Harness, i: usize, what: &str, guid: &str) {
    let t = if h.ctx.style().visuals.dark_mode { "dark" } else { "light" };
    h.app.views[i].ws_open_details(guid);
    h.frames(4);
    h.shot(&format!("{t}-dock-{what}"));
    let (needs, has) = h.app.views[i].ws_dock_size();
    assert!(needs <= has, "{what}: the dock needs {needs}, has {has}");
    let page = match chummer_core::items::place::root_container(h.app.views[i].ch(), guid) {
        Some("gears") => (Tab::StreetGear, 0),
        Some("armors") => (Tab::StreetGear, 1),
        Some("weapons") => (Tab::StreetGear, 2),
        Some("cyberwares") => (Tab::Cyberware, 0),
        Some("vehicles") => (Tab::Vehicles, 0),
        _ if chummer_core::items::edit::find(h.app.views[i].ch(), guid).is_some_and(|e| e.name == "lifestyle") => (Tab::StreetGear, 4),
        _ => return,
    };
    let Some(tag) = chummer_core::items::edit::find(h.app.views[i].ch(), guid).map(|e| chummer_core::items::edit::tag_of(e).to_owned()) else { return };
    if page.0 == Tab::Vehicles && tag != "vehicle" {
        return;
    }
    h.app.views[i].ws_open_catalog(page, &tag);
    h.app.views[i].ws_open_details(guid);
    h.frames(20);
    h.shot(&format!("{t}-dock-{what}-catalog"));
    let (needs, has) = h.app.views[i].ws_dock_size();
    assert!(needs <= has, "{what}, catalog open: the dock needs {needs}, has {has}");
    h.app.views[i].ws_gear_close_catalog();
    h.frames(20);
}

fn every_item(kind: ThemeKind) {
    let mut h = Harness::new(kind);
    h.size = Vec2::new(1600.0, 1000.0);
    let vehicles = Section::Page(Tab::Vehicles);
    // Creation.
    let i = on(&mut h, "BLUE.chum5", Section::Gear(2));
    let g = item(&h, i, "weapons", "weapon", "Ares Predator V");
    shoot(&mut h, i, "weapon-creation", &g);
    let i = on(&mut h, "Munin.chum5", Section::Gear(0));
    let bag = buy_item(&mut h, i, "gear", "Backpack (Good)", None, None);
    h.app.views[i].doc_mut().apply(Command::SetHoldsItems { guid: bag.clone(), on: true, capacity: Some(4) }).unwrap();
    let kit = buy_item(&mut h, i, "gear", "Medkit", Some(&bag), None);
    shoot(&mut h, i, "container", &bag);
    shoot(&mut h, i, "in-container", &kit);
    let link = buy_item(&mut h, i, "gear", "Hermes Ikon", None, None);
    shoot(&mut h, i, "commlink", &link);
    h.app.views[i].ws_go(Section::Gear(1));
    h.frames(2);
    let coat = buy_item(&mut h, i, "armor", "Armor Jacket", None, None);
    buy_item(&mut h, i, "armormod", "Chemical Protection", Some(&coat), None);
    shoot(&mut h, i, "armor", &coat);
    h.app.views[i].doc_mut().apply(Command::AddCustomDrug { name: "Brew".into(), grade: "Standard".into(), components: vec![("Tank".into(), 0)] }).unwrap();
    h.app.views[i].ws_go(Section::Gear(3));
    h.frames(2);
    let drug = h.app.views[i].ch().items("drugs", "drug")[0].get("guid");
    shoot(&mut h, i, "drug", &drug);
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.frames(2);
    let ware = h.app.views[i].ch().items("cyberwares", "cyberware")[0].get("guid");
    shoot(&mut h, i, "ware", &ware);
    h.app.views[i].ws_go(vehicles);
    h.frames(2);
    let van = buy_item(&mut h, i, "vehicle", "Chrysler-Nissan Bobcat", None, None);
    let snake = buy_item(&mut h, i, "vehicle", "Festo Sewer Snake (Small)", None, None);
    let rack = chummer_core::items::dock::racks(h.app.views[i].ch(), &van)[0].guid.clone();
    h.app.views[i].doc_mut().apply(Command::DockDrone { drone: snake, dock: Some(rack) }).unwrap();
    shoot(&mut h, i, "racks", &van);
    let i = on(&mut h, "Mittens Chargen.chum5", Section::Gear(4));
    let g = h.app.views[i].ch().items("lifestyles", "lifestyle")[0].get("guid");
    shoot(&mut h, i, "lifestyle-advanced", &g);
    // Career.
    let i = on(&mut h, "Pañcama.chum5", Section::Gear(2));
    let g = item(&h, i, "weapons", "weapon", "Mossberg AM-CMDT");
    shoot(&mut h, i, "shotgun", &g);
    let g = item(&h, i, "weapons", "weapon", "Savalette Guardian");
    shoot(&mut h, i, "weapon-career", &g);
    buy_item(&mut h, i, "accessory", "Spare Clip", Some(&g), None);
    // Something to load it with, in a clip and in the gear.
    let d = h.app.views[i].doc_mut();
    let purchase = chummer_core::items::Purchase { qty: 20.0, answer: Some("Heavy Pistols".into()), cost_multiplier: 1.0, ..Default::default() };
    d.apply(Command::AddItem { tag: "gear".into(), record: chummer_core::command::RecordRef { id: String::new(), name: "Ammo: APDS".into() }, purchase }).unwrap();
    let ammo = item(&h, i, "gears", "gear", "Ammo: APDS");
    let d = h.app.views[i].doc_mut();
    d.apply(Command::Reload { weapon: g.clone(), ammo: Some(ammo), count: 6 }).unwrap();
    shoot(&mut h, i, "clips", &g);
    // Its one drop-down: load, the other clip, unload, buy.
    h.click_where("Loaded", |t| t == "6 / 12 APDS");
    h.frames(3);
    h.shot(&format!("{}-dock-loaded-menu", if kind == ThemeKind::Dark { "dark" } else { "light" }));
    for t in ["LOAD", "APDS", "Clip 2 (Spare Clip)", "Unload", "Buy ammunition…"] {
        assert!(h.find_text(t).is_some(), "{t}: {:?}", h.on_screen());
    }
    h.click_text("Unload");
    h.frames(3);
    assert_eq!(chummer_core::play::ammo::remaining(chummer_core::items::edit::find(h.app.views[i].ch(), &g).unwrap()), 0, "unloaded");
    let i = on(&mut h, "Serpent.chum5", vehicles);
    let g = item(&h, i, "vehicles", "vehicle", "Saeder-Krupp LT-21 (Delivery Van)");
    shoot(&mut h, i, "vehicle", &g);
    let g = item(&h, i, "vehicles", "vehicle", "Steel Lynx Combat Drone (Large)");
    let mount = chummer_core::items::edit::children(h.app.views[i].ch(), &g).into_iter().find(|(_, t, _)| t == "weaponmount").unwrap().0;
    shoot(&mut h, i, "mount", &mount);
    if let Some(gun) = chummer_core::items::edit::children(h.app.views[i].ch(), &mount).into_iter().find(|(_, t, _)| t == "weapon") {
        shoot(&mut h, i, "mounted-weapon", &gun.0);
    }
    h.app.views[i].ws_go(Section::Gear(4));
    h.frames(2);
    let g = h.app.views[i].ch().items("lifestyles", "lifestyle")[0].get("guid");
    shoot(&mut h, i, "lifestyle", &g);
}

#[test]
fn dock_shows_every_item_whole_dark() {
    every_item(ThemeKind::Dark);
}

#[test]
fn dock_shows_every_item_whole_light() {
    every_item(ThemeKind::Light);
}

/// The name renamed in place, "All data…" from the row's menu, the
/// details in the side panel, and a window too short and too narrow.
#[test]
fn dock_in_other_states() {
    for (kind, t) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        let i = on(&mut h, "Serpent.chum5", Section::Page(Tab::Vehicles));
        let van = item(&h, i, "vehicles", "vehicle", "Saeder-Krupp LT-21 (Delivery Van)");
        h.app.views[i].ws_open_details(&van);
        h.frames(4);
        let row = inventory_row(&h, "Saeder-Krupp LT-21 (Delivery Van)").center();
        let title = h.texts.iter().filter(|(t, _)| t == "Saeder-Krupp LT-21 (Delivery Van)").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        h.click_at(title.center());
        h.frames(3);
        h.shot(&format!("{t}-dock-rename"));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(2);
        for pressed in [true, false] {
            h.frame(vec![Event::PointerButton { pos: row, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE }]);
        }
        h.frames(2);
        h.click_where("All data…", |t| t.ends_with("All data…"));
        h.frames(4);
        h.shot(&format!("{t}-dock-all-data"));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(3);
        assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(van.as_str()), "Esc closed the dialog only");
        for (w, height, what) in [(1100.0, 640.0, "short"), (900.0, 1000.0, "narrow")] {
            h.size = Vec2::new(w, height);
            h.frames(6);
            h.shot(&format!("{t}-dock-{what}"));
        }
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.views[i].ws_go(Section::Page(Tab::Common));
        h.app.views[i].ws_open_details(&van);
        h.frames(4);
        h.shot(&format!("{t}-dock-side"));
    }
}

/// A lifestyle's qualities are rows under it; selected, the catalog sells
/// what goes into it.
#[test]
fn lifestyle_qualities_nest_and_come_from_the_catalog() {
    for kind in [ThemeKind::Dark, ThemeKind::Light] {
        let mut h = Harness::new(kind);
        crate::prefs::Catalog { always: true, ..Default::default() }.set(&h.ctx).unwrap();
        let i = h.open(&fixture("Mittens Chargen.chum5"));
        h.size = WIDE;
        h.app.views[i].ws_go(Section::Gear(4));
        h.frames(10);
        let home = buy_item(&mut h, i, "lifestyle", "Bolt Hole", None, Some("Basement"));
        buy_item(&mut h, i, "lifestylequality", "Workshop/Facility", Some(&home), Some("Demolitions"));
        buy_item(&mut h, i, "lifestylequality", "Obscure/Difficult to Find", Some(&home), None);
        h.frames(4);
        assert!(h.find_text("Workshop/Facility").is_some(), "nested: {:?}", h.on_screen());
        h.click_where("the lifestyle", |t| t == "Basement");
        h.frames(20);
        assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(home.as_str()));
        assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["lifestylequality"], Some("lifestylequality")));
        catalog_search(&mut h, i, "Dug a Hole");
        h.frames(6);
        h.frames(14);
        h.shot(&format!("{}-lifestyle-qualities", if kind == ThemeKind::Dark { "dark" } else { "light" }));
        h.click_text("Add");
        h.frames(6);
        let names: Vec<String> = chummer_core::items::edit::children(h.app.views[i].ch(), &home).into_iter().map(|c| c.2).collect();
        assert!(names.iter().any(|n| n == "Dug a Hole"), "{names:?}: {:?}", h.on_screen());
        h.shot(&format!("{}-lifestyle-qualities-added", if kind == ThemeKind::Dark { "dark" } else { "light" }));
    }
}
