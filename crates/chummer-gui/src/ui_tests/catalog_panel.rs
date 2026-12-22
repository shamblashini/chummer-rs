//! The catalog beside the item pages: which side it is on and how it
//! opens (Settings), the line saying what it is limited to, and letting
//! go of that; its shots (target/shots/*-catalog-*).

use super::*;
use crate::prefs::Catalog;

fn on(h: &mut Harness, name: &str, page: Section) -> usize {
    let i = h.open(&fixture(name));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(page);
    h.frames(2);
    // (The import's toast lies over the catalog.)
    h.app.status = None;
    i
}

fn only(h: &Harness) -> bool {
    h.find_where(|t| t.starts_with("Only what fits")).is_some()
}

/// Always open, on the left: there on every item page with the page's
/// kind, the keys with the inventory; its arrows fold it for this page.
#[test]
fn catalog_always_open_and_on_the_left() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    Catalog { left: true, always: true }.set(&h.ctx).unwrap();
    let i = on(&mut h, "Munin.chum5", Section::Gear(0));
    h.frames(20);
    let x = |h: &Harness, t: &str| h.find_where(|s| s == t).unwrap_or_else(|| panic!("{t}: {:?}", h.on_screen())).left();
    assert!(x(&h, "Catalog") < x(&h, "Your gear"), "on the left");
    assert!(!h.ctx.wants_keyboard_input(), "the keys stay with the inventory");
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(3);
    assert_eq!(h.app.views[i].ws_catalog_kinds().0, ["vehicle", "mod"], "the page's kinds");
    // Folded here only.
    h.click_where("the fold arrows", |t| t == crate::workspace::icons::CARET_DOUBLE_LEFT);
    h.frames(20);
    assert!(!catalog_shown(&h), "folded: {:?}", h.on_screen());
    h.app.views[i].ws_go(Section::Gear(2));
    h.frames(20);
    assert!(catalog_shown(&h), "open again on another page");
}

/// Selecting an item that takes things limits the catalog to them, and
/// the catalog says so; "Show everything", Esc and a click on nothing
/// (the page's ground, the table's blank part) each let go of it.
#[test]
fn catalog_says_what_it_is_limited_to() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 1000.0);
    let i = on(&mut h, "Munin.chum5", Section::Gear(1));
    buy_item(&mut h, i, "armor", "Armor Jacket", None, None);
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 1), "armor");
    h.frames(20);
    assert!(!only(&h));
    let select = |h: &mut Harness| {
        h.frames(30);
        let at = inventory_row(h, "Armor Jacket").center();
        h.click_at(at);
        h.frames(16);
        assert!(only(h), "{:?}", h.on_screen());
    };
    select(&mut h);
    h.click_where("Show everything", |t| t.ends_with("Show everything"));
    h.frames(3);
    assert!(!only(&h), "everything again");
    assert!(h.app.views[i].item_editor_guid().is_some(), "the item stays selected");
    h.app.views[i].ws_go(Section::Gear(1));
    // The blank part of the table, above its footer.
    let blank = |h: &Harness| Pos2::new(inventory_row(h, "Armor Jacket").left() + 60.0, h.find_where(|t| t.ends_with("items") || t.ends_with("item")).expect("the footer").top() - 24.0);
    let at = blank(&h);
    h.click_at(at);
    h.frames(3);
    assert_eq!(h.app.views[i].item_editor_guid(), None, "a click on nothing lets go");
    select(&mut h);
    let at = blank(&h);
    h.click_at(at);
    h.frames(3);
    assert!(!only(&h) && h.app.views[i].item_editor_guid().is_none(), "and of the target");
    // Between the panel and the catalog.
    select(&mut h);
    let gap = Pos2::new(h.find_where(|s| s == "Catalog").unwrap().left() - 40.0, 400.0);
    h.click_at(gap);
    h.frames(3);
    assert!(h.app.views[i].item_editor_guid().is_none(), "the page's ground");
    // Not between the catalog's or the details' controls.
    select(&mut h);
    let title = h.find_where(|s| s == "Catalog").unwrap().center();
    h.click_at(title);
    h.frames(3);
    assert!(only(&h), "a click in the catalog keeps it");
}

/// Every state of the catalog in both themes.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_panel() {
    for (kind, t) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        for (w, tall) in [(1500.0, 1000.0), (1280.0, 900.0), (1000.0, 900.0)] {
            h.size = Vec2::new(w, tall);
            h.close_all();
            Catalog { left: w == 1280.0, always: true }.set(&h.ctx).unwrap();
            let i = on(&mut h, "Munin.chum5", Section::Gear(0));
            h.frames(20);
            h.shot(&format!("{t}-catalog-{w}-gear"));
            catalog_search(&mut h, i, "Fake SIN");
            h.frames(6);
            h.shot(&format!("{t}-catalog-{w}-sin"));
            let link = buy_item(&mut h, i, "gear", "MCT-3500", None, None);
            h.app.views[i].ws_select_item((Tab::StreetGear, 0), &link);
            h.frames(10);
            h.shot(&format!("{t}-catalog-{w}-into"));
            h.app.views[i].ws_go(Section::Gear(2));
            h.frames(10);
            for what in ["Katana", "Ares Predator", "Spare Clip"] {
                catalog_search(&mut h, i, what);
                h.frames(6);
                h.shot(&format!("{t}-catalog-{w}-{}", what.split(' ').next().unwrap().to_lowercase()));
            }
            h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
            h.frames(10);
            catalog_search(&mut h, i, "Sikorsky");
            h.frames(6);
            h.shot(&format!("{t}-catalog-{w}-vehicle"));
            h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
            h.frames(10);
            catalog_search(&mut h, i, "Wired Reflexes");
            h.frames(6);
            h.shot(&format!("{t}-catalog-{w}-ware"));
            h.app.views[i].ws_go(Section::Gear(4));
            h.frames(10);
            h.shot(&format!("{t}-catalog-{w}-lifestyles"));
            h.app.views[i].ws_gear_close_catalog();
            Catalog { left: w == 1280.0, always: false }.set(&h.ctx).unwrap();
            h.frames(20);
            h.shot(&format!("{t}-catalog-{w}-folded"));
        }
        h.size = Vec2::new(1280.0, 900.0);
        h.app.open_settings(crate::settings_page::Part::Appearance);
        h.frames(20);
        h.shot(&format!("{t}-catalog-settings"));
    }
}
