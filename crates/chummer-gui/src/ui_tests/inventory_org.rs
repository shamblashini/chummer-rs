//! Inventory organisation (docs/design/inventory-organisation.md): a
//! bag's fill bar, a drag between rows, the loadout pills, a vehicle's
//! rack strip. Each in both themes.

use super::*;
use chummer_core::command::Command;

/// Press on `from`, move to `to` in steps (the drag shows), hold there.
fn drag_to(h: &mut Harness, from: Pos2, to: Pos2) {
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
    for k in 1..=8 {
        let p = from + (to - from) * (k as f32 / 8.0);
        h.frame(vec![Event::PointerMoved(p)]);
    }
    h.frames(2);
}

fn release(h: &mut Harness, at: Pos2) {
    h.frame(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }]);
    h.frames(3);
}

fn themes() -> [(ThemeKind, &'static str); 2] {
    [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")]
}

/// A backpack made to hold items shows how full it is; a medkit dragged
/// onto it goes in (the row lit while held over it).
#[test]
fn a_backpack_fills_up() {
    for (theme, t) in themes() {
        let mut h = Harness::new(theme);
        h.size = TALL;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Gear(0));
        h.frames(2);
        let bag = buy_item(&mut h, i, "gear", "Backpack (Good)", None, None);
        h.app.views[i].doc_mut().apply(Command::SetHoldsItems { guid: bag.clone(), on: true, capacity: Some(4) }).unwrap();
        buy_item(&mut h, i, "gear", "Flashlight", Some(&bag), None);
        buy_item(&mut h, i, "gear", "Myomeric Rope (10m)", Some(&bag), None);
        let kit = buy_item(&mut h, i, "gear", "Medkit", None, None);
        h.frames(3);
        assert!(h.find_text("2/4").is_some(), "the bag's fill: {:?}", h.on_screen());
        h.shot(&format!("{t}-container-fill"));
        let from = inventory_row(&h, "Medkit").center();
        let to = inventory_row(&h, "Backpack (Good)").center();
        drag_to(&mut h, from, to);
        h.shot(&format!("{t}-drag-into-container"));
        release(&mut h, to);
        assert_eq!(chummer_core::items::edit::parent(h.app.views[i].ch(), &kit).map(|p| p.get("guid")).as_deref(), Some(bag.as_str()), "in the bag");
    }
}

/// A row dragged to the top edge of another goes before it: a line shows
/// where while it is held.
#[test]
fn a_drag_between_rows_reorders() {
    for (theme, t) in themes() {
        let mut h = Harness::new(theme);
        h.size = TALL;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Gear(0));
        h.frames(2);
        let a = buy_item(&mut h, i, "gear", "Flashlight", None, None);
        let b = buy_item(&mut h, i, "gear", "Myomeric Rope (10m)", None, None);
        h.frames(3);
        let from = inventory_row(&h, "Myomeric Rope (10m)").center();
        let row = inventory_row(&h, "Flashlight");
        let to = egui::pos2(row.center().x, row.top() + 2.0);
        drag_to(&mut h, from, to);
        h.shot(&format!("{t}-drag-reorder"));
        release(&mut h, to);
        let order: Vec<String> = h.app.views[i].ch().items("gears", "gear").iter().map(|g| g.get("guid")).filter(|g| *g == a || *g == b).collect();
        assert_eq!(order, [b.clone(), a.clone()], "the rope before the flashlight");
    }
}

/// The loadout pills in the gear page's head: a click switches what is
/// equipped; what the loadout leaves out shows at home.
#[test]
fn loadout_pills_switch_kit() {
    for (theme, t) in themes() {
        let mut h = Harness::new(theme);
        h.size = TALL;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Gear(0));
        h.frames(2);
        let torch = buy_item(&mut h, i, "gear", "Flashlight", None, None);
        let d = h.app.views[i].doc_mut();
        d.apply(Command::SaveLoadout { name: "Heavy".into() }).unwrap();
        d.apply(Command::SaveLoadout { name: "Infiltration".into() }).unwrap();
        d.apply(Command::SetItemEquipped { guid: torch.clone(), on: false }).unwrap();
        h.frames(3);
        assert!(h.find_text("Heavy").is_some() && h.find_text("Infiltration").is_some(), "the pills: {:?}", h.on_screen());
        h.shot(&format!("{t}-loadout-pills"));
        h.click_text("Heavy");
        h.frames(3);
        let on = chummer_core::items::edit::find(h.app.views[i].ch(), &torch).unwrap().get_bool("equipped");
        assert_eq!(on, Some(true), "Heavy takes the flashlight");
    }
}

/// A van's details show its drone racks; a drone dragged onto a socket
/// it fits rides there.
#[test]
fn rack_strip_takes_a_drone() {
    for (theme, t) in themes() {
        let mut h = Harness::new(theme);
        h.size = TALL;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
        h.frames(2);
        let van = buy_item(&mut h, i, "vehicle", "Chrysler-Nissan Bobcat", None, None);
        let snake = buy_item(&mut h, i, "vehicle", "Festo Sewer Snake (Small)", None, None);
        buy_item(&mut h, i, "vehicle", "Ares Cheetah (Medium)", None, None);
        h.frames(3);
        h.click_at(inventory_row(&h, "Chrysler-Nissan Bobcat").center());
        h.frames(4);
        assert!(h.find_text("SMALL").is_some(), "the rack strip: {:?}", h.on_screen());
        let socket = h.find_text("SMALL").unwrap();
        let from = inventory_row(&h, "Festo Sewer Snake (Small)").center();
        let to = egui::pos2(socket.center().x, socket.center().y + 10.0);
        drag_to(&mut h, from, to);
        release(&mut h, to);
        let dock = chummer_core::items::dock::dock_of(h.app.views[i].ch(), &snake);
        assert!(dock.is_some_and(|d| d.0 == van && d.2.is_some()), "racked in the van ({:?})", h.app.status);
        h.shot(&format!("{t}-rack-strip"));
    }
}
