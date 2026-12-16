//! The item pages show the selected item's details under its row, with
//! no side panel.

use super::*;

/// A drone on the Vehicles page: a click selects it, Enter (or a double
/// click) opens its details under its row (custom name, cost, mod slots,
/// its monitors), the side panel hidden; a custom name typed there; Esc
/// closes them, a second Esc drops the selection. Then a ware item, and the light theme.
#[test]
fn item_details_under_the_row() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let car = buy_item(&mut h, i, "vehicle", "Ford Americar (Sedan)", None, None);
    h.frames(2);
    h.click_at(inventory_row(&h, "Ford Americar (Sedan)").center());
    h.frames(4);
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(car.as_str()));
    assert!(h.find_text("Mod Slots").is_none(), "a click only selects: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(4);
    assert!(h.find_text("Custom name").is_some() && h.find_text("Mod Slots").is_some(), "the details under the row: {:?}", h.on_screen());
    assert!(h.find_text("Karma Summary").is_none(), "no side panel: {:?}", h.on_screen());
    // Under the row: below it, inside the inventory.
    let row = inventory_row(&h, "Ford Americar (Sedan)");
    let field = h.find_text("Custom name").unwrap();
    assert!(field.top() > row.bottom(), "the details are under the row: {row:?} {field:?}");
    h.shot("dark-item-details-vehicle");
    // The row's caret folds the details like the rest; it stays selected.
    let caret = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::CARET_DOWN && (r.center().y - row.center().y).abs() < 8.0 && r.right() < row.left()).map(|(_, r)| *r).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("the row's caret: {:?}", h.on_screen()));
    h.click_at(caret.center());
    h.frames(3);
    assert!(h.find_text("Mod Slots").is_none(), "folded: {:?}", h.on_screen());
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(car.as_str()));
    let caret = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::CARET_RIGHT && (r.center().y - row.center().y).abs() < 8.0).map(|(_, r)| *r).next().expect("folded caret");
    h.click_at(caret.center());
    h.frames(3);
    assert!(h.find_text("Mod Slots").is_some(), "open again");
    // A custom name, typed in the details.
    // The field: the right one of the label and the field's hint.
    let at = h.texts.iter().filter(|(t, _)| t == "Custom name").map(|(_, r)| *r).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    h.click_at(at.center());
    h.frames(2);
    h.type_text("Old Faithful");
    h.key(Key::Tab, Modifiers::NONE);
    h.frames(3);
    let name = h.app.views[i].ch().items("vehicles", "vehicle").iter().find(|v| v.get("guid") == car).map(|v| v.get("vehiclename")).unwrap_or_default();
    assert_eq!(name, "Old Faithful");
    // Esc closes them (the row now shows its custom name), then drops
    // the selection.
    let row = h.find_where(|t| t.contains("Old Faithful")).unwrap_or_else(|| panic!("the renamed row: {:?}", h.on_screen()));
    h.click_at(row.center());
    h.frames(2);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert!(h.find_text("Mod Slots").is_none(), "Esc closed the details");
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(car.as_str()));
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert!(h.app.views[i].item_editor_guid().is_none(), "a second Esc drops the selection");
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
    assert!(h.find_text("Cost").is_some() && h.find_text("Essence").is_some(), "{:?}", h.on_screen());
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
