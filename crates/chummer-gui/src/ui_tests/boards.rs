//! The GM's Boards tab, driven with the mouse and keyboard.

use super::*;
use chummer_core::campaign::scene::{Kind, SceneKind, Visibility};

/// Press at `from`, move to `to` in steps, release.
fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        h.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
    }
    h.frame(vec![button(to, false)]);
    h.frames(2);
}

fn board(h: &Harness) -> &chummer_core::campaign::scene::Scene {
    let gm = h.app.gm.as_ref().unwrap();
    gm.campaign.scenes.iter().find(|s| Some(s.id) == gm.boards.open).expect("a board is open")
}

fn boards_page(kind: ThemeKind) -> Harness {
    let (mut h, _) = gm_with_campaign(kind);
    h.frames(3);
    h
}

/// The battle map's place menu (Ctrl+K): type `query`, Enter.
fn place(h: &mut Harness, query: &str) {
    h.key(Key::A, Modifiers::SHIFT);
    h.frames(1);
    assert!(h.app.gm.as_ref().unwrap().battle.canvas.place.open, "Shift+A opens the add menu on a battle map");
    h.type_text(query);
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
}

/// A campaign member's token from the place menu, in the middle of the view.
fn place_member(h: &mut Harness, name: &str) {
    place(h, name);
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    h.click_at(view.center());
    h.frames(3);
}

/// A new board or battle map from the tab bar's + menu: its own tab
/// opens, the name field ready to type in.
fn new_scene(h: &mut Harness, kind: SceneKind) {
    // The + on the tab bar: on the Table tab's row.
    let row = h.find_text("Table").expect("the Table tab");
    let plus = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::PLUS && (r.center().y - row.center().y).abs() < 8.0).map(|(_, r)| *r).next().unwrap_or_else(|| panic!("the tab bar's +: {:?}", h.on_screen()));
    h.click_at(plus.center());
    h.frames(2);
    let label = if kind == SceneKind::Battle { "New battle map" } else { "New board" };
    h.click_where(label, |t| t.ends_with(label));
    h.frames(3);
    let gm = h.app.gm.as_ref().unwrap();
    assert!(matches!(gm.page, crate::gm_screen::drawer::GmPage::Scene(k, _) if k == kind), "{:?}", gm.page);
}

/// Make a board and name it; add a note by keyboard and mouse, write in it,
/// drag it, undo and redo the drag, delete it and undo that; share the board.
#[test]
fn gm_board_notes_drag_undo_and_share() {
    let mut h = boards_page(ThemeKind::Dark);
    new_scene(&mut h, SceneKind::Board);
    for _ in 0..12 {
        h.key(Key::Backspace, Modifiers::NONE);
    }
    h.type_text("Leads");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(board(&h).name, "Leads");
    assert_eq!(board(&h).kind, SceneKind::Board);

    // Focus the canvas, take the Note tool, place a note and write in it.
    let c = Pos2::new(h.size.x * 0.55, h.size.y * 0.5);
    h.click_at(c);
    h.key(Key::N, Modifiers::NONE);
    h.click_at(c);
    h.frames(2);
    h.type_text("Who hired Ghost?");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    let notes: Vec<_> = board(&h).objects.iter().filter(|o| matches!(&o.kind, Kind::Note { text, .. } if text == "Who hired Ghost?")).collect();
    assert_eq!(notes.len(), 1, "{:?}", board(&h).objects);
    let id = notes[0].id;
    let x0 = notes[0].x;
    assert!(h.find_text("Who hired Ghost?").is_some(), "the note's text is drawn: {:?}", h.on_screen());

    // Drag it right by 120 points.
    drag(&mut h, c, c + Vec2::new(120.0, 0.0));
    let x1 = board(&h).get(id).unwrap().x;
    assert!(x1 - x0 > 50.0, "moved from {x0} to {x1}");
    h.key(Key::Z, Modifiers::COMMAND);
    assert_eq!(board(&h).get(id).unwrap().x, x0, "undo puts it back");
    h.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(board(&h).get(id).unwrap().x, x1, "redo moves it again");

    // Delete the selected note; undo brings it back.
    h.key(Key::Delete, Modifiers::NONE);
    assert!(board(&h).get(id).is_none());
    h.key(Key::Z, Modifiers::COMMAND);
    assert!(board(&h).get(id).is_some());

    // Share it with the players: the chip, then the confirm.
    h.click_text("GM only");
    h.click_text("All players");
    h.click_text("Show to them");
    h.frames(2);
    assert_eq!(board(&h).visibility, Visibility::Players);
    assert!(h.app.gm.as_ref().unwrap().campaign.scenes.iter().any(|s| s.visibility.shared()));
}

/// A rectangle drawn with the mouse, an arrow, text; then the shot.
#[test]
fn gm_board_shapes_and_shot() {
    let mut h = boards_page(ThemeKind::Dark);
    new_scene(&mut h, SceneKind::Board);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let c = Pos2::new(h.size.x * 0.55, h.size.y * 0.5);
    h.click_at(c);
    h.key(Key::R, Modifiers::NONE);
    drag(&mut h, c + Vec2::new(-260.0, -160.0), c + Vec2::new(-60.0, -40.0));
    h.key(Key::A, Modifiers::NONE);
    drag(&mut h, c + Vec2::new(-50.0, -100.0), c + Vec2::new(80.0, -20.0));
    h.key(Key::T, Modifiers::NONE);
    h.click_at(c + Vec2::new(-260.0, 60.0));
    h.frames(2);
    h.type_text("Warehouse 7, the docks");
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::N, Modifiers::NONE);
    h.click_at(c + Vec2::new(180.0, 0.0));
    h.frames(2);
    h.type_text("Meet the fixer at 23:00. Bring the chip.");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    let kinds: Vec<&str> = board(&h).objects.iter().map(|o| o.kind.noun()).collect();
    assert_eq!(kinds, ["Rectangle", "Arrow", "Text", "Text box"], "{:?}", board(&h).objects);
    h.shot("dark-board");
}

/// Online: the GM's board reaches a player once shared, and the player's
/// joined campaign page shows it under Boards.
#[test]
fn gm_shares_a_board_with_an_online_player() {
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let rt = h.app.online.handle();
    let gm = gm_session(&h);
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let anna = {
        let _g = rt.enter();
        chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);

    // The GM makes a board with a note; it stays the GM's.
    h.frames(3);
    new_scene(&mut h, SceneKind::Board);
    h.key(Key::Enter, Modifiers::NONE);
    let c = Pos2::new(h.size.x * 0.55, h.size.y * 0.5);
    h.click_at(c);
    h.key(Key::N, Modifiers::NONE);
    h.click_at(c);
    h.frames(2);
    h.type_text("Find the courier");
    h.key(Key::Escape, Modifiers::NONE);
    frames_until(&mut h, "the board on the server", |_| gm.try_replica().is_some_and(|r| r.scenes().confirmed().values().any(|s| s.objects.len() == 1)));
    rt.block_on(anna.sync());
    assert!(anna.replica().scenes().shown().is_empty(), "not shared yet");

    // Shared: Anna's app gets it.
    h.click_text("GM only");
    h.click_text("All players");
    h.click_text("Show to them");
    frames_until(&mut h, "the share on the server", |_| gm.try_replica().is_some_and(|r| r.scenes().outbox().is_empty() && r.scenes().confirmed().values().any(|s| s.visibility == Visibility::Players)));
    frames_until(&mut h, "Anna's copy", |_| anna.try_replica().is_some_and(|r| r.scenes().shown().values().any(|s| s.objects.iter().any(|o| o.kind.text() == Some("Find the courier")))));

    // Anna's joined campaign page: Boards, the board and its note.
    let mut hp = Harness::new(ThemeKind::Dark);
    hp.size = WIDE;
    hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
    let k = crate::workspace::space_key(&gm.link().campaign.to_string());
    hp.app.home = Some(crate::Home::Joined(k));
    frames_until(&mut hp, "the Boards switch", |hp| hp.find_where(|t| t.starts_with("Boards (")).is_some());
    hp.click_where("Boards", |t| t.starts_with("Boards ("));
    frames_until(&mut hp, "the note", |hp| hp.find_text("Find the courier").is_some());
    hp.shot("dark-player-board");
}

/// A battle map: a map picture (the city pipeline's, when on this
/// machine), a character's token dragged three squares (it lands in the
/// middle of a square), a measurement, a blast, and fog revealed around
/// the token.
#[test]
fn gm_battle_map_tokens_measure_blast_fog() {
    use chummer_core::campaign::scene::{Author, Kind, Layer, Object, SceneCmd, TemplateShape};
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    assert_eq!(battle(&h).kind, SceneKind::Battle);
    // The map picture, put in directly (no file dialog in tests).
    // A real map picture from `CHUMMER_BATTLEMAP`, when it is set.
    if let Some(bytes) = std::env::var_os("CHUMMER_BATTLEMAP").and_then(|p| std::fs::read(p).ok()) {
        let img = crate::canvas::images::import_file(&bytes).unwrap();
        let blob = img.clone();
        let (w, hh) = (img.width as f64 / 50.0 * 1.5, img.height as f64 / 50.0 * 1.5);
        let mut o = Object::new(Layer::Map, w / 2.0, hh / 2.0, w, hh, Kind::Image { image: img });
        o.locked = true;
        h.app.gm.as_mut().unwrap().edit_battle(|s| s.apply(&SceneCmd::Add { object: o, index: None }, Author::Gm).unwrap());
        frames_until(&mut h, "the map picture", |h| matches!(crate::canvas::images::Images::of(&h.ctx).lock().unwrap().get(&h.ctx, &blob), crate::canvas::images::Shown::Ready(_)));
    }
    // A token for the first member, from the place menu.
    let (_, name) = members[0].clone();
    place_member(&mut h, &name);
    let token = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { .. })).cloned().expect("a token");
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    let at = cam.to_screen(view, [token.x, token.y]);
    // Three squares right.
    let to = cam.to_screen(view, [token.x + 4.5 + 0.3, token.y]);
    drag(&mut h, at, to);
    let moved = battle(&h).get(token.id).cloned().unwrap();
    assert!(((moved.x - token.x) - 4.5).abs() < 1e-6, "moved {} m: snapped to the square's middle", moved.x - token.x);
    // Measure, then a blast 3 squares wide.
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    h.key(Key::M, Modifiers::NONE);
    // Dragged: a quick look, gone on release.
    drag(&mut h, cam.to_screen(view, [moved.x, moved.y]), cam.to_screen(view, [moved.x - 4.5, moved.y + 3.0]));
    assert!(h.find_where(|t| t.contains(" m (3 sq)")).is_none(), "a dragged measurement goes: {:?}", h.on_screen());
    // Clicked, then clicked again: it stays on the map, as an object.
    h.click_at(cam.to_screen(view, [moved.x, moved.y]));
    h.frame(vec![Event::PointerMoved(cam.to_screen(view, [moved.x - 4.5, moved.y + 3.0]))]);
    h.frames(1);
    assert!(h.find_where(|t| t.contains(" m (3 sq)")).is_some(), "measuring to the pointer: {:?}", h.on_screen());
    h.click_at(cam.to_screen(view, [moved.x - 4.5, moved.y + 3.0]));
    h.frames(2);
    let measures = |h: &Harness| battle(h).objects.iter().filter(|o| matches!(o.kind, Kind::Measure { .. })).map(|o| o.id).collect::<Vec<_>>();
    assert_eq!(measures(&h).len(), 1);
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, crate::canvas::Tool::Select, "back to Select once placed");
    // A second one (M again); both stay.
    h.key(Key::M, Modifiers::NONE);
    h.click_at(cam.to_screen(view, [moved.x, moved.y - 3.0]));
    h.click_at(cam.to_screen(view, [moved.x + 6.0, moved.y - 3.0]));
    h.frames(2);
    assert_eq!(measures(&h).len(), 2);
    h.frame(vec![Event::PointerMoved(view.center() + Vec2::new(0.0, 200.0))]);
    h.frames(2);
    assert!(h.find_where(|t| t.contains("6 m (4 sq)")).is_some() && h.find_where(|t| t.contains(" m (3 sq)")).is_some(), "{:?}", h.on_screen());
    // Selected and deleted: gone.
    h.key(Key::V, Modifiers::NONE);
    h.click_at(cam.to_screen(view, [moved.x + 3.0, moved.y - 3.0]));
    h.key(Key::Delete, Modifiers::NONE);
    h.frames(2);
    assert_eq!(measures(&h).len(), 1, "the second measurement removed");
    place(&mut h, "blast");
    drag(&mut h, cam.to_screen(view, [moved.x - 4.5, moved.y + 3.0]), cam.to_screen(view, [moved.x - 1.5, moved.y + 3.0]));
    assert!(battle(&h).objects.iter().any(|o| matches!(o.kind, Kind::Template { shape: TemplateShape::Circle, .. })));
    // Fog on, then the squares around the token revealed.
    h.click_text("Fog");
    h.frames(2);
    assert!(battle(&h).fog.enabled);
    // Back over the map, F takes the reveal tool.
    h.frame(vec![Event::PointerMoved(view.center())]);
    h.key(Key::F, Modifiers::NONE);
    drag(&mut h, cam.to_screen(view, [moved.x - 6.0, moved.y - 4.0]), cam.to_screen(view, [moved.x + 3.0, moved.y + 4.0]));
    assert!(battle(&h).fog.revealed.len() >= 30, "{}", battle(&h).fog.revealed.len());
    h.key(Key::V, Modifiers::NONE);
    // The squares around the token, not others.
    let b = battle(&h);
    let t = b.cell_at([moved.x, moved.y]);
    assert!(b.fog.revealed.contains(&t) && !b.fog.revealed.contains(&[t[0] + 6, t[1]]));
    h.shot("dark-battle-map");
    // The light theme: the grid still shows; the side panel folds away.
    h.set_kind(ThemeKind::Light);
    h.frames(3);
    h.shot("light-battle-map");
    h.click_where("the panel's fold button", |t| t == crate::workspace::icons::CARET_DOUBLE_RIGHT);
    h.frames(3);
    assert!(!h.app.gm.as_ref().unwrap().side_open);
    h.shot("light-battle-map-folded");
}

/// The city map, on the city folder named by `CHUMMER_CITY` when it is
/// set: the whole city, a district, the streets around a district's label
/// point; that district picked by clicking it; a search for its name.
#[test]
fn gm_city_map_levels_districts_and_search() {
    let Some(dir) = std::env::var_os("CHUMMER_CITY").map(PathBuf::from) else { return };
    if !dir.join("districts.json").is_file() {
        return;
    }
    // A copy of the folder's small files, the GeoPackage linked: the test
    // writes its overrides there, not into the real city.
    let work = scratch().join(format!("city-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::create_dir_all(&work);
    std::fs::copy(dir.join("districts.json"), work.join("districts.json")).unwrap();
    let gpkg = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "gpkg")).unwrap();
    for src in [gpkg.clone(), dir.join("overlays.json"), dir.join("overlays.npz")] {
        let link = work.join(src.file_name().unwrap());
        if src.exists() && !link.exists() {
            std::os::unix::fs::symlink(&src, &link).unwrap();
        }
    }
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::City;
    h.app.gm.as_mut().unwrap().city = Some(crate::citymap::CityMap::open(&work, &h.ctx).unwrap());
    let settle = |h: &mut Harness| {
        h.frames(2);
        frames_until(h, "the tiles", |h| !h.app.gm.as_ref().unwrap().city.as_ref().unwrap().busy());
        h.frames(2);
    };
    settle(&mut h);
    frames_until(&mut h, "the overlays", |h| h.app.gm.as_ref().unwrap().city.as_ref().unwrap().has_overlays());
    h.app.gm.as_mut().unwrap().city.as_mut().unwrap().overlay = crate::citymap::Overlay::Security;
    h.frames(3);
    h.shot("dark-city-whole");
    h.app.gm.as_mut().unwrap().city.as_mut().unwrap().overlay = crate::citymap::Overlay::None;
    // Into the first district, at its label point.
    let (district, at) = {
        let city = h.app.gm.as_ref().unwrap().city.as_ref().unwrap();
        let d = &city.city.districts[0];
        ((d.id.clone(), d.name.clone()), d.label_point_2180)
    };
    h.app.gm.as_mut().unwrap().city.as_mut().unwrap().fly_to = Some(([at[0], -at[1]], 0.3));
    settle(&mut h);
    h.shot("dark-city-district");
    h.app.gm.as_mut().unwrap().city.as_mut().unwrap().fly_to = Some(([at[0], -at[1]], 2.5));
    settle(&mut h);
    // Click the middle: the district there is selected and shown.
    let view = h.app.gm.as_ref().unwrap().city.as_ref().unwrap().canvas.view;
    h.click_at(view.center());
    h.frames(3);
    let picked = h.app.gm.as_ref().unwrap().city.as_ref().unwrap().selected.as_ref().map(|s| s.0.clone());
    assert_eq!(picked.as_deref(), Some(district.0.as_str()), "the district under its label point");
    assert!(h.find_text("2080 NAME").is_some(), "{:?}", h.on_screen());
    h.shot("dark-city-streets");
    // The map takes the app's theme.
    h.set_kind(ThemeKind::Light);
    for _ in 0..3 {
        h.frames(2);
        frames_until(&mut h, "the light tiles", |h| !h.app.gm.as_ref().unwrap().city.as_ref().unwrap().busy());
    }
    h.shot("light-city-streets");
    h.set_kind(ThemeKind::Dark);
    // Search.
    h.click_text("Find a place or district");
    h.type_text(&district.1);
    h.frames(3);
    assert!(h.find_where(|t| t.contains(district.1.as_str())).is_some(), "{:?}", h.on_screen());
}

/// Planning on a battle map: a character's weapon ranges round its
/// token, a route of waypoints, plan steps shown one at a time, and a
/// fragmentation grenade's blast with its falling Damage Value.
#[test]
fn gm_battle_planning_ranges_route_steps_blast() {
    use chummer_core::campaign::scene::{Blast, Kind};
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    let (_, name) = members[0].clone();
    place_member(&mut h, &name);
    let token = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { .. })).cloned().unwrap();
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    // Zoom out so the rings fit.
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 8.0;
    h.app.gm.as_mut().unwrap().battle.canvas.cam.center = [token.x, token.y];
    h.frames(2);
    let cam8 = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    let _ = cam;
    h.click_at(cam8.to_screen(view, [token.x, token.y]));
    h.frames(2);
    // Attack… fans out the weapons (the canvas's Weapons menu is gone);
    // picking one shows its range bands.
    h.click_text("Attack…");
    h.frames(2);
    h.click_where("the taser", |t| t == "Defiance EX Shocker");
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("Short range ")).is_some(), "the short band: {:?}", h.on_screen());
    // Out of aiming, back to planning.
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    // A route: three waypoints and Enter.
    place(&mut h, "route");
    for (dx, dy) in [(3.0, 0.0), (6.0, 6.0), (12.0, 6.0)] {
        h.click_at(cam8.to_screen(view, [token.x + dx, token.y + dy]));
        h.frames(1);
        // Clicks far enough apart in time not to be a double-click.
        h.frames(12);
    }
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let route = battle(&h).objects.iter().find(|o| matches!(&o.kind, Kind::Path { points, .. } if points.len() == 3)).cloned().expect("a route of three waypoints");
    // The route is step 1 of the plan; the viewer shows it step by step.
    h.click_where("later step", |t| t == crate::workspace::icons::PLUS);
    h.frames(2);
    assert_eq!(battle(&h).get(route.id).unwrap().step, 1);
    assert!(h.find_text("Whole plan").is_some());
    // The viewer's "next" arrow: right of its label.
    let label = h.find_text("Whole plan").unwrap();
    let next = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::CARET_RIGHT && (r.center().y - label.center().y).abs() < 6.0 && r.left() > label.right()).map(|(_, r)| *r).next().expect("the next arrow");
    h.click_at(next.center());
    h.frames(2);
    assert!(h.find_text("Step 1 of 1").is_some(), "{:?}", h.on_screen());
    h.click_text("Step 1 of 1");
    h.frames(1);
    // A fragmentation grenade, thrown where the route ends.
    h.app.gm.as_mut().unwrap().battle.canvas.arm(Blast::parse("Grenade: Fragmentation", "18P(f) (-1/m)").unwrap());
    h.click_at(cam8.to_screen(view, [token.x + 12.0, token.y + 6.0]));
    h.frames(3);
    let blast = battle(&h).objects.iter().find_map(|o| match &o.kind {
        Kind::Template { blast: Some(b), .. } => Some(b.clone()),
        _ => None,
    });
    assert_eq!(blast.map(|b| b.reach()), Some(18.0));
    assert!(h.find_where(|t| t.starts_with("FRAGMENTATION 18P(f) −1/m")).is_some(), "{:?}", h.on_screen());
    h.shot("dark-battle-plan");
}

/// Hiding a token from the players: Ctrl+H, the property bar's Hidden /
/// Visible switch, undo; the hidden one is marked on the GM's map.
#[test]
fn gm_battle_hides_and_shows_tokens() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Light);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    for (_, name) in members.iter().take(2) {
        place_member(&mut h, name);
    }
    // The second token a square to the right of the first.
    let tokens: Vec<_> = battle(&h).objects.iter().filter(|o| matches!(o.kind, Kind::Token { .. })).cloned().collect();
    assert_eq!(tokens.len(), 2);
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    drag(&mut h, cam.to_screen(view, [tokens[1].x, tokens[1].y]), cam.to_screen(view, [tokens[1].x + 3.0, tokens[1].y]));
    let id = tokens[0].id;
    let hidden = |h: &Harness| battle(h).get(id).unwrap().hidden;
    assert!(!hidden(&h));
    // Select the first; Ctrl+H hides it.
    h.click_at(cam.to_screen(view, [tokens[0].x, tokens[0].y]));
    h.key(Key::H, Modifiers::COMMAND);
    h.frames(2);
    assert!(hidden(&h), "Ctrl+H hides it");
    assert!(h.find_where(|t| t.ends_with("Hidden from players")).is_some(), "the switch says so: {:?}", h.on_screen());
    let mut shared = battle(&h);
    shared.visibility = Visibility::Players;
    let seen = shared.player_view();
    assert!(seen.get(id).is_none() && seen.get(tokens[1].id).is_some(), "the hidden one is not sent to the players");
    h.shot("light-battle-hidden-token");
    // The switch shows it again; undo hides it again.
    h.click_where("Hidden from players", |t| t.ends_with("Hidden from players"));
    h.frames(2);
    assert!(!hidden(&h));
    h.frame(vec![Event::PointerMoved(view.center() + Vec2::new(0.0, 150.0))]);
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert!(hidden(&h), "undo");
}

/// A board's name is renamed where it is shown; its tab's right-click
/// menu duplicates and deletes it. A board has no side panel.
#[test]
fn gm_board_rename_in_place_duplicate_delete_from_tab() {
    let mut h = boards_page(ThemeKind::Dark);
    new_scene(&mut h, SceneKind::Board);
    // Made with its name selected: typing replaces it.
    h.type_text("Leads");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(board(&h).name, "Leads");
    assert!(h.find_text("TOOLS").is_none() && h.find_text("NAME").is_none(), "no side panel on a board: {:?}", h.on_screen());
    // Click the name in the header; Esc keeps the old one, Enter the new.
    let header = |h: &Harness| h.texts.iter().filter(|(t, _)| t == "Leads").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).expect("the header's name");
    let at = header(&h).center();
    h.click_at(at);
    h.frames(2);
    h.type_text("Nope");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    assert_eq!(board(&h).name, "Leads");
    h.click_at(at);
    h.frames(2);
    h.type_text("Runners' leads");
    h.shot("dark-board-rename");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(board(&h).name, "Runners' leads");
    // The tab's menu: Duplicate opens the copy in a tab of its own.
    let right_click = |h: &mut Harness, label: &str| {
        // The tab: the highest of the texts so named.
        let r = h.texts.iter().filter(|(t, _)| t == label).map(|(_, r)| *r).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("no tab {label:?}: {:?}", h.on_screen()));
        let pos = r.center();
        h.frame(vec![Event::PointerMoved(pos)]);
        h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
        h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
        h.frames(2);
    };
    right_click(&mut h, "Runners' leads");
    h.click_where("Duplicate", |t| t.ends_with("Duplicate"));
    h.frames(3);
    assert!(h.find_text("Runners' leads (copy)").is_some(), "the copy's tab: {:?}", h.on_screen());
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.scenes.len(), 2);
    // Delete, confirmed in its submenu; its tab goes.
    right_click(&mut h, "Runners' leads (copy)");
    h.click_where("Delete", |t| t.ends_with("Delete…"));
    h.frames(2);
    h.click_where("the confirmation", |t| t.ends_with("Delete for everyone (no undo)"));
    h.frames(3);
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.scenes.len(), 1);
    assert!(h.find_text("Runners' leads (copy)").is_none(), "{:?}", h.on_screen());
    h.shot("dark-board-header");
}

/// The tab bar's + menu: a closed board under Recent opens again; Open…
/// (Ctrl+O) searches what the app knows, with a file as the first choice.
#[test]
fn gm_recent_and_open_dialog() {
    let mut h = boards_page(ThemeKind::Dark);
    new_scene(&mut h, SceneKind::Board);
    h.type_text("Contacts");
    h.key(Key::Enter, Modifiers::NONE);
    new_scene(&mut h, SceneKind::Battle);
    h.type_text("Warehouse");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let page = |h: &Harness| h.app.gm.as_ref().unwrap().page;
    let contacts = h.app.gm.as_ref().unwrap().campaign.scenes.iter().find(|s| s.name == "Contacts").unwrap().id;
    // Close the Contacts tab (its ×).
    let tab = h.texts.iter().filter(|(t, _)| t == "Contacts").map(|(_, r)| *r).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    let x = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::X && (r.center().y - tab.center().y).abs() < 8.0 && r.left() > tab.right() - 2.0).map(|(_, r)| *r).min_by(|a, b| a.left().total_cmp(&b.left())).expect("its close button");
    h.click_at(x.center());
    h.frames(3);
    assert!(!h.app.ws.gm_tabs.0.contains(&crate::gm_screen::drawer::GmPage::Scene(SceneKind::Board, contacts)));
    // + → Recent → Contacts.
    let row = h.find_text("Table").unwrap();
    let plus = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::PLUS && (r.center().y - row.center().y).abs() < 8.0).map(|(_, r)| *r).next().unwrap();
    h.click_at(plus.center());
    h.frames(2);
    assert!(h.find_text("RECENT").is_some(), "{:?}", h.on_screen());
    h.shot("dark-plus-menu");
    h.click_where("Contacts under Recent", |t| t.ends_with("Contacts"));
    h.frames(3);
    assert_eq!(page(&h), crate::gm_screen::drawer::GmPage::Scene(SceneKind::Board, contacts));
    // Ctrl+O: the Open dialog; From a file comes first; a search finds the map.
    h.key(Key::O, Modifiers::COMMAND);
    h.frames(2);
    assert!(h.app.ws.palette.open && h.app.ws.palette.opening);
    assert!(h.find_text("From a file…").is_some() && h.find_text("Activity").is_some(), "{:?}", h.on_screen());
    h.shot("dark-open-dialog");
    h.type_text("wareh");
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert!(matches!(page(&h), crate::gm_screen::drawer::GmPage::Scene(SceneKind::Battle, _)), "{:?}", page(&h));
    assert!(!h.app.ws.palette.open);
}

/// The battle map's tactical style: every side, domain and icon, the
/// templates by kind, a ruler and waypoints, on the dark ground and grid.
#[test]
fn battle_tactical_style_sheet() {
    use chummer_core::campaign::scene::{Author, Blast, Domain, Icon, Kind, Layer, Object, Rgba, SceneCmd, Side, TemplateKind, TemplateShape};
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let mut objs = Vec::new();
    // Symbols: a row per side, the icons across; then the domains.
    for (row, side) in Side::ALL.into_iter().enumerate() {
        for (col, icon) in Icon::ALL.into_iter().enumerate() {
            let domain = if icon == Icon::Spirit { Domain::Astral } else { Domain::Ground };
            objs.push(Object::new(Layer::Tokens, 1.5 + col as f64 * 3.0, 1.5 + row as f64 * 2.4, 1.38, 1.38, Kind::Token { label: String::new(), color: Rgba::TRANSPARENT, image: None, member: None, side, domain, icon, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: None }));
        }
    }
    for (col, domain) in Domain::ALL.into_iter().enumerate() {
        objs.push(Object::new(Layer::Tokens, 1.5 + col as f64 * 6.0, 12.0, 1.38, 1.38, Kind::Token { label: format!("K{}", col + 1), color: Rgba::TRANSPARENT, image: None, member: None, side: Side::Hostile, domain, icon: Icon::Drone, look: Default::default(), walk: 0.0, moved: 0.0, moved_turn: 0, path: Vec::new(), state: Default::default(), vehicle: None }));
    }
    let tpl = |x: f64, y: f64, shape: TemplateShape, kind: TemplateKind, reach: [f64; 2], blast: Option<Blast>| {
        Object::new(Layer::Objects, x, y, 1.0, 1.0, Kind::Template { shape, points: [[0.0, 0.0], reach], color: Rgba::TRANSPARENT, blast, kind, label: String::new() })
    };
    let frag = Blast::parse("Grenade: Fragmentation", "18P(f) (-1/m)");
    objs.push(tpl(36.0, 6.0, TemplateShape::Circle, TemplateKind::Blast, [5.0, 0.0], frag));
    objs.push(tpl(50.0, 6.0, TemplateShape::Circle, TemplateKind::Strike, [3.0, 0.0], None));
    objs.push(tpl(36.0, 20.0, TemplateShape::Circle, TemplateKind::Spell, [4.0, 0.0], None));
    objs.push(tpl(48.0, 20.0, TemplateShape::Circle, TemplateKind::Sensor, [5.0, 0.0], None));
    objs.push(tpl(58.0, 20.0, TemplateShape::Circle, TemplateKind::Fire, [3.0, 0.0], None));
    objs.push(tpl(6.0, 20.0, TemplateShape::Cone { angle: 30.0 }, TemplateKind::Cone, [0.0, 8.0], None));
    objs.push(tpl(14.0, 20.0, TemplateShape::Cone { angle: 22.0 }, TemplateKind::Flamer, [0.0, 7.0], None));
    objs.push(tpl(20.0, 32.0, TemplateShape::Line { width: 3.0 }, TemplateKind::Zone, [10.0, 0.0], None));
    objs.push(tpl(36.0, 32.0, TemplateShape::Line { width: 1.0 }, TemplateKind::Ward, [8.0, -2.0], None));
    objs.push(Object::new(Layer::Objects, 6.0, 34.0, 1.0, 1.0, Kind::Measure { points: [[-4.0, 0.0], [8.0, -3.0]] }));
    objs.push(Object::new(Layer::Objects, 52.0, 32.0, 1.0, 1.0, Kind::Path { points: vec![[-4.0, 3.0], [-1.0, -3.0], [4.0, -2.0], [6.0, 3.0]], color: Rgba::TRANSPARENT }));
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            for o in objs {
                s.apply(&SceneCmd::Add { object: o, index: None }, Author::Gm).unwrap();
            }
        });
    }
    h.frames(2);
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 22.0;
    h.app.gm.as_mut().unwrap().battle.canvas.cam.center = [32.0, 18.0];
    h.frames(3);
    assert!(h.find_where(|t| t.contains("FRAGMENTATION 18P")).is_some(), "the blast's label: {:?}", h.on_screen());
    h.shot("dark-battle-tactical");
    h.set_kind(ThemeKind::Light);
    h.frames(3);
    h.shot("light-battle-tactical");
}

/// A battle map from the city (when `CHUMMER_CITY` is set): mark an area
/// by dragging over it; the map opens in a tab of its own with the picture, the
/// grid on its squares, buildings, walls and trees as shapes, no labels.
#[test]
fn gm_battle_map_from_the_city() {
    use chummer_core::campaign::scene::{Kind, Layer};
    let Some(dir) = std::env::var_os("CHUMMER_CITY").map(PathBuf::from) else { return };
    if !dir.join("districts.json").is_file() {
        return;
    }
    let work = scratch().join(format!("citybm-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::create_dir_all(&work);
    std::fs::copy(dir.join("districts.json"), work.join("districts.json")).unwrap();
    let gpkg = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "gpkg")).unwrap();
    for src in [gpkg.clone(), dir.join("overlays.json"), dir.join("overlays.npz")] {
        let link = work.join(src.file_name().unwrap());
        if src.exists() && !link.exists() {
            std::os::unix::fs::symlink(&src, &link).unwrap();
        }
    }
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::City;
    h.app.gm.as_mut().unwrap().city = Some(crate::citymap::CityMap::open(&work, &h.ctx).unwrap());
    h.frames(3);
    frames_until(&mut h, "the overlays", |h| h.app.gm.as_ref().unwrap().city.as_ref().unwrap().has_overlays());
    // Into the first district, then pick a square there.
    let at = h.app.gm.as_ref().unwrap().city.as_ref().unwrap().city.districts[0].label_point_2180;
    h.app.gm.as_mut().unwrap().city.as_mut().unwrap().fly_to = Some(([at[0], -at[1]], 1.5));
    h.frames(3);
    // The overlay switch still answers (it used to share ids with another).
    h.click_text("Security");
    h.frames(2);
    h.click_text("None");
    h.frames(2);
    assert_eq!(h.app.gm.as_ref().unwrap().city.as_ref().unwrap().overlay, crate::citymap::Overlay::None);
    // No trees this time.
    h.click_text("Trees");
    h.frames(2);
    assert!(!h.app.gm.as_ref().unwrap().city.as_ref().unwrap().bring.trees);
    h.click_text("Mark an area…");
    h.frames(2);
    assert!(h.app.gm.as_ref().unwrap().city.as_ref().unwrap().picking);
    // Drag over about 120 × 80 m (1.5 points a metre).
    let view = h.app.gm.as_ref().unwrap().city.as_ref().unwrap().canvas.view;
    let c = view.center();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (a, z) = (c - Vec2::new(90.0, 60.0), c + Vec2::new(90.0, 60.0));
    h.frame(vec![Event::PointerMoved(a)]);
    h.frame(vec![button(a, true)]);
    for i in 1..=6 {
        h.frame(vec![Event::PointerMoved(a + (z - a) * (i as f32 / 6.0))]);
    }
    assert!(h.find_where(|t| t.contains(" × ") && t.contains("squares")).is_some(), "the area's size while dragging: {:?}", h.on_screen());
    h.frame(vec![button(z, false)]);
    frames_until(&mut h, "the battle map", |h| matches!(h.app.gm.as_ref().unwrap().page, crate::gm_screen::drawer::GmPage::Scene(SceneKind::Battle, _)));
    h.frames(3);
    let gm = h.app.gm.as_ref().unwrap();
    let s = gm.campaign.scenes.iter().find(|s| s.kind == SceneKind::Battle).expect("a battle map");
    assert_eq!((s.grid.size, s.objects.iter().filter(|o| matches!(o.kind, Kind::Image { .. }) && o.layer == Layer::Map && o.locked).count()), (2.0, 1));
    let ground = s.objects.iter().find(|o| matches!(o.kind, Kind::Image { .. })).unwrap();
    assert!((ground.w - 120.0).abs() < 2.0 && (ground.h - 80.0).abs() < 2.0, "the dragged area: {} × {}", ground.w, ground.h);
    assert!(s.objects.iter().all(|o| o.layer != Layer::Gm && !matches!(o.kind, Kind::Pin { .. } | Kind::Text { .. })), "no places, names or texts carried over");
    assert!(s.credit.contains("OpenStreetMap"), "the credit, drawn in every view");
    let buildings: Vec<_> = s.objects.iter().filter(|o| matches!(o.kind, Kind::Building { .. })).collect();
    assert!(s.objects.iter().any(|o| matches!(o.kind, Kind::Building { .. } | Kind::Tree { .. } | Kind::Barrier { .. })), "buildings, walls and trees as shapes: {:?}", s.objects.len());
    assert!(!s.objects.iter().any(|o| matches!(o.kind, Kind::Tree { bush: false })), "trees left out");
    assert!(buildings.iter().all(|o| o.locked), "buildings locked: they do not get in the way");
    // A line through the middle of a building is blocked by it.
    if let Some(b) = buildings.first() {
        assert!(crate::canvas::tactical::sight_blocked(s, [b.x - 500.0, b.y], [b.x, b.y]).is_some(), "sight stops at it");
    }
    frames_until(&mut h, "the picture", |h| {
        let gm = h.app.gm.as_ref().unwrap();
        let s = gm.campaign.scenes.iter().find(|s| s.kind == SceneKind::Battle).unwrap();
        s.objects.iter().find_map(|o| if let Kind::Image { image } = &o.kind { Some(image.clone()) } else { None }).is_some_and(|b| matches!(crate::canvas::images::Images::of(&h.ctx).lock().unwrap().get(&h.ctx, &b), crate::canvas::images::Shown::Ready(_)))
    });
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 9.0;
    h.app.gm.as_mut().unwrap().battle.canvas.cam.center = [60.0, 40.0];
    h.frames(3);
    h.shot("dark-battle-from-city");
    h.set_kind(ThemeKind::Light);
    h.frames(3);
    h.shot("light-battle-from-city");
}

/// Drawing a battle map: a building (dragged), a wall (clicked, Enter), a
/// door on it, trees, a surface; a link; line of sight blocked by the
/// building; a token's walk and run rings.
#[test]
fn gm_battle_drawing_tools() {
    use crate::canvas::Tool;
    use chummer_core::campaign::scene::{Kind, OpeningKind};
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    // 1.5 m squares; zoomed so a metre is 20 points.
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 20.0;
    h.app.gm.as_mut().unwrap().battle.canvas.cam.center = [12.0, 9.0];
    h.frames(2);
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    let at = |x: f64, y: f64| cam.to_screen(view, [x, y]);
    // Each from the place menu, by name.
    let tool = |h: &mut Harness, t: Tool| {
        let q = match t {
            Tool::Room => "building",
            Tool::Wall => "wall",
            Tool::Door => "door",
            Tool::Tree => "tree",
            Tool::Surface => "surface paved",
            Tool::Link => "matrix link",
            _ => unreachable!(),
        };
        place(h, q);
        assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, t, "{q}");
    };
    tool(&mut h, Tool::Room);
    drag(&mut h, at(9.0, 6.0), at(15.0, 12.0));
    tool(&mut h, Tool::Wall);
    for p in [(3.0, 15.0), (21.0, 15.0)] {
        h.click_at(at(p.0, p.1));
        h.frames(1);
    }
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    tool(&mut h, Tool::Door);
    h.click_at(at(6.0, 15.2));
    h.frames(2);
    tool(&mut h, Tool::Tree);
    h.click_at(at(4.0, 4.0));
    h.frames(1);
    tool(&mut h, Tool::Tree);
    drag(&mut h, at(19.5, 4.5), at(22.5, 4.5));
    tool(&mut h, Tool::Surface);
    for p in [(16.5, 16.5), (22.5, 16.5), (22.5, 21.0), (16.5, 21.0)] {
        h.click_at(at(p.0, p.1));
        h.frames(1);
    }
    h.key(Key::Enter, Modifiers::NONE);
    tool(&mut h, Tool::Link);
    drag(&mut h, at(3.0, 19.5), at(12.0, 19.5));
    h.frames(2);
    let s = battle(&h);
    let count = |f: &dyn Fn(&Kind) -> bool| s.objects.iter().filter(|o| f(&o.kind)).count();
    assert_eq!(count(&|k| matches!(k, Kind::Building { points, .. } if points.len() == 4)), 1, "{:?}", s.objects);
    assert_eq!(count(&|k| matches!(k, Kind::Barrier { .. })), 1);
    let door = s.objects.iter().find(|o| matches!(o.kind, Kind::Opening { kind: OpeningKind::Door })).expect("a door");
    assert!(door.rot.abs() < 1e-6 || (door.rot.abs() - std::f64::consts::PI).abs() < 1e-6, "along the wall: {}", door.rot);
    assert_eq!(count(&|k| matches!(k, Kind::Tree { bush: false })), 2);
    let big = s.objects.iter().filter(|o| matches!(o.kind, Kind::Tree { .. })).map(|o| o.w).fold(0.0, f64::max);
    assert!((big - 6.0).abs() < 0.8, "the dragged tree's crown: {big}");
    assert_eq!(count(&|k| matches!(k, Kind::Area { .. })), 1);
    assert_eq!(count(&|k| matches!(k, Kind::Link { .. })), 1);
    // The building's corners on half squares.
    let b = s.objects.iter().find(|o| matches!(o.kind, Kind::Building { .. })).unwrap();
    assert!(((b.x - 12.0).abs() < 1e-6) && (b.w - 6.0).abs() < 1e-6, "snapped: {} {}", b.x, b.w);
    // Points clicked with one tool do not carry over to another.
    tool(&mut h, Tool::Wall);
    h.click_at(at(3.0, 22.5));
    h.click_at(at(9.0, 22.5));
    h.key(Key::V, Modifiers::NONE);
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(battle(&h).objects.len(), s.objects.len(), "nothing made from dropped points");
    // Line of sight across the building: blocked.
    h.key(Key::K, Modifiers::NONE);
    let (a, z) = (at(6.0, 9.0), at(18.0, 9.0));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(a)]);
    h.frame(vec![button(a, true)]);
    for i in 1..=6 {
        h.frame(vec![Event::PointerMoved(a + (z - a) * (i as f32 / 6.0))]);
    }
    assert!(h.find_where(|t| t.contains("blocked")).is_some(), "the sight line is blocked: {:?}", h.on_screen());
    h.shot("dark-battle-drawing");
    h.frame(vec![button(z, false)]);
    h.frames(2);
    // A character's token: its movement rings.
    let (_, name) = members[0].clone();
    h.key(Key::V, Modifiers::NONE);
    place_member(&mut h, &name);
    let tok = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { .. })).cloned().unwrap();
    h.click_at(cam.to_screen(view, [tok.x, tok.y]));
    h.frames(2);
    let run = crate::workspace::icons::PERSON_SIMPLE_RUN;
    // The toolbar's (the topmost; the wheel's Sprint pill has it too).
    let at = h.texts.iter().filter(|(t, _)| t == run).map(|(_, r)| *r).min_by(|a, b| a.top().total_cmp(&b.top())).expect("Movement");
    h.click_at(at.center());
    h.frames(2);
    assert!(h.find_where(|t| t.starts_with("WALK ")).is_some() && h.find_where(|t| t.starts_with("RUN ")).is_some(), "{:?}", h.on_screen());
    h.set_kind(ThemeKind::Light);
    h.frames(3);
    h.shot("light-battle-drawing");
}


/// Battle map handling: things resize by their corners only and keep
/// their shape; locked things are passed by a plain click and a marquee
/// (Ctrl+click or a double-click selects them); a right-click cancels a
/// half-placed wall; placing goes back to Select unless Shift is held;
/// no Pan tool (the right or middle button pans).
#[test]
fn battle_map_handling() {
    use crate::canvas::Tool;
    use chummer_core::campaign::scene::{Author, Kind, Layer, Object, SceneCmd};
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert!(!Tool::BATTLE.iter().chain(Tool::BOARD.iter()).chain(Tool::CITY.iter()).any(|t| t.label() == "Pan"));
    assert_eq!(Tool::BATTLE[1], Tool::Pen, "the pen where the hand was");
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    // A locked building, and a free tree beside it.
    let mut house = Object::new(Layer::Objects, 12.0, 9.0, 6.0, 6.0, Kind::Building { points: vec![[-3.0, -3.0], [3.0, -3.0], [3.0, 3.0], [-3.0, 3.0]], floors: 3.0 });
    house.locked = true;
    let tree = Object::new(Layer::Objects, 20.0, 9.0, 4.0, 4.0, Kind::Tree { bush: false });
    let (hid, tid) = (house.id, tree.id);
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            s.apply(&SceneCmd::Add { object: house, index: None }, Author::Gm).unwrap();
            s.apply(&SceneCmd::Add { object: tree, index: None }, Author::Gm).unwrap();
        });
        h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 20.0;
        h.app.gm.as_mut().unwrap().battle.canvas.cam.center = [16.0, 9.0];
    }
    h.frames(2);
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    let at = |x: f64, y: f64| cam.to_screen(view, [x, y]);
    let sel = |h: &Harness| h.app.gm.as_ref().unwrap().battle.canvas.selection.clone();
    // A plain click passes the locked building by; a marquee over both
    // takes only the tree.
    h.click_at(at(12.0, 9.0));
    h.frames(1);
    assert!(sel(&h).is_empty(), "a plain click does not select a locked thing");
    drag(&mut h, at(11.0, 8.0), at(23.0, 12.0));
    assert_eq!(sel(&h), vec![tid], "the marquee starts over the locked building and skips it");
    // Ctrl+click and a double-click select it.
    let pos = at(12.0, 9.0);
    h.mods = Modifiers::COMMAND;
    h.click_at(pos);
    h.mods = Modifiers::NONE;
    h.frames(1);
    assert_eq!(sel(&h), vec![hid], "Ctrl+click");
    h.key(Key::Escape, Modifiers::NONE);
    h.click_at(at(30.0, 20.0));
    h.frames(1);
    h.click_at(pos);
    h.click_at(pos);
    h.frames(1);
    assert_eq!(sel(&h), vec![hid], "a double-click");
    // The tree resizes from a corner, keeping its shape.
    h.click_at(at(20.0, 9.0));
    h.frames(2);
    assert_eq!(sel(&h), vec![tid]);
    let corner = at(22.0, 11.0) + Vec2::new(3.0, 3.0);
    drag(&mut h, corner, corner + Vec2::new(60.0, 10.0));
    let t = battle(&h).get(tid).cloned().unwrap();
    assert!((t.w - t.h).abs() < 1e-6 && t.w > 4.5, "kept its shape: {} × {}", t.w, t.h);
    // An edge's middle is no handle: dragging there moves nothing.
    let before = battle(&h).get(tid).cloned().unwrap();
    let r = cam.rect_to_screen(view, before.bounds()).expand(3.0);
    drag(&mut h, r.right_center(), r.right_center() + Vec2::new(60.0, 0.0));
    let after = battle(&h).get(tid).cloned().unwrap();
    assert!((after.w - before.w).abs() < 1e-6 && (after.h - before.h).abs() < 1e-6, "no edge handles on a battle map");
    // A half-placed wall: a right-click cancels it.
    h.app.gm.as_mut().unwrap().battle.canvas.tool = Tool::Wall;
    h.frames(1);
    h.click_at(at(4.0, 16.0));
    h.click_at(at(10.0, 16.0));
    let pos = at(14.0, 16.0);
    h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
    h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert!(!battle(&h).objects.iter().any(|o| matches!(o.kind, Kind::Barrier { .. })), "the right-click cancelled it");
    assert!(h.find_where(|t| t.ends_with("Copy")).is_none(), "and opened no menu: {:?}", h.on_screen());
    // Placing returns to Select; with Shift held the tool stays.
    h.app.gm.as_mut().unwrap().battle.canvas.tool = Tool::Bush;
    h.frames(1);
    h.click_at(at(4.0, 4.0));
    h.frames(1);
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, Tool::Select);
    h.app.gm.as_mut().unwrap().battle.canvas.tool = Tool::Bush;
    h.mods = Modifiers::SHIFT;
    h.click_at(at(6.0, 4.0));
    h.mods = Modifiers::NONE;
    h.frames(1);
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, Tool::Bush, "Shift keeps the tool");
    assert_eq!(battle(&h).objects.iter().filter(|o| matches!(o.kind, Kind::Tree { bush: true })).count(), 2);
}


/// The place menu: words in any order with a typo fill a token's options;
/// what is missing is asked for; a template's kind; the toolbar keeps
/// only the tools that place nothing.
#[test]
fn battle_place_menu() {
    use crate::canvas::Tool;
    use chummer_core::campaign::scene::{Domain, Icon, Kind, Side, TemplateKind};
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(Tool::BATTLE.to_vec(), vec![Tool::Select, Tool::Pen, Tool::Ruler, Tool::Sight, Tool::Reveal, Tool::Darken]);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    // All options at once, in any order, one misspelt.
    h.key(Key::A, Modifiers::SHIFT);
    h.frames(1);
    h.type_text("token ground decker hostlie");
    h.frames(1);
    assert!(h.find_where(|t| t.contains("Hostile, Ground, Decker")).is_some(), "the row shows what it filled: {:?}", h.on_screen());
    h.shot("dark-place-menu");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, Tool::Token);
    h.click_at(view.center());
    h.frames(2);
    let tok = |h: &Harness| battle(h).objects.iter().filter_map(|o| if let Kind::Token { side, domain, icon, .. } = &o.kind { Some((*side, *domain, *icon)) } else { None }).collect::<Vec<_>>();
    assert_eq!(tok(&h), vec![(Side::Hostile, Domain::Ground, Icon::Decker)]);
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, Tool::Select, "back to Select");
    // "token armed": the icon is set; side and domain are asked for.
    h.key(Key::A, Modifiers::SHIFT);
    h.frames(1);
    h.type_text("token armed");
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert!(h.find_text("Friend").is_some() && h.find_text("Hostile").is_some(), "asks the side: {:?}", h.on_screen());
    assert!(h.find_where(|t| t.contains("Token › Armed")).is_some(), "where we are: {:?}", h.on_screen());
    h.type_text("neu");
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert!(h.find_text("Astral").is_some(), "then the domain: {:?}", h.on_screen());
    // Backspace steps back to the side; pick it again, then the domain.
    h.key(Key::Backspace, Modifiers::NONE);
    h.frames(1);
    assert!(h.find_text("Friend").is_some(), "back at the side");
    h.type_text("unk");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(1);
    h.type_text("air");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, Tool::Token);
    h.click_at(view.center() + Vec2::new(120.0, 0.0));
    h.frames(2);
    assert!(tok(&h).contains(&(Side::Unknown, Domain::Air, Icon::Armed)), "{:?}", tok(&h));
    // A spell's area: the Blast tool, making a spell.
    place(&mut h, "spell");
    assert_eq!(h.app.gm.as_ref().unwrap().battle.canvas.tool, Tool::Blast);
    drag(&mut h, view.center() - Vec2::new(0.0, 150.0), view.center() - Vec2::new(-80.0, 150.0));
    assert!(battle(&h).objects.iter().any(|o| matches!(o.kind, Kind::Template { kind: TemplateKind::Spell, .. })), "a spell's area");
    // Esc closes the menu; nothing typed that matches: nothing but the app search.
    h.key(Key::A, Modifiers::SHIFT);
    h.frames(1);
    h.type_text("qqqq");
    h.frames(1);
    assert!(h.find_where(|t| t.starts_with("Search the app")).is_some());
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(1);
    assert!(!h.app.gm.as_ref().unwrap().battle.canvas.place.open);
}

/// View as the players: what is hidden drops out, nothing can be moved;
/// back as the GM, all of it again.
#[test]
fn battle_view_as_players() {
    use chummer_core::campaign::scene::{Author, Kind, Layer, Object, Rgba, SceneCmd};
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    let center = h.app.gm.as_ref().unwrap().battle.canvas.cam.center;
    let open = Object::new(Layer::Objects, center[0], center[1], 3.0, 3.0, Kind::Note { text: "open".into(), color: Rgba::NOTES[0] });
    let mut secret = Object::new(Layer::Objects, center[0] + 6.0, center[1], 3.0, 3.0, Kind::Note { text: "secret".into(), color: Rgba::NOTES[0] });
    secret.hidden = true;
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            for o in [&open, &secret] {
                s.apply(&SceneCmd::Add { object: o.clone(), index: None }, Author::Gm).unwrap();
            }
        });
    }
    h.frames(2);
    assert!(h.find_text("View as").is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("secret").is_some(), "the GM sees it");
    h.app.gm.as_mut().unwrap().battle.canvas.selection = vec![secret.id];
    h.app.gm.as_mut().unwrap().view_players = true;
    h.frames(2);
    assert!(h.find_text("secret").is_none() && h.find_text("open").is_some(), "as the players: {:?}", h.on_screen());
    assert!(h.app.gm.as_ref().unwrap().battle.canvas.selection.is_empty(), "the hidden one is not selected");
    h.shot("dark-battle-view-as-players");
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    drag(&mut h, view.center(), view.center() + Vec2::new(80.0, 0.0));
    let o = battle(&h).objects.iter().find(|o| o.id == open.id).cloned().unwrap();
    assert_eq!((o.x, o.y), (open.x, open.y), "nothing moves while looking");
    h.app.gm.as_mut().unwrap().view_players = false;
    h.frames(2);
    assert!(h.find_text("secret").is_some(), "back as the GM");
}

/// Dragging a character's token: its walk and run rings where it started,
/// the path through a corner dropped with Space, how far and whether a
/// walk or a run; it lands in a square. A token can be a round picture.
#[test]
fn battle_token_move_path_and_picture_look() {
    use chummer_core::campaign::scene::{Kind, TokenLook};
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 20.0;
    h.frames(2);
    let (_, name) = members[0].clone();
    place_member(&mut h, &name);
    let tok = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { .. })).cloned().unwrap();
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    let from = cam.to_screen(view, [tok.x, tok.y]);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let space = |pressed| Event::Key { key: Key::Space, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    let corner = from + Vec2::new(6.0 * 20.0, 0.0);
    for i in 1..=4 {
        h.frame(vec![Event::PointerMoved(from + (corner - from) * (i as f32 / 4.0))]);
    }
    h.frame(vec![space(true)]);
    h.frame(vec![space(false)]);
    let to = corner + Vec2::new(0.0, 6.0 * 20.0);
    for i in 1..=4 {
        h.frame(vec![Event::PointerMoved(corner + (to - corner) * (i as f32 / 4.0))]);
    }
    assert!(h.find_where(|t| t.contains(" m (WALK)") || t.contains(" m (RUN)") || t.contains(" m (TOO FAR)")).is_some(), "how far, and how: {:?}", h.on_screen());
    assert!(h.find_where(|t| t.starts_with("12 m") || t.starts_with("12.")).is_some(), "6 m across and 6 m down, by the corner: {:?}", h.on_screen());
    h.shot("dark-battle-move-path");
    h.frame(vec![button(to, false)]);
    h.frames(2);
    let moved = battle(&h).objects.iter().find(|o| o.id == tok.id).cloned().unwrap();
    assert!((moved.x - tok.x - 6.0).abs() < 1.01 && (moved.y - tok.y - 6.0).abs() < 1.01, "it went there: {:?}", (moved.x - tok.x, moved.y - tok.y));
    // A round picture (its initials until it has one).
    h.click_at(cam.to_screen(view, [moved.x, moved.y]));
    h.frames(2);
    let circle = crate::workspace::icons::CIRCLE;
    h.click_where("Round picture", |t| t == circle);
    h.frames(2);
    assert!(matches!(battle(&h).objects.iter().find(|o| o.id == tok.id).unwrap().kind, Kind::Token { look: TokenLook::Round, .. }));
    h.shot("dark-battle-round-token");
}

/// A battle map fights its encounter: a token joins it from its bar, the
/// side panel rolls initiative, the map shows the order along the top;
/// a move counts against the token's walk and run for the combat turn
/// (the rings show what is left), the token slides there, and the next
/// turn starts from zero.
#[test]
fn battle_map_encounter_and_turn_movement() {
    use chummer_core::campaign::scene::Kind;
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    assert!(h.find_text("Roll initiative").is_some(), "the encounter in the side panel: {:?}", h.on_screen());
    let open = battle(&h).id;
    assert!(h.app.gm.as_ref().unwrap().campaign.battle_encounters.contains_key(&open), "linked to an encounter");
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 20.0;
    h.frames(2);
    let (_, name) = members[0].clone();
    place_member(&mut h, &name);
    let tok = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { .. })).cloned().unwrap();
    assert!(matches!(tok.kind, Kind::Token { walk, .. } if walk > 0.0), "its walk comes from its Agility");
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    // Join from the token's bar, then roll.
    h.click_at(cam.to_screen(view, [tok.x, tok.y]));
    h.frames(2);
    let sword = crate::workspace::icons::SWORD;
    h.click_where("Join the encounter", |t| t == sword);
    h.frames(2);
    h.click_text("Roll initiative");
    h.frames(3);
    let s = battle(&h);
    assert_eq!(s.turn, 1);
    assert!(s.tracker.rows.iter().any(|r| r.token == Some(tok.id)), "{:?}", s.tracker);
    assert!(h.find_where(|t| t.starts_with("Turn 1")).is_some(), "the order along the top: {:?}", h.on_screen());
    // Move 2 squares (4 m) right.
    let walk = match tok.kind { Kind::Token { walk, .. } => walk as f64, _ => 0.0 };
    let from = cam.to_screen(view, [tok.x, tok.y]);
    drag(&mut h, from, from + Vec2::new(4.0 * 20.0, 0.0));
    let moved = battle(&h).objects.iter().find(|o| o.id == tok.id).cloned().unwrap();
    let went = (moved.x - tok.x).hypot(moved.y - tok.y);
    assert!(went > 3.0);
    assert!(matches!(moved.kind, Kind::Token { moved, moved_turn: 1, .. } if (moved as f64 - went).abs() < 0.01), "{:?}", moved.kind);
    // Its movement rings: what is left of this turn.
    h.click_at(cam.to_screen(view, [moved.x, moved.y]));
    h.frames(2);
    let run = crate::workspace::icons::PERSON_SIMPLE_RUN;
    // The toolbar's (the topmost; the wheel's Sprint pill has it too).
    let at = h.texts.iter().filter(|(t, _)| t == run).map(|(_, r)| *r).min_by(|a, b| a.top().total_cmp(&b.top())).expect("Movement");
    h.click_at(at.center());
    h.frames(2);
    let left = format!("RUN {} LEFT", crate::canvas::tactical::metres(walk * 2.0 - went));
    assert!(h.find_text(&left).is_some(), "{left}: {:?}", h.on_screen());
    h.shot("dark-battle-encounter");
    // Moves slide.
    drag(&mut h, cam.to_screen(view, [moved.x, moved.y]), cam.to_screen(view, [moved.x, moved.y]) + Vec2::new(0.0, 2.0 * 20.0));
    h.frame(vec![]);
    assert!(h.app.gm.as_ref().unwrap().battle.canvas.sliding(), "the token slides there");
    // The next turn: moves count from zero.
    h.click_text("Next turn");
    h.frames(3);
    assert_eq!(battle(&h).turn, 2);
    assert!(h.find_text(&format!("RUN {}", crate::canvas::tactical::metres(walk * 2.0))).is_some(), "{:?}", h.on_screen());
}

/// Combat on a battle map: a character's wheel, its weapons, aiming at
/// a token (range bands, the odds), the exchange's card from attack to
/// the end; then a rigger's console deploys a drone that aims too.
#[test]
fn battle_combat_exchange_and_rigger_console() {
    combat_and_rigger(ThemeKind::Dark, "dark");
}

/// The same in the light theme, for the shots.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_battle_combat_light() {
    combat_and_rigger(ThemeKind::Light, "light");
}

/// A battle map with the first member and its new drone, its rigger
/// console in the side panel and its token picked.
pub(super) fn battle_with_rigger(h: &mut Harness) {
    use chummer_core::command::{Command, RecordRef};
    let name = {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        let m = (gm.campaign.members[0].id, gm.campaign.members[0].name.clone());
        let d = gm.member_doc_mut(views, m.0).unwrap();
        let p = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() };
        d.apply(Command::AddItem { tag: "vehicle".into(), record: RecordRef { id: String::new(), name: "Steel Lynx Combat Drone (Large)".into() }, purchase: p }).unwrap();
        m.1
    };
    h.frames(3);
    new_scene(h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    place_member(h, &name);
    let s = h.app.gm.as_ref().unwrap().open_battle();
    let o = s.objects.iter().find(|o| matches!(o.kind, chummer_core::campaign::scene::Kind::Token { .. })).expect("the token").clone();
    let st = &h.app.gm.as_ref().unwrap().battle.canvas;
    let at = st.cam.to_screen(st.view, [o.x, o.y]);
    h.click_at(at);
    h.frames(3);
}

fn combat_and_rigger(kind: ThemeKind, tag: &str) {
    use chummer_core::campaign::scene::Kind;
    use chummer_core::combat::Stage;
    use chummer_core::command::{Command, RecordRef};
    let (mut h, members) = gm_with_campaign(kind);
    h.size = Vec2::new(1500.0, 950.0);
    // The first member gets a combat drone with a gun in its turret.
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        let d = gm.member_doc_mut(views, members[0].0).unwrap();
        let p = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() };
        d.apply(Command::AddItem { tag: "vehicle".into(), record: RecordRef { id: String::new(), name: "Steel Lynx Combat Drone (Large)".into() }, purchase: p.clone() }).unwrap();
        let v = d.ch().items("vehicles", "vehicle").into_iter().find(|v| v.get("name").contains("Steel Lynx")).unwrap().clone();
        let mount = v.child("weaponmounts").and_then(|m| m.children_named("weaponmount").next()).map(|m| m.get("guid")).expect("a mount");
        d.apply(Command::AddItem { tag: "weapon".into(), record: RecordRef { id: String::new(), name: "Ares Alpha".into() }, purchase: chummer_core::items::Purchase { parent: Some(mount), ..p } }).unwrap();
    }
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 30.0;
    h.frames(2);
    place_member(&mut h, &members[0].1.clone());
    place(&mut h, &members[1].1.clone());
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    h.click_at(view.center() + Vec2::new(150.0, 0.0));
    h.frames(3);
    h.key(Key::Escape, Modifiers::NONE);
    let toks: Vec<_> = battle(&h).objects.iter().filter(|o| matches!(o.kind, Kind::Token { .. })).cloned().collect();
    assert_eq!(toks.len(), 2, "{:?}", h.on_screen());
    // The second right next to the first (within unarmed reach).
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            let o = s.objects.iter_mut().find(|o| o.id == toks[1].id).unwrap();
            o.x = toks[0].x + 1.5;
            o.y = toks[0].y;
        });
    }
    h.frames(2);
    let toks: Vec<_> = battle(&h).objects.iter().filter(|o| matches!(o.kind, Kind::Token { .. })).cloned().collect();
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    // The wheel; Attack fans out the weapons.
    h.click_at(cam.to_screen(view, [toks[0].x, toks[0].y]));
    h.frames(3);
    h.shot(&format!("{tag}-battle-combat-wheel"));
    let cross = crate::workspace::icons::CROSSHAIR;
    h.click_where("the wheel's Attack", |t| t == cross);
    h.frames(3);
    assert!(h.find_where(|t| t.contains("Unarmed Attack")).is_some(), "the weapons fan out: {:?}", h.on_screen());
    h.click_where("unarmed", |t| t.contains("Unarmed Attack"));
    h.frames(2);
    // Over the target: the odds; a click attacks.
    let tc = cam.to_screen(view, [toks[1].x, toks[1].y]);
    h.frame(vec![egui::Event::PointerMoved(tc)]);
    h.frames(2);
    assert!(h.find_where(|t| t.contains("dice [") || t.contains("die [")).is_some(), "the odds by the target: {:?}", h.on_screen());
    h.shot(&format!("{tag}-battle-combat-aim"));
    h.click_at(tc);
    h.frames(3);
    assert_eq!(battle(&h).combat.len(), 1, "an exchange began");
    h.shot(&format!("{tag}-battle-combat-card"));
    // Roll each step the card asks for until it is done.
    for _ in 0..4 {
        let e = battle(&h).combat[0].clone();
        if e.stage == Stage::Done {
            break;
        }
        let button = match e.stage {
            Stage::Attack => "Attack",
            Stage::Defense => "Defend",
            _ => "Resist",
        };
        h.click_where(button, |t| t == button);
        h.frames(3);
    }
    let e = battle(&h).combat[0].clone();
    assert_eq!(e.stage, Stage::Done, "{e:?}");
    assert!(e.attack_roll.roll.is_some());
    // The rigger console: deploy the drone; its gun can aim.
    h.click_at(cam.to_screen(view, [toks[0].x, toks[0].y]));
    h.frames(3);
    let robot = crate::workspace::icons::ROBOT;
    h.click_where("the wheel's rigger console", |t| t == robot);
    // (The side panel scrolls to the section.)
    h.frames(40);
    // The side panel's Rigger section (no window).
    assert!(h.find_where(|t| t == "Rigger").is_some() && h.ctx.memory(|m| m.area_rect(egui::Id::new(("rigger console window", members[0].0.to_string())))).is_none(), "{:?}", h.on_screen());
    let deploy = h.texts.iter().filter(|(t, _)| t == "Deploy").map(|(_, r)| *r).min_by(|a, b| a.top().total_cmp(&b.top())).expect("Deploy");
    h.click_at(deploy.center());
    h.frames(4);
    let drone = battle(&h).objects.iter().find(|o| matches!(&o.kind, Kind::Token { vehicle: Some(_), .. })).cloned();
    assert!(drone.is_some(), "the drone is on the map");
    h.shot(&format!("{tag}-battle-rigger-console"));
    // A grenade and an assault rifle.
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        let d = gm.member_doc_mut(views, members[0].0).unwrap();
        let p = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() };
        for name in ["Grenade: Fragmentation", "Ares Alpha", "Defiance T-250"] {
            d.apply(Command::AddItem { tag: "weapon".into(), record: RecordRef { id: String::new(), name: name.into() }, purchase: p.clone() }).unwrap();
        }
        // The rifle loaded.
        d.apply(Command::AddItem { tag: "gear".into(), record: RecordRef { id: String::new(), name: "Ammo: Regular Ammo".into() }, purchase: chummer_core::items::Purchase { qty: 100.0, ..p.clone() } }).unwrap();
        let rifle = d.ch().items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Ares Alpha").unwrap().get("guid");
        let ammo = chummer_core::play::ammo::reloadable(d.ch(), None, &rifle).into_iter().next().map(|(g, _, _)| g);
        d.apply(Command::Reload { weapon: rifle, ammo, count: 42 }).unwrap();
        let shotgun = d.ch().items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Defiance T-250").unwrap().get("guid");
        let ammo = chummer_core::play::ammo::reloadable(d.ch(), None, &shotgun).into_iter().next().map(|(g, _, _)| g);
        if ammo.is_some() {
            d.apply(Command::Reload { weapon: shotgun, ammo, count: 5 }).unwrap();
        }
    }
    h.frames(3);
    // The grenade is aimed at a spot: its blast and the scatter it may take.
    h.click_at(cam.to_screen(view, [toks[0].x, toks[0].y]));
    h.frames(3);
    h.click_where("the wheel's Attack", |t| t == cross);
    h.frames(3);
    h.click_where("the grenade", |t| t.contains("Grenade: Fragmentation"));
    h.frames(2);
    let spot = cam.to_screen(view, [toks[1].x + 2.0, toks[1].y + 1.0]);
    h.frame(vec![egui::Event::PointerMoved(spot)]);
    h.frames(2);
    assert!(h.find_where(|t| t.contains("in it")).is_some(), "who the blast reaches: {:?}", h.on_screen());
    h.shot(&format!("{tag}-battle-combat-grenade"));
    h.click_at(spot);
    h.frames(3);
    let lead = battle(&h).combat.iter().find(|e| e.attack.kind == chummer_core::combat::exchange::AttackKind::Throw).cloned().expect("a throw");
    h.click_where("Throw", |t| t == "Throw");
    h.frames(4);
    let s = battle(&h);
    let lead = s.combat.iter().find(|e| e.id == lead.id).cloned().unwrap();
    assert_eq!(lead.stage, Stage::Done, "{lead:?}");
    let landed = lead.attack.at.expect("where it landed");
    let b = lead.attack.blast.clone().unwrap();
    // Everyone it reaches resists it.
    for o in s.objects.iter().filter(|o| matches!(o.kind, Kind::Token { .. })) {
        let d = ((o.x - landed[0]).powi(2) + (o.y - landed[1]).powi(2)).sqrt();
        if b.dv_at(d) > 0 {
            assert!(s.combat.iter().any(|e| e.attack.group == lead.id && e.target.token == o.id), "a blast card for each token within {d:.1} m: {:?}", s.combat.iter().map(|e| (e.attack.kind, e.target.name.clone())).collect::<Vec<_>>());
        }
    }
    h.shot(&format!("{tag}-battle-combat-blast"));
    {
        let App { gm, views, .. } = &mut h.app;
        let d = gm.as_mut().unwrap().member_doc_mut(views, members[0].0).unwrap();
        assert!(!d.ch().items("weapons", "weapon").iter().any(|w| w.get("name") == "Grenade: Fragmentation"), "the grenade was thrown");
    }
    // Suppressive fire: a zone out to a spot past the target.
    // (The cards cleared off the tray, so the fan is in the open.)
    h.app.gm.as_mut().unwrap().edit_battle(|s| s.combat.clear());
    h.frames(2);
    assert!(battle(&h).combat.is_empty(), "a card called off stays off");
    h.click_at(cam.to_screen(view, [toks[0].x, toks[0].y]));
    h.frames(3);
    h.click_where("the wheel's Attack", |t| t == cross);
    h.frames(3);
    h.click_where("the rifle", |t| t.contains("Ares Alpha"));
    h.frames(2);
    h.click_where("suppressive fire", |t| t == "SF");
    h.frames(2);
    let far = cam.to_screen(view, [toks[1].x + 8.0, toks[1].y]);
    h.frame(vec![egui::Event::PointerMoved(far)]);
    h.frames(2);
    assert!(h.find_where(|t| t.contains("Suppressive fire")).is_some(), "the zone is drawn: {:?}", h.on_screen());
    h.click_at(far);
    h.frames(3);
    let zone = battle(&h).combat.iter().find(|e| e.attack.kind == chummer_core::combat::exchange::AttackKind::Suppress).cloned().expect("a zone");
    h.click_where("Attack", |t| t == "Attack");
    h.frames(4);
    let s = battle(&h);
    let zone = s.combat.iter().find(|e| e.id == zone.id).cloned().unwrap();
    assert_eq!(zone.stage, Stage::Done);
    let target = s.objects.iter().find(|o| o.id == toks[1].id).unwrap();
    let standing = matches!(&target.kind, Kind::Token { state, .. } if !state.prone);
    if zone.attack_roll.hits().unwrap_or(0) > 0 && standing {
        assert!(s.combat.iter().any(|e| e.attack.group == zone.id && e.target.token == toks[1].id), "the target in the zone tests");
    }
    // A zone with hits: the target in it gets its Reaction + Edge card.
    {
        use chummer_core::combat::exchange::{Attack, AttackKind, Exchange, Party};
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            s.combat.clear();
            let a = s.objects.iter().find(|o| o.id == toks[0].id).unwrap().clone();
            for o in s.objects.iter_mut().filter(|o| o.id == toks[1].id) {
                if let Kind::Token { state, .. } = &mut o.kind {
                    state.prone = false;
                    state.cover = Default::default();
                }
            }
            let t = s.objects.iter().find(|o| o.id == toks[1].id).unwrap().clone();
            let now = chummer_core::campaign::now_ms();
            let roll = chummer_core::dice::RollRecord { at: now, label: "zone".into(), pool: 3, dice: vec![5, 5, 6], ..Default::default() };
            s.combat.push(Exchange {
                id: 99,
                attacker: Party { token: a.id, name: "Munin".into(), ..Default::default() },
                target: Party { token: a.id, name: "Munin".into(), ..Default::default() },
                attack: Attack { kind: AttackKind::Suppress, weapon_name: "Ares Alpha".into(), origin: Some([a.x, a.y]), at: Some([t.x + 6.0, t.y]), ..Default::default() },
                attack_roll: chummer_core::combat::Step { roll: Some(roll), ..Default::default() },
                dv: chummer_core::combat::Formula::new().with(chummer_core::combat::Term::base("Ares Alpha", 11)),
                stage: Stage::Done,
                at: now,
                ..Default::default()
            });
        });
    }
    h.frames(4);
    let test = battle(&h).combat.iter().find(|e| e.attack.group == 99 && e.target.token == toks[1].id).cloned().expect("the target in the zone tests");
    assert_eq!(test.stage, Stage::Defense);
    assert!(h.find_where(|t| t.contains("Suppressed")).is_some(), "the zone is drawn: {:?}", h.on_screen());
    h.shot(&format!("{tag}-battle-combat-suppression"));
    // Soma's card is the upper one.
    let button = h.texts.iter().filter(|(t, _)| t == "Test").map(|(_, r)| *r).min_by(|a, b| a.top().total_cmp(&b.top())).expect("Test");
    h.click_at(button.center());
    h.frames(3);
    let test = battle(&h).combat.iter().find(|e| e.id == test.id).cloned().unwrap();
    assert!(test.defense.roll.is_some() && matches!(test.stage, Stage::Soak | Stage::Done), "{test:?}");
    let drone = drone.unwrap().id;
    let clear = |h: &mut Harness| {
        h.app.gm.as_mut().unwrap().edit_battle(|s| s.combat.clear());
        h.frames(2);
    };
    let at = |h: &Harness, id| {
        let o = battle(h).objects.iter().find(|o| o.id == id).unwrap().clone();
        cam.to_screen(view, [o.x, o.y])
    };
    // A shotgun's wide spread: Shift-click one, click the other; one roll for both.
    clear(&mut h);
    {
        // The drone beside Soma, not on it.
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            let soma = s.objects.iter().find(|o| o.id == toks[1].id).map(|o| (o.x, o.y)).unwrap();
            for o in s.objects.iter_mut().filter(|o| o.id == drone) {
                o.x = soma.0;
                o.y = soma.1 + 2.0;
            }
            for o in s.objects.iter_mut().filter(|o| o.id == toks[1].id) {
                if let Kind::Token { state, .. } = &mut o.kind {
                    state.aboard = None;
                }
            }
        });
    }
    h.frames(2);
    h.click_at(at(&h, toks[0].id));
    h.frames(3);
    h.click_where("the wheel's Attack", |t| t == cross);
    h.frames(3);
    h.click_where("the shotgun", |t| t.contains("Defiance T-250"));
    h.frames(2);
    h.click_where("wide choke", |t| t == "Wide");
    h.frames(2);
    let st = at(&h, toks[1].id);
    h.frame(vec![egui::Event::PointerMoved(st)]);
    h.frames(1);
    h.mods = Modifiers::SHIFT;
    h.click_at(st);
    h.mods = Modifiers::NONE;
    h.frames(2);
    assert!(h.find_where(|t| t == "Targets 1").is_some(), "Soma picked: {:?}", h.on_screen().iter().rev().take(60).collect::<Vec<_>>());
    h.shot(&format!("{tag}-battle-combat-spread-aim"));
    h.click_at(at(&h, drone));
    h.frames(3);
    let shots: Vec<_> = battle(&h).combat.clone();
    assert_eq!(shots.len(), 2, "two targets: {:?}", shots.iter().map(|e| (e.id, e.attack.group, e.target.name.clone(), e.attack.choke)).collect::<Vec<_>>());
    let lead = shots.iter().find(|e| e.attack.group == 0).expect("the lead").id;
    assert!(shots.iter().any(|e| e.attack.group == lead), "one shares the lead's roll");
    h.click_where("Attack", |t| t == "Attack");
    h.frames(3);
    assert!(battle(&h).combat.iter().all(|e| e.attack_roll.roll.is_some()), "one roll for both");
    h.shot(&format!("{tag}-battle-combat-spread"));
    // A grapple: unarmed with the Grapple maneuver, Soma within reach.
    clear(&mut h);
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            let m = s.objects.iter().find(|o| o.id == toks[0].id).map(|o| (o.x, o.y)).unwrap();
            for o in s.objects.iter_mut().filter(|o| o.id == toks[1].id) {
                o.x = m.0 + 1.5;
                o.y = m.1;
            }
        });
    }
    h.frames(2);
    h.click_at(at(&h, toks[0].id));
    h.frames(3);
    h.click_where("the wheel's Attack", |t| t == cross);
    h.frames(3);
    h.click_where("unarmed", |t| t.contains("Unarmed Attack"));
    h.frames(2);
    h.click_where("the maneuvers", |t| t == "Maneuver");
    h.frames(2);
    h.click_where("grapple", |t| t == "Grapple");
    h.frames(2);
    let st = at(&h, toks[1].id);
    h.frame(vec![egui::Event::PointerMoved(st)]);
    h.frames(1);
    h.click_at(st);
    h.frames(3);
    let g = battle(&h).combat.first().cloned().expect("a grapple");
    assert_eq!(g.attack.maneuver, "subdue");
    for _ in 0..3 {
        let e = battle(&h).combat[0].clone();
        let b = match e.stage {
            Stage::Attack => "Attack",
            Stage::Defense => "Defend",
            _ => break,
        };
        h.click_where(b, |t| t == b);
        h.frames(3);
    }
    assert_eq!(battle(&h).combat[0].stage, Stage::Done, "no damage roll for a grapple");
    // A ram: the bike moved this turn, drives into Soma.
    clear(&mut h);
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            s.turn = 1;
            for o in s.objects.iter_mut().filter(|o| o.id == drone) {
                if let Kind::Token { moved, moved_turn, .. } = &mut o.kind {
                    *moved = 30.0;
                    *moved_turn = 1;
                }
            }
        });
    }
    h.frames(2);
    h.click_at(at(&h, drone));
    h.frames(3);
    let truck = crate::workspace::icons::TRUCK;
    h.click_where("the wheel's Ram", |t| t == truck);
    h.frames(2);
    let st = at(&h, toks[1].id);
    // No fight on: the speed is set by hand.
    let dv = h.find_where(|t| t.ends_with("m/turn")).expect("the ram's speed");
    h.click_at(dv.center());
    h.frames(1);
    h.key(Key::A, Modifiers::CTRL);
    h.type_text("40");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    h.frame(vec![egui::Event::PointerMoved(st)]);
    h.frames(2);
    h.shot(&format!("{tag}-battle-combat-ram"));
    h.click_at(st);
    h.frames(3);
    let ram = battle(&h).combat.first().cloned().unwrap_or_else(|| panic!("a ram: {:?}", h.on_screen()));
    assert_eq!(ram.attack.kind, chummer_core::combat::exchange::AttackKind::Ram);
    // A chase: the bike chases Soma; catching up moves the range on the GM's app.
    clear(&mut h);
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            s.chase = chummer_core::combat::tactics::Chase { on: true, handling: false, terrain: 0, legs: vec![chummer_core::combat::tactics::Leg { pursuer: drone, target: toks[1].id, range: 2 }] };
        });
    }
    frames_until(&mut h, "the chase on the map", |h| battle(h).chase.on);
    h.click_at(at(&h, toks[0].id));
    h.frames(3);
    h.click_where("the wheel's rigger console", |t| t == robot);
    h.frames(4);
    h.click_where("Catch up", |t| t == "Catch up");
    frames_until(&mut h, "a chase action", |h| !battle(h).combat.is_empty());
    let c = battle(&h).combat.first().cloned().unwrap_or_else(|| panic!("a chase action: {:?}", h.on_screen()));
    assert_eq!(c.attack.chase, "catchup");
    h.shot(&format!("{tag}-battle-combat-chase"));
    let roll = h.texts.iter().filter(|(t, _)| t == "Catch up").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).expect("the card's roll button");
    h.click_at(roll.center());
    h.frames(4);
    let c = battle(&h).combat.iter().find(|e| e.id == c.id).cloned().unwrap();
    assert!(c.attack_roll.roll.is_some(), "rolled: {:?}", h.on_screen());
    assert!(c.gm_done, "the GM's app applied it");
}

/// The combat turn's record: a token moved twice (its whole way shows),
/// then shot at another across the map: a red arrow while the exchange
/// goes on, a faint line and its result once done.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_battle_turn_record() {
    battle_turn_record(ThemeKind::Dark, "dark");
    battle_turn_record(ThemeKind::Light, "light");
}

fn battle_turn_record(kind: ThemeKind, tag: &str) {
    use chummer_core::campaign::scene::Kind;
    use chummer_core::combat::Stage;
    use chummer_core::command::{Command, RecordRef};
    let (mut h, members) = gm_with_campaign(kind);
    // On the server in the app first: what is changed on a character while
    // the campaign still goes up is not on it afterwards.
    let n = members.len();
    frames_until(&mut h, "the campaign on the server in the app", |h| h.app.gm.as_ref().unwrap().doc_mode() && gm_session(h).try_replica().is_some_and(|r| r.characters().count() == n));
    h.frames(10);
    h.size = Vec2::new(1500.0, 950.0);
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        let d = gm.member_doc_mut(views, members[0].0).unwrap();
        let p = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() };
        d.apply(Command::AddItem { tag: "weapon".into(), record: RecordRef { id: String::new(), name: "Ares Predator V".into() }, purchase: p.clone() }).unwrap();
        d.apply(Command::AddItem { tag: "gear".into(), record: RecordRef { id: String::new(), name: "Ammo: Regular Ammo".into() }, purchase: chummer_core::items::Purchase { qty: 50.0, answer: Some("Heavy Pistols".into()), ..p.clone() } }).unwrap();
        let gun = d.ch().items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Ares Predator V").unwrap().get("guid");
        let ammo = chummer_core::play::ammo::reloadable(d.ch(), None, &gun).into_iter().next().map(|(g, _, _)| g);
        d.apply(Command::Reload { weapon: gun, ammo, count: 15 }).unwrap();
    }
    h.frames(3);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 20.0;
    h.frames(2);
    place_member(&mut h, &members[0].1.clone());
    place(&mut h, &members[1].1.clone());
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    h.click_at(view.center() + Vec2::new(300.0, -120.0));
    h.frames(3);
    h.key(Key::Escape, Modifiers::NONE);
    // A fight on: turn 1 (the map follows its encounter's round).
    for e in h.app.gm.as_mut().unwrap().campaign.encounters.iter_mut() {
        e.round = 1;
        e.pass = 1;
    }
    h.frames(2);
    assert_eq!(battle(&h).turn, 1);
    h.frames(2);
    let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
    let toks: Vec<_> = battle(&h).objects.iter().filter(|o| matches!(o.kind, Kind::Token { .. })).cloned().collect();
    // Two moves: down, then right.
    let a = cam.to_screen(view, [toks[0].x, toks[0].y]);
    drag(&mut h, a, a + Vec2::new(0.0, 80.0));
    h.frames(2);
    drag(&mut h, a + Vec2::new(0.0, 80.0), a + Vec2::new(-120.0, 120.0));
    h.frames(2);
    let me = battle(&h).objects.iter().find(|o| o.id == toks[0].id).cloned().unwrap();
    assert!(matches!(&me.kind, Kind::Token { path, .. } if path.len() >= 3), "the turn's way: {:?}", me.kind);
    // Shoot the other one with the pistol.
    h.click_at(cam.to_screen(view, [me.x, me.y]));
    h.frames(3);
    h.shot(&format!("{tag}-battle-wheel-pills"));
    h.click_text("Attack…");
    h.frames(2);
    h.click_where("the pistol", |t| t == "Ares Predator V");
    h.frames(2);
    let tc = cam.to_screen(view, [toks[1].x, toks[1].y]);
    h.frame(vec![egui::Event::PointerMoved(tc)]);
    h.frames(2);
    h.shot(&format!("{tag}-battle-aim-hostile"));
    h.click_at(tc);
    h.frames(3);
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    h.shot(&format!("{tag}-battle-shot-in-progress"));
    for _ in 0..4 {
        let Some(e) = battle(&h).combat.first().cloned() else { break };
        if e.stage == Stage::Done {
            break;
        }
        let button = match e.stage {
            Stage::Attack => "Attack",
            Stage::Defense => "Defend",
            _ => "Resist",
        };
        h.click_where(button, |t| t == button);
        h.frames(3);
    }
    h.frames(3);
    h.shot(&format!("{tag}-battle-turn-record"));
    // Its stances show under it: prone, good cover.
    let me = battle(&h).objects.iter().find(|o| o.id == toks[0].id).cloned().unwrap();
    h.click_at(cam.to_screen(view, [me.x, me.y]));
    h.frames(3);
    h.click_text("Drop prone");
    h.frames(2);
    h.click_text("Good");
    h.frames(2);
    // Let go of it (a click on the empty map): its chips show.
    h.click_at(view.left_bottom() + Vec2::new(300.0, -80.0));
    h.frames(3);
    h.shot(&format!("{tag}-battle-status-chips"));
}

/// The campaign's library: a character's token is kept on its own; a
/// token the GM set up (2×2) is kept with its button, listed by Shift+A,
/// and placed again as it was.
#[test]
fn battle_library_keeps_tokens() {
    use chummer_core::campaign::scene::{AssetKind, Kind};
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 950.0);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 30.0;
    h.frames(2);
    place_member(&mut h, &members[0].1.clone());
    h.frames(3);
    let lib = |h: &Harness| h.app.gm.as_ref().unwrap().campaign.library.clone();
    assert!(lib(&h).iter().any(|a| a.member.as_deref() == Some(members[0].0.to_string().as_str())), "the character's token is kept: {:?}", lib(&h));
    // A GM's drone token, 2×2, kept.
    place(&mut h, "token hostile drone ground");
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    h.click_at(view.center() + Vec2::new(200.0, 0.0));
    h.frames(3);
    let drone = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { member: None, .. })).cloned().expect("the drone");
    h.app.gm.as_mut().unwrap().battle.canvas.selection = vec![drone.id];
    h.frames(2);
    // The size steppers' "+" in the bar along the top: width, then
    // height (found again after each click: the bar may move).
    for k in 0..2 {
        let mut plus: Vec<_> = h.texts.iter().filter(|(t, _)| t == crate::workspace::icons::PLUS).map(|(_, r)| *r).filter(|r| r.top() > 80.0 && r.top() < 160.0).collect();
        plus.sort_by(|a, b| a.left().total_cmp(&b.left()));
        assert!(plus.len() >= 2, "the size steppers: {:?}", h.on_screen());
        h.click_at(plus[k].center());
        h.frames(2);
    }
    let sized = battle(&h).get(drone.id).cloned().unwrap();
    assert!(sized.w > drone.w * 1.5 && sized.h > drone.h * 1.5, "2×2: {} {}", sized.w, sized.h);
    let keep = crate::workspace::icons::BOOKMARK_SIMPLE;
    h.click_where("Keep in the library", |t| t == keep);
    h.frames(2);
    let kept = lib(&h).into_iter().find(|a| a.member.is_none()).expect("kept");
    assert!(matches!(kept.kind, AssetKind::Token { size: [2, 2], .. }), "{kept:?}");
    // Shift+A lists it; placed again, it is 2×2.
    h.key(Key::Escape, Modifiers::NONE);
    h.app.gm.as_mut().unwrap().battle.canvas.selection.clear();
    h.frames(2);
    h.key(Key::A, Modifiers::SHIFT);
    h.frames(2);
    h.shot("dark-battle-add-menu-library");
    h.click_where("the kept drone", |t| t == kept.name);
    h.frames(2);
    h.click_at(view.center() + Vec2::new(-200.0, 120.0));
    h.frames(3);
    let again = battle(&h).objects.iter().filter(|o| matches!(o.kind, Kind::Token { member: None, .. })).count();
    assert_eq!(again, 2, "placed again");
    let new = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { member: None, .. }) && o.id != drone.id).cloned().unwrap();
    assert!((new.w - sized.w).abs() < 0.01, "as it was kept");
}

/// Prototype tokens: a character's token sized 2×1 on one map is 2×1 on
/// a new one; their drone has a prototype of its own (it does not take
/// the character's, nor give it its own).
#[test]
fn battle_prototype_tokens_follow_to_new_maps() {
    use chummer_core::campaign::scene::Kind;
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 950.0);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 30.0;
    h.frames(2);
    place_member(&mut h, &members[0].1.clone());
    h.frames(2);
    let me = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { member: Some(_), .. })).cloned().expect("the character");
    h.app.gm.as_mut().unwrap().battle.canvas.selection = vec![me.id];
    h.frames(2);
    // Width +1: 2×1.
    let mut plus: Vec<_> = h.texts.iter().filter(|(t, _)| t == crate::workspace::icons::PLUS).map(|(_, r)| *r).filter(|r| r.top() > 80.0 && r.top() < 160.0).collect();
    plus.sort_by(|a, b| a.left().total_cmp(&b.left()));
    h.click_at(plus[0].center());
    h.frames(3);
    let wide = battle(&h).get(me.id).cloned().unwrap();
    assert!(wide.w > wide.h * 1.5, "2×1 here: {} {}", wide.w, wide.h);
    // Their drone on the map: a prototype of its own.
    {
        h.app.gm.as_mut().unwrap().edit_battle(|s| {
            let mut d = wide.clone();
            d.id = chummer_core::campaign::scene::ObjectId(d.id.0 ^ 0xD0);
            d.x += 6.0;
            d.w = me.w;
            d.h = me.h * 2.0;
            if let Kind::Token { vehicle, .. } = &mut d.kind {
                *vehicle = Some("drone-guid".into());
            }
            s.objects.push(d);
        });
    }
    h.frames(3);
    let lib = h.app.gm.as_ref().unwrap().campaign.library.clone();
    let mine = members[0].0.to_string();
    assert!(lib.iter().any(|a| a.identity() == Some((mine.clone(), None))), "the character's prototype");
    assert!(lib.iter().any(|a| a.identity() == Some((mine.clone(), Some("drone-guid".into())))), "the drone's own");
    assert!(battle(&h).get(me.id).unwrap().w > wide.h * 1.5, "the character keeps 2×1");
    // A new map: placed again, 2×1.
    h.key(Key::Escape, Modifiers::NONE);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 30.0;
    h.frames(2);
    place_member(&mut h, &members[0].1.clone());
    h.frames(3);
    let again = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { member: Some(_), .. })).cloned().expect("placed again");
    assert!(again.w > again.h * 1.5, "2×1 on the new map: {} {}", again.w, again.h);
}

/// A 2×3 token turned a quarter (Shift+R): it covers 3×2 squares, and
/// moves by them.
#[test]
fn battle_token_turns() {
    use chummer_core::campaign::scene::Kind;
    let (mut h, _members) = gm_with_campaign(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 950.0);
    new_scene(&mut h, SceneKind::Battle);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let battle = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle();
    h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 30.0;
    h.frames(2);
    place(&mut h, "token hostile vehicle ground");
    let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
    h.click_at(view.center());
    h.frames(3);
    let car = battle(&h).objects.iter().find(|o| matches!(o.kind, Kind::Token { .. })).cloned().expect("the car");
    h.app.gm.as_mut().unwrap().battle.canvas.selection = vec![car.id];
    h.frames(2);
    // 2×3: width +1, height +2.
    for k in [0, 1, 1] {
        let mut plus: Vec<_> = h.texts.iter().filter(|(t, _)| t == crate::workspace::icons::PLUS).map(|(_, r)| *r).filter(|r| r.top() > 80.0 && r.top() < 160.0).collect();
        plus.sort_by(|a, b| a.left().total_cmp(&b.left()));
        h.click_at(plus[k].center());
        h.frames(2);
    }
    let long = battle(&h).get(car.id).cloned().unwrap();
    let b = long.bounds();
    assert!((b[3] - b[1]) > (b[2] - b[0]) * 1.4, "2×3 upright: {b:?}");
    h.frames(40);
    h.shot("dark-battle-token-2x3");
    h.key(Key::R, Modifiers::SHIFT);
    h.frames(3);
    let turned = battle(&h).get(car.id).cloned().unwrap();
    let b = turned.bounds();
    assert!((turned.rot - std::f64::consts::FRAC_PI_2).abs() < 1e-6, "a quarter: {}", turned.rot);
    assert!((b[2] - b[0]) > (b[3] - b[1]) * 1.4, "3×2 turned: {b:?}");
    h.frames(40);
    h.shot("dark-battle-token-turned");
}

/// A player's view of a campaign with required rules: the joined page
/// names the rules as text, and Settings › House rules shows the
/// campaign's preset read-only (no GM controls).
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_player_campaign_rules() {
    use chummer_core::settings;
    use chummer_sync::msg::{AdminReply, AdminRequest};
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let (_file, _server) = online_campaign(&mut h);
        let engine = h.app.engine.clone();
        // The GM's own preset, given to the campaign as its required rules.
        let name = unique_preset("player rules");
        let key = format!("{}.xml", settings::file_stem_for(&name));
        let dir = engine.settings_dir().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let mut mine = engine.settings().find(settings::STANDARD_ID).unwrap().raw.clone();
        mine.set_child_text("name", &name);
        std::fs::write(dir.join(&key), settings::export_string(&mine)).unwrap();
        engine.reload_settings().unwrap();
        h.app.gm.as_mut().unwrap().set_rules(&engine, key.clone(), true);
        frames_until(&mut h, "the rules on the server", |h| gm_session(h).try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.rules.as_ref().is_some_and(|r| r.preset == key))));
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
        let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
        let anna = {
            let _g = rt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
        };
        assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        let mut hp = Harness::new(kind);
        hp.size = WIDE;
        // (Anna's session fills this engine's library with the campaign's presets.)
        hp.app.engine = h.app.engine.clone();
        hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
        let k = crate::workspace::space_key(&gm.link().campaign.to_string());
        hp.app.home = Some(crate::Home::Joined(k));
        frames_until(&mut hp, "the rules line", |hp| hp.find_where(|t| t.starts_with("Rules:")).is_some());
        hp.shot(&format!("{tag}-player-campaign"));
        // House rules: the campaign's copy, as the player has it.
        let scope = h.app.gm.as_ref().unwrap().rules_scope().expect("joined");
        if let Some(p) = hp.app.engine.settings().campaign_presets(&scope).find(|p| p.key() == key).cloned() {
            hp.app.settings_editor.current = Some(crate::settings_ui::ui_key(&p));
            hp.app.open_settings(crate::settings_page::Part::HouseRules);
            hp.frames(12);
            assert!(hp.find_text("Duplicate to edit…").is_some(), "read-only for a player: {:?}", hp.on_screen());
            assert!(hp.find_text("Save for the campaign").is_none());
            hp.shot(&format!("{tag}-player-campaign-houserules"));
        } else {
            eprintln!("{tag}: the campaign's preset did not reach the player's library");
        }
        let _ = std::fs::remove_file(dir.join(&key));
        engine.reload_settings().unwrap();
        assert!(h.app.close_campaign(true));
        h.frames(1);
    }
}

/// Board text: the property bar's size steps (S, M, L, XL) change its
/// letters and box; both themes.
#[test]
fn board_text_sizes() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = boards_page(kind);
        new_scene(&mut h, SceneKind::Board);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(2);
        let c = Pos2::new(h.size.x * 0.55, h.size.y * 0.5);
        h.click_at(c);
        h.frames(2);
        h.key(Key::V, Modifiers::NONE);
        h.key(Key::T, Modifiers::NONE);
        h.frames(1);
        h.click_at(c + Vec2::new(-260.0, 60.0));
        h.frames(2);
        h.type_text("The Ork Underground");
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(2);
        let text = |h: &Harness| board(h).objects.iter().find(|o| matches!(&o.kind, Kind::Text { text, .. } if text == "The Ork Underground")).cloned().unwrap_or_else(|| panic!("the text: {:?}", board(h).objects));
        let before = text(&h);
        let size = |o: &chummer_core::campaign::scene::Object| if let Kind::Text { size, .. } = o.kind { size } else { 0.0 };
        assert!(h.find_text("XL").is_some(), "the size steps: {:?}", h.on_screen());
        h.click_text("XL");
        h.frames(3);
        let after = text(&h);
        assert!((size(&after) / size(&before) - 54.0 / 24.0).abs() < 1e-6, "{} -> {}", size(&before), size(&after));
        assert!(after.h > before.h * 2.0, "the box grows with it");
        h.shot(&format!("{tag}-board-text-xl"));
    }
}

/// The chat's commands on an online campaign: `/` lists them, `/w`
/// completes the member's name and whispers, `/me` emotes; both themes.
#[test]
fn chat_whisper_emote_and_completion() {
    use chummer_sync::msg::{AdminReply, AdminRequest, ChatBody};
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let (_file, _server) = online_campaign(&mut h);
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
        let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
        let anna = {
            let _g = rt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
        };
        assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        frames_until(&mut h, "Anna in the membership", |_| gm.try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.members.iter().any(|x| x.name == "Anna"))));
        h.click_text("Message, or / for commands");
        h.type_text("/w An");
        frames_until(&mut h, "the name offered", |h| h.find_text("Anna").is_some());
        h.key(Key::Tab, Modifiers::NONE);
        h.type_text("meet me at the docks");
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(2);
        h.type_text("/me counts the nuyen");
        h.key(Key::Enter, Modifiers::NONE);
        frames_until(&mut h, "both on the server", |_| gm.try_replica().is_some_and(|r| r.chat().iter().any(|l| matches!(l.body, ChatBody::Whisper { .. })) && r.chat().iter().any(|l| matches!(l.body, ChatBody::Emote(_)))));
        frames_until(&mut h, "both shown", |h| h.find_where(|t| t.starts_with("To Anna")).is_some() && h.find_where(|t| t.contains("counts the nuyen")).is_some());
        // The chip (an icon in the narrow composer): to chosen players.
        let field = h.find_text("Message, or / for commands").expect("the field");
        assert!(h.find_text("To everyone").is_none(), "the narrow composer's chip is its icon");
        let caret = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::CARET_DOWN && (r.center().y - field.center().y).abs() < 12.0 && r.left() > field.left()).map(|(_, r)| *r).next().unwrap_or_else(|| panic!("the chip: {:?}", h.on_screen()));
        h.click_at(caret.center());
        h.frames(2);
        h.shot(&format!("{tag}-share-chat-popover"));
        h.click_text("Choose players");
        h.click_text("Anna");
        h.click_text("To Anna");
        h.frames(2);
        h.click_text("Message, or / for commands");
        h.type_text("only for you");
        h.key(Key::Enter, Modifiers::NONE);
        frames_until(&mut h, "the chosen line on the server", |_| gm.try_replica().is_some_and(|r| r.chat().iter().any(|l| matches!(&l.body, ChatBody::Text(t) if t == "only for you") && matches!(&l.audience, chummer_sync::msg::Audience::Members(m) if m.len() == 1))));
        h.type_text("/");
        h.frames(2);
        assert!(h.find_text("/w").is_some() && h.find_text("/ask").is_some(), "the commands: {:?}", h.on_screen());
        h.shot(&format!("{tag}-chat-commands"));
        // The Players page: the GM suggests the learning aids to Anna.
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Players;
        h.frames(3);
        assert!(h.find_text("LEARNING THE RULES").is_some(), "{:?}", h.on_screen());
        h.click_text("On");
        frames_until(&mut h, "Anna's suggestion on the server", |_| gm.try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.members.iter().any(|x| x.name == "Anna" && x.learning == Some(true)))));
        frames_until(&mut h, "Anna to get it", |_| anna.try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.members.iter().any(|x| x.id == m.you && x.learning == Some(true)))));
        h.frames(2);
        h.shot(&format!("{tag}-players-learning"));
        h.app.gm.as_mut().unwrap().page = Default::default();
        assert!(h.app.close_campaign(true));
        h.frames(1);
    }
}

/// Pin to board: the card waits for its board, the dialog makes a new
/// one, the card is on it (title, facts, text, where from); both themes.
#[test]
fn pin_a_card_to_a_board() {
    use crate::gm_screen::boards::{pending_pin, request_pin, PinCard};
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = boards_page(kind);
        h.frames(2);
        request_pin(&h.ctx, PinCard {
            title: "Ares Predator V".into(),
            stats: vec!["Heavy Pistols".into(), "Avail 5R".into(), "725¥".into(), "SR5 425".into()],
            text: "The newest version of the Ares Predator: smartgun system, a favourite of runners.".into(),
            link: "kb:item:ares predator v".into(),
        });
        h.frames(2);
        assert!(h.find_text("Pin to board").is_some(), "the dialog: {:?}", h.on_screen());
        h.shot(&format!("{tag}-pin-dialog"));
        h.click_text("New board");
        h.frames(3);
        assert!(pending_pin(&h.ctx).is_none(), "taken");
        let gm = h.app.gm.as_ref().unwrap();
        let card = gm.campaign.scenes.iter().flat_map(|s| s.objects.iter()).find(|o| matches!(&o.kind, Kind::Card { title, .. } if title == "Ares Predator V"));
        assert!(card.is_some(), "on the new board");
        let id = gm.campaign.scenes.iter().find(|s| s.objects.iter().any(|o| matches!(o.kind, Kind::Card { .. }))).unwrap().id;
        h.app.ws_go(crate::workspace::DocKey::Campaign, crate::workspace::Section::GmPage(crate::gm_screen::drawer::GmPage::Scene(SceneKind::Board, id)));
        h.frames(6);
        // Select it: the way back to its source.
        let c = Pos2::new(h.size.x * 0.55, h.size.y * 0.5);
        let _ = c;
        h.shot(&format!("{tag}-pinned-card"));
    }
}

/// The battle map's ring: "More actions…" opens "What can I do?" for the
/// token, on combat.
#[test]
fn battle_ring_more_actions() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let (mut h, members) = gm_with_campaign(kind);
        h.size = Vec2::new(1500.0, 950.0);
        new_scene(&mut h, SceneKind::Battle);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(2);
        h.app.gm.as_mut().unwrap().battle.canvas.cam.zoom = 20.0;
        h.frames(2);
        place_member(&mut h, &members[0].1.clone());
        let view = h.app.gm.as_ref().unwrap().battle.canvas.view;
        h.click_at(view.center() + Vec2::new(300.0, -120.0));
        h.frames(3);
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(2);
        let cam = h.app.gm.as_ref().unwrap().battle.canvas.cam;
        let me = h.app.gm.as_ref().unwrap().open_battle().objects.iter().find(|o| matches!(o.kind, chummer_core::campaign::scene::Kind::Token { .. })).cloned().unwrap();
        h.click_at(cam.to_screen(view, [me.x, me.y]));
        h.frames(3);
        h.click_text(&h.app.lang.tr("More actions…"));
        h.frames(10);
        assert!(h.find_text(&h.app.lang.tr("What can I do?")).is_some() || h.find_where(|t| t.ends_with("What can I do?")).is_some(), "{:?}", h.on_screen());
        assert!(h.find_where(|t| t == "Simple actions" || t == "SIMPLE ACTIONS").is_some(), "{:?}", h.on_screen());
        assert!(h.find_text("Cast Spell (17)").is_none(), "combat only: {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-battle-more-actions"));
        }
    }
}

/// The Book pane beside each screen: Home (its campaigns under the
/// library when narrow), a character with its side panel, the GM's table
/// and a battle map. Shots in both themes; the PDF is invented.
#[test]
fn book_pane_beside_every_screen() {
    if !crate::book_viewer::can_view() {
        return;
    }
    let path = scratch().join("invented-beside.pdf");
    let body: &[&str] = &["Widgets are small things that hum.", "See p. 2 for more widgets."];
    invented_pdf(&path, &[("Widgets", body), ("More Widgets", body)]);
    let open = |h: &mut Harness| {
        crate::book_viewer::request(crate::book_viewer::Show { path: path.clone(), book: "~invented".into(), offset: 0, pdf_page: 1, query: None, find: None });
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !h.app.book.ready(1) && std::time::Instant::now() < end {
            h.frame(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.frames(20);
    };
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        open(&mut h);
        assert!(h.find_text("Campaigns").is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-pane-home"));
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.frames(10);
        h.shot(&format!("{tag}-pane-character"));
        // The side panel asked for: both beside the page.
        h.app.ws.inspector = Some(true);
        h.frames(10);
        h.shot(&format!("{tag}-pane-character-inspector"));
        drop(h);
        let (mut h, _) = gm_with_campaign(kind);
        h.frames(3);
        open(&mut h);
        h.shot(&format!("{tag}-pane-gm-table"));
        new_scene(&mut h, SceneKind::Battle);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(10);
        h.shot(&format!("{tag}-pane-battle"));
    }
}

/// The notes vault: the GM writes a page with a secret block (the GM
/// secret button), shares it; the player's Notes tab shows it without the
/// secret, and the player writes a page of their own that the GM reads.
/// Shots in both themes; the text is invented.
#[test]
fn notes_vault_gm_and_player() {
    use chummer_sync::msg::{AdminReply, AdminRequest};
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let (_file, _server) = online_campaign(&mut h);
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
        let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
        let anna = {
            let _g = rt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
        };
        assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        frames_until(&mut h, "Anna in the membership", |_| gm.try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.members.iter().any(|x| x.name == "Anna"))));
        // The GM's Notes page: a new page, its title, its text.
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Notes;
        h.frames(3);
        h.click_text("New page");
        h.frames(3);
        h.type_text("Mama Z");
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(2);
        h.type_text("# Mama Z\nA fixer by the docks. Sells guns to [[Runs/Run 3|our crew]] and #fixers.\nSee [[npc:Ghost]] and [[rule:Full Defense]].\n");
        h.frames(2);
        // The GM secret button: a block of its own.
        h.click_text("GM secret");
        h.frames(2);
        h.type_text("She works for Lone Star.");
        h.frames(3);
        // A picture (as a drop puts it): after the secret, for everyone.
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.key(Key::End, Modifiers::NONE);
        let mut png = Vec::new();
        image::RgbImage::from_fn(64, 40, |x, y| image::Rgb([(x * 4) as u8, (y * 6) as u8, 120])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        h.app.gm.as_mut().unwrap().notes.add_picture(&png).unwrap();
        h.frames(30);
        frames_until(&mut h, "the page on the server", |_| gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty() && r.notes().shown().values().any(|p| p.body.contains("::: gm\nShe works for Lone Star."))));
        h.shot(&format!("{tag}-notes-gm-edit"));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(3);
        // Edit, then Done (it used to crash: the draft gone mid-frame).
        h.click_text("Edit");
        h.frames(3);
        h.click_text("Done");
        h.frames(3);
        assert!(h.app.gm.as_ref().unwrap().notes.draft.is_none(), "reading again");
        // Shared with everyone: the one chip, then the confirm.
        h.click_text("GM only");
        h.click_text("All players");
        h.click_text("Show to them");
        frames_until(&mut h, "Anna's copy", |_| anna.try_replica().is_some_and(|r| r.notes().shown().values().any(|p| p.title == "Mama Z")));
        h.frames(5);
        // The title once: the body's own "# Mama Z" is not shown again.
        assert_eq!(h.texts.iter().filter(|(t, _)| t == "Mama Z").count(), 2, "the tree and the header: {:?}", h.on_screen());
        h.shot(&format!("{tag}-notes-gm-read"));
        // The vault's dialogs: delete a page, import a folder.
        h.app.gm.as_mut().unwrap().notes.ask_delete();
        h.frames(4);
        assert!(h.find_text("Keep").is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-notes-delete-dialog"));
        h.click_text("Keep");
        h.frames(3);
        let out = scratch().join(format!("vault-{tag}"));
        let _ = std::fs::remove_dir_all(&out);
        h.app.gm.as_mut().unwrap().notes.export_to(&gm, &out, &h.app.lang.clone());
        std::fs::write(out.join("Rico.md"), "A fixer too.").unwrap();
        h.app.gm.as_mut().unwrap().notes.ask_import(&gm, &out);
        h.frames(4);
        h.shot(&format!("{tag}-notes-import-dialog"));
        h.click_text("Cancel");
        h.frames(3);
        assert!(h.find_where(|t| t.ends_with("GM only")).is_some(), "the secret framed for the GM: {:?}", h.on_screen());
        let seen = anna.replica().notes().shown().values().find(|p| p.title == "Mama Z").unwrap().body.clone();
        assert!(!seen.contains("Lone Star"), "never to a player: {seen:?}");
        // Anna's Notes tab: the page, and one of her own.
        let mut hp = Harness::new(kind);
        hp.size = WIDE;
        hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
        let k = crate::workspace::space_key(&gm.link().campaign.to_string());
        hp.app.home = Some(crate::Home::Joined(k));
        frames_until(&mut hp, "the Notes switch", |hp| hp.find_text("Notes").is_some());
        hp.click_text("Notes");
        frames_until(&mut hp, "the page", |hp| hp.find_text("Mama Z").is_some());
        hp.click_text("Mama Z");
        hp.frames(5);
        assert!(hp.find_where(|t| t.contains("Lone Star")).is_none(), "{:?}", hp.on_screen());
        // The picture comes from the server.
        frames_until(&mut hp, "the picture", |hp| hp.find_where(|t| t.contains("on its way")).is_none());
        hp.frames(5);
        hp.shot(&format!("{tag}-notes-player"));
        hp.click_text("New page");
        hp.frames(3);
        hp.type_text("Anna's diary");
        hp.key(Key::Enter, Modifiers::NONE);
        hp.type_text("Mama Z looked nervous.");
        // (Saved a moment after the typing stops: the player's frames.)
        frames_until(&mut hp, "Anna's page saved", |_| anna.try_replica().is_some_and(|r| r.notes().shown().values().any(|p| p.title == "Anna's diary" && p.body.contains("nervous"))));
        frames_until(&mut h, "the GM reads Anna's page", |_| gm.try_replica().is_some_and(|r| r.notes().shown().values().any(|p| p.title == "Anna's diary" && p.body.contains("nervous"))));
        h.frames(3);
        assert!(h.find_text("Anna's diary").is_some(), "{:?}", h.on_screen());
        h.click_text("Anna's diary");
        h.frames(3);
        assert!(h.find_text("Edit").is_none(), "the GM reads, does not write");
        h.shot(&format!("{tag}-notes-gm-reads-player"));
        // Ctrl+K: the pages, and a new one when nothing matches.
        h.key(Key::K, Modifiers::COMMAND);
        h.frame(Vec::new());
        h.type_text("Mama");
        h.frames(3);
        assert!(h.find_text("Mama Z").is_some(), "{:?}", h.on_screen());
        h.key(Key::Escape, Modifiers::NONE);
        h.key(Key::K, Modifiers::COMMAND);
        h.frame(Vec::new());
        h.type_text("Zebra Gang");
        h.frames(3);
        assert!(h.find_text("New note: Zebra Gang").is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-notes-palette-new"));
        h.key(Key::Enter, Modifiers::NONE);
        frames_until(&mut h, "the new page", |_| gm.try_replica().is_some_and(|r| r.notes().shown().values().any(|p| p.title == "Zebra Gang")));
        assert!(h.app.close_campaign(true));
        h.frames(1);
    }
}

/// The notes tree by right-click and drag: a folder made and named in
/// place, a page dragged into it and another above it, a page renamed
/// (the link to it in another page follows, on the server), a folder
/// deleted with its page; then `[[` in the editor offers the pages. The
/// order is the server's.
#[test]
fn notes_tree_menus_and_drag() {
    use chummer_core::campaign::notes::{NoteItem, NotePage};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, server) = online_campaign(&mut h);
    let gm = gm_session(&h);
    let page = |title: &str, folder: &str, body: &str| NotePage { folder: folder.into(), body: body.into(), ..NotePage::new(title, None) };
    gm.edit_notes(|n| {
        n.put(page("Rico", "NPCs", "A fixer."));
        n.put(page("Docks", "", "Rainy."));
        n.put(page("Run 3", "", "Ask [[Rico]] about the job."));
    });
    // A page as the server keeps it, its links shown by title.
    let on_server = |gm: &chummer_sync::PlayerSession, title: &str| {
        gm.try_replica().filter(|r| r.notes().outbox().is_empty()).and_then(|r| {
            let all: Vec<NotePage> = r.notes().shown().values().cloned().collect();
            all.iter().find(|p| p.title == title).map(|p| NotePage { body: chummer_core::campaign::notes::ids_to_titles(&p.body, &all, |_| true), ..p.clone() })
        })
    };
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Notes;
    frames_until(&mut h, "the pages saved", |_| on_server(&gm, "Run 3").is_some_and(|p| p.rev == 1));
    // A row of the tree (on the left; the page's title is on the right).
    let row = |h: &Harness, t: &str| h.texts.iter().filter(|(s, _)| s.trim() == t).map(|(_, r)| *r).min_by(|a, b| a.left().total_cmp(&b.left()));
    let right_click = |h: &mut Harness, pos: Pos2| {
        h.frame(vec![Event::PointerMoved(pos)]);
        h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
        h.frame(vec![Event::PointerButton { pos, button: PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
        h.frames(2);
    };
    // A right-click on the space under the rows: a folder at the top,
    // named in place.
    let last = h.settled(|h| row(h, "Run 3")).unwrap();
    right_click(&mut h, last.center() + egui::vec2(0.0, 80.0));
    h.click_text("New folder");
    h.frames(2);
    h.type_text("Places");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(&mut h, "the folder Places", |_| gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty() && r.notes().folders().iter().any(|f| f.path == "Places")));
    // Two pages in it; Docks dragged in, last.
    gm.edit_notes(|n| {
        n.put(page("Pier", "Places", ""));
        n.put(page("Wharf", "Places", ""));
    });
    h.frames(3);
    let (docks, places) = (h.settled(|h| row(h, "Docks")).unwrap(), row(&h, "Places").unwrap());
    drag(&mut h, docks.center(), places.center());
    frames_until(&mut h, "Docks in Places", |_| on_server(&gm, "Docks").is_some_and(|p| p.folder == "Places"));
    let in_places = |gm: &chummer_sync::PlayerSession| -> Vec<String> {
        let r = gm.replica();
        let pages: Vec<NotePage> = r.notes().shown().values().cloned().collect();
        chummer_core::campaign::notes::tree(&pages, r.notes().folders()).into_iter().filter_map(|row| match row.item {
            NoteItem::Page(id) => pages.iter().find(|p| p.id == id && p.folder == "Places").map(|p| p.title.clone()),
            NoteItem::Folder(_) => None,
        }).collect()
    };
    assert_eq!(in_places(&gm), ["Pier", "Wharf", "Docks"]);
    // Wharf dropped under Pier, the row above it: it stays.
    h.frames(3);
    let (wharf, pier) = (h.settled(|h| row(h, "Wharf")).unwrap(), row(&h, "Pier").unwrap());
    drag(&mut h, wharf.center(), egui::pos2(pier.center().x, pier.bottom() + 3.0));
    h.frames(10);
    assert_eq!(in_places(&gm), ["Pier", "Wharf", "Docks"]);
    // Docks dropped under Pier: between them.
    let (docks, pier) = (h.settled(|h| row(h, "Docks")).unwrap(), row(&h, "Pier").unwrap());
    drag(&mut h, docks.center(), egui::pos2(pier.center().x, pier.bottom() + 3.0));
    frames_until(&mut h, "Docks after Pier", |_| gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty()) && in_places(&gm) == ["Pier", "Docks", "Wharf"]);
    h.frames(3);
    let (run, places) = (h.settled(|h| row(h, "Run 3")).unwrap(), h.find_text("Places").unwrap());
    // (By hand: a look at the line where it lands, before the release.)
    let to = egui::pos2(places.center().x, places.top() + 1.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(run.center())]);
    h.frame(vec![button(run.center(), true)]);
    for i in 1..=6 {
        h.frame(vec![Event::PointerMoved(run.center() + (to - run.center()) * (i as f32 / 6.0))]);
    }
    h.shot("dark-notes-tree-dropping");
    h.frame(vec![button(to, false)]);
    h.frames(2);
    frames_until(&mut h, "Run 3 above Places", |_| {
        gm.try_replica().is_some_and(|r| {
            let n = r.notes();
            let pages: Vec<NotePage> = n.shown().values().cloned().collect();
            let rows: Vec<NoteItem> = chummer_core::campaign::notes::tree(&pages, n.folders()).into_iter().map(|r| r.item).collect();
            let run = n.shown().values().find(|p| p.title == "Run 3").map(|p| NoteItem::Page(p.id));
            n.outbox().is_empty() && rows.iter().position(|i| Some(i) == run.as_ref()) == rows.iter().position(|i| *i == NoteItem::Folder("Places".into())).map(|k| k - 1)
        })
    });
    assert_eq!(on_server(&gm, "Run 3").unwrap().rev, 1, "a move keeps the revision");
    h.shot("dark-notes-tree-dragged");
    // Rico renamed from the tree: the link in Run 3 follows on the server.
    let rico = h.settled(|h| row(h, "Rico")).unwrap();
    right_click(&mut h, rico.center());
    h.shot("dark-notes-tree-menu");
    h.click_text("Rename");
    h.frames(2);
    h.type_text("Rico Rodriguez");
    h.key(Key::Enter, Modifiers::NONE);
    // (Kept by id: the link shows the new title, and Run 3 is unchanged.)
    frames_until(&mut h, "the link renamed", |_| on_server(&gm, "Run 3").is_some_and(|p| p.body == "Ask [[Rico Rodriguez]] about the job." && p.rev == 1));
    // NPCs deleted: it asks, and says what goes with it.
    h.frames(3);
    let npcs = h.settled(|h| row(h, "NPCs")).unwrap();
    right_click(&mut h, npcs.center());
    h.click_text("Delete folder…");
    h.frames(3);
    assert!(h.find_text("1 page in it goes too. Everyone who sees it loses it.").is_some(), "{:?}", h.on_screen());
    h.shot("dark-notes-folder-delete");
    h.click_text("Delete");
    frames_until(&mut h, "Rico's link a title again", |_| gm.try_replica().is_some_and(|r| r.notes().shown().values().any(|p| p.body == "Ask [[Rico Rodriguez]] about the job.")));
    frames_until(&mut h, "NPCs gone", |_| gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty() && !r.notes().folders().iter().any(|f| f.path == "NPCs") && !r.notes().shown().values().any(|p| p.title.starts_with("Rico"))));
    // `[[` in the editor: the pages offered; Enter takes one.
    let run = h.settled(|h| row(h, "Run 3")).unwrap();
    h.click_at(run.center());
    h.frames(2);
    h.click_text("Edit");
    h.frames(3);
    h.key(Key::End, Modifiers::COMMAND);
    h.type_text("\nMeet at [[do");
    h.frames(3);
    let tree_docks = row(&h, "Docks").unwrap();
    assert!(h.find_text("Docks").is_some_and(|r| r.left() > tree_docks.left() + 100.0), "the popup: {:?}", h.on_screen());
    h.shot("dark-notes-link-suggest");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    // A click on a suggestion, and Tab, take one too.
    h.type_text(" or [[w");
    h.frames(3);
    let tree_wharf = row(&h, "Wharf").unwrap();
    let pick = h.find_text("Wharf").filter(|r| r.left() > tree_wharf.left() + 100.0).expect("Wharf offered");
    h.click_at(pick.center());
    h.frames(3);
    h.type_text(" by [[pi");
    h.frames(3);
    h.key(Key::Tab, Modifiers::NONE);
    h.frames(2);
    h.type_text(" tonight.");
    // Meanwhile the page changes elsewhere: the draft takes it in, and
    // the save keeps both.
    {
        use chummer_sync::notes::NoteChange;
        let hub = server.campaign(&gm.link().campaign).unwrap();
        let mut other = hub.notes().pages().find(|p| p.title == "Run 3").cloned().unwrap();
        let rev = other.rev;
        other.body = other.body.replacen("Ask", "Please ask", 1);
        hub.ai_change("k", "Claude", NoteChange::Put { page: Box::new(other), base: rev, based_on: None }).unwrap();
    }
    frames_until(&mut h, "the draft merged", |h| h.find_where(|t| t.contains("Please ask")).is_some());
    h.type_text(" Bring cash.");
    h.click_text("Done");
    frames_until(&mut h, "the links written", |_| on_server(&gm, "Run 3").is_some_and(|p| p.body.starts_with("Please ask [[Rico") && p.body.ends_with("Meet at [[Docks]] or [[Wharf]] by [[Pier]] tonight. Bring cash.")));
    assert!(h.app.close_campaign(true));
    h.frames(1);
}

/// The vault's embeds and links: a member chip shows their card, a board
/// chip opens the board, a rule chip its knowledge entry; a board sticky's
/// page link opens the page; the vault out as a folder of Markdown files
/// and back in (a page updated, one added). The texts are invented.
#[test]
fn notes_vault_embeds_stickies_and_folders() {
    use chummer_core::knowledge::{Entry, Kind as KKind};
    use chummer_core::sources::SourceRef;
    let dir = scratch();
    let rule = Entry::of_record(KKind::Rule, "actions.xml", "invented-statue-stance", "Statue Stance", &SourceRef { book: "SR5".into(), page: 3 }, "STATUE STANCE\n\nAn invented ruling: stand very still.".into());
    crate::knowledge_ui::with_own(|s| s.add(&rule).unwrap()).unwrap();
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let gm = gm_session(&h);
    let member = h.app.gm.as_ref().unwrap().campaign.members[0].clone();
    // A board to embed.
    h.frames(3);
    new_scene(&mut h, SceneKind::Board);
    h.type_text("Docks");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    let board = h.app.gm.as_ref().unwrap().campaign.scenes.iter().find(|s| s.name == "Docks").map(|s| s.id).expect("the board");
    // A sticky on it that links to a page.
    let c = Pos2::new(h.size.x * 0.55, h.size.y * 0.5);
    h.click_at(c);
    h.key(Key::N, Modifiers::NONE);
    h.click_at(c);
    h.frames(2);
    h.type_text("See [[Mama Z]]");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    // The page, with its embeds.
    let mut page = chummer_core::campaign::notes::NotePage::new("Mama Z", None);
    page.folder = "NPCs".into();
    page.body = format!("Meet [[npc:{}]] at [[board:Docks]]; mind [[rule:Statue Stance]].\n", member.name);
    gm.edit_notes(|n| n.put(page.clone()));
    frames_until(&mut h, "the page", |_| gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty() && r.notes().shown().contains_key(&page.id)));
    // The sticky's link: selected, its bar offers the page.
    h.click_at(c);
    h.frames(3);
    h.click_text("Mama Z");
    h.frames(4);
    assert_eq!(h.app.gm.as_ref().unwrap().page, crate::gm_screen::drawer::GmPage::Notes, "the notes, at the page");
    let chip = format!(" {}", member.name);
    assert!(h.find_where(|t| t.ends_with(&chip)).is_some(), "{:?}", h.on_screen());
    // The chips.
    h.click_where("the member chip", |t| t.ends_with(&chip));
    h.frames(3);
    let g = h.app.gm.as_ref().unwrap();
    assert_eq!((g.page, g.selected), (crate::gm_screen::drawer::GmPage::Table, Some(member.id)), "the member's card");
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Notes;
    h.frames(3);
    h.click_where("the board chip", |t| t.ends_with(" Docks") && t.len() < 12);
    h.frames(3);
    assert!(matches!(h.app.gm.as_ref().unwrap().page, crate::gm_screen::drawer::GmPage::Scene(_, id) if id == board), "the board");
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Notes;
    h.frames(3);
    h.click_where("the rule chip", |t| t.ends_with(" Statue Stance"));
    h.frames(4);
    assert!(h.app.show_knowledge && h.find_where(|t| t.contains("stand very still")).is_some(), "the rule: {:?}", h.on_screen());
    h.app.show_knowledge = false;
    h.frames(3);
    // Out as a folder, then back in: the page updated, a new one added.
    let out = dir.join("vault-export");
    let _ = std::fs::remove_dir_all(&out);
    h.app.gm.as_mut().unwrap().notes.export_to(&gm, &out, &h.app.lang.clone());
    let md = std::fs::read_to_string(out.join("NPCs").join("Mama Z.md")).expect("the page as a file");
    assert!(md.contains("[[board:Docks]]"));
    std::fs::write(out.join("NPCs").join("Mama Z.md"), md.replace("mind", "beware"))
        .unwrap();
    std::fs::write(out.join("Rico.md"), "A fixer too. See [[Mama Z]].").unwrap();
    h.app.gm.as_mut().unwrap().notes.import_from(&gm, &out, &h.app.lang.clone());
    frames_until(&mut h, "the import on the server", |_| {
        gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty() && r.notes().shown().values().any(|p| p.title == "Rico") && r.notes().shown().get(&page.id).is_some_and(|p| p.body.contains("beware")))
    });
    assert_eq!(gm.replica().notes().shown().len(), 2, "updated in place, not doubled");
    crate::knowledge_ui::with_own(|s| s.delete(&rule.key).unwrap()).unwrap();
    assert!(h.app.close_campaign(true));
}

/// AI access: the campaign's ⋯ menu opens the dialog, and a new key is
/// shown once with the `claude mcp add` command. On the Notes page a page
/// the AI changed says so and is undone from there, and a page it deleted
/// comes back from "Deleted by the AI". Both themes; the text is invented.
#[test]
fn ai_access_and_undo() {
    use chummer_sync::notes::NoteChange;
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let (_file, server) = online_campaign_with(&mut h, true);
        let gm = gm_session(&h);
        let campaign = gm.link().campaign;
        // The campaign's ⋯ menu (the sidebar's, leftmost): AI access….
        let dots = h.settled(|h| h.texts.iter().filter(|(t, _)| t.trim() == crate::workspace::icons::DOTS_THREE).map(|(_, r)| *r).min_by(|a, b| a.left().total_cmp(&b.left()))).expect("the campaign's ⋯");
        h.click_at(dots.center());
        h.frames(2);
        h.click_text("AI access…");
        h.frames(3);
        assert!(h.find_text("No keys yet.").is_some(), "{:?}", h.on_screen());
        h.click_text("New key");
        frames_until(&mut h, "the key", |h| h.app.gm.as_ref().unwrap().ai_access.as_ref().is_some_and(|a| a.made.is_some()));
        frames_until(&mut h, "the key listed", |h| h.find_text("Claude").is_some());
        let (label, key) = h.app.gm.as_ref().unwrap().ai_access.as_ref().unwrap().made.clone().unwrap();
        assert_eq!(label, "Claude");
        assert!(key.starts_with("chummer-ai_"), "{key}");
        assert!(h.find_where(|t| t.contains("shown only once")).is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-ai-access"));
        h.click_text("Done");
        h.frames(3);
        assert!(h.app.gm.as_ref().unwrap().ai_access.is_none());

        // Two GM pages; the AI edits one and deletes the other.
        let mut docks = chummer_core::campaign::notes::NotePage::new("Docks", None);
        docks.body = "Rainy.\n".into();
        let mut rico = chummer_core::campaign::notes::NotePage::new("Rico", None);
        rico.body = "A fixer.\n".into();
        gm.edit_notes(|n| {
            n.put(docks.clone());
            n.put(rico.clone())
        });
        gm.sync_soon();
        let hub = server.campaign(&campaign).unwrap();
        frames_until(&mut h, "the pages on the server", |_| hub.notes().pages().count() >= 2);
        let key_id = server.ai_keys().unwrap().list(campaign)[0].id.clone();
        let mut edited = hub.notes().page(&docks.id).cloned().unwrap();
        edited.body = "Rainy and dark. The AI wrote this.\n".into();
        hub.ai_change(&key_id, "Claude", NoteChange::Put { page: Box::new(edited), base: 1, based_on: None }).unwrap();
        hub.ai_change(&key_id, "Claude", NoteChange::Delete(rico.id)).unwrap();
        frames_until(&mut h, "the before copies here", |_| gm.try_replica().is_some_and(|r| r.notes().ai().count() == 2));

        // The Notes page: the AI's change, said, with its Undo.
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Notes;
        h.frames(3);
        h.click_text("Docks");
        h.frames(3);
        assert!(h.find_where(|t| t.contains("Changed by the AI assistant (Claude)")).is_some(), "{:?}", h.on_screen());
        assert!(h.find_where(|t| t.contains("Deleted by the AI (1)")).is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-notes-ai-changed"));
        h.click_text("Undo the AI's change…");
        h.frames(3);
        h.shot(&format!("{tag}-notes-ai-undo-dialog"));
        h.click_text("Undo");
        frames_until(&mut h, "the Docks as they were", |_| hub.notes().page(&docks.id).is_some_and(|p| p.body == "Rainy.\n"));
        h.frames(3);
        assert!(h.find_where(|t| t.contains("Changed by the AI assistant")).is_none(), "{:?}", h.on_screen());

        // The deleted page back.
        h.click_where("Deleted by the AI", |t| t.contains("Deleted by the AI (1)"));
        h.frames(3);
        h.shot(&format!("{tag}-notes-ai-deleted"));
        h.click_text("Bring back");
        frames_until(&mut h, "Rico back", |_| hub.notes().page(&rico.id).is_some_and(|p| p.body == "A fixer.\n"));
        h.frames(3);
        assert!(h.find_where(|t| t.contains("Deleted by the AI")).is_none(), "{:?}", h.on_screen());
        drop(hub);
        assert!(h.app.close_campaign(true));
        h.frames(1);
    }
}

/// Sharing (R45): the chip and its popover on a notes page and on a
/// board; showing either to more players asks first, with a look at the
/// player's view; narrowing does not ask. Shots in both themes; the text
/// is invented.
#[test]
fn sharing_chip_popover_and_reveal_confirm() {
    use chummer_sync::msg::{AdminReply, AdminRequest};
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let (_file, _server) = online_campaign(&mut h);
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
        let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
        let anna = {
            let _g = rt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
        };
        assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        frames_until(&mut h, "Anna in the membership", |_| gm.try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.members.iter().any(|x| x.name == "Anna"))));

        // A notes page with a secret block.
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Notes;
        h.frames(3);
        h.click_text("New page");
        h.frames(3);
        h.type_text("Pier 9");
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(2);
        h.type_text("The crates arrive at midnight.\n");
        h.click_text("GM secret");
        h.frames(2);
        h.type_text("The buyer is a decoy.");
        h.frames(3);
        frames_until(&mut h, "the page on the server", |_| gm.try_replica().is_some_and(|r| r.notes().outbox().is_empty() && r.notes().shown().values().any(|p| p.body.contains("decoy"))));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(3);
        // The chip opens the popover; Choose players shows the ticks.
        h.click_text("GM only");
        h.frames(2);
        assert!(h.find_text("All players").is_some() && h.find_text("Choose players").is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-share-note-popover"));
        h.click_text("Choose players");
        h.frames(2);
        h.click_text("Anna");
        h.frames(2);
        assert!(h.find_text("Show to them").is_none(), "a tick alone asks nothing");
        h.shot(&format!("{tag}-share-note-choose"));
        h.click_text("Show to Anna");
        h.frames(3);
        // The button asks once, naming her and the page.
        assert!(h.find_text("Show to them").is_some(), "the confirm: {:?}", h.on_screen());
        assert!(h.find_where(|t| t.starts_with("Anna will see \"Pier 9\" now.")).is_some(), "{:?}", h.on_screen());
        assert!(anna.replica().notes().shown().values().all(|p| p.title != "Pier 9"), "nothing sent before the yes");
        h.click_where("View as player", |t| t.ends_with("View as player"));
        h.frames(3);
        assert!(h.find_where(|t| t.ends_with("Hide the player's view")).is_some(), "the preview: {:?}", h.on_screen());
        h.shot(&format!("{tag}-share-note-confirm"));
        h.click_text("Show to them");
        frames_until(&mut h, "Anna's copy", |_| anna.try_replica().is_some_and(|r| r.notes().shown().values().any(|p| p.title == "Pier 9")));
        let seen = anna.replica().notes().shown().values().find(|p| p.title == "Pier 9").unwrap().body.clone();
        assert!(!seen.contains("decoy"), "the secret stays: {seen:?}");
        h.frames(5);
        assert!(h.find_text("Anna").is_some(), "the chip names her: {:?}", h.on_screen());
        h.shot(&format!("{tag}-share-note-shared"));

        // A board: All players asks; "View as player" shows the player view.
        new_scene(&mut h, SceneKind::Board);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(3);
        let board = |h: &Harness| -> chummer_core::campaign::scene::Scene {
            let g = h.app.gm.as_ref().unwrap();
            let id = match g.page {
                crate::gm_screen::drawer::GmPage::Scene(_, id) => id,
                _ => panic!("a board"),
            };
            gm.replica().scenes().shown()[&id].clone()
        };
        h.click_text("GM only");
        h.click_text("All players");
        h.frames(3);
        assert!(h.find_where(|t| t.starts_with("All players will see")).is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-share-board-confirm"));
        h.click_where("View as player", |t| t.ends_with("View as player"));
        h.frames(3);
        assert!(h.app.gm.as_ref().unwrap().view_players, "the board's player view");
        assert_eq!(board(&h).visibility, Visibility::Gm, "not shared by a look");
        h.app.gm.as_mut().unwrap().view_players = false;
        h.frames(2);
        h.click_text("GM only");
        h.click_text("All players");
        h.click_text("Show to them");
        frames_until(&mut h, "Anna's board", |_| anna.try_replica().is_some_and(|r| !r.scenes().shown().is_empty()));
        h.frames(3);
        h.shot(&format!("{tag}-share-board-shared"));
        // Narrowing to Anna does not ask.
        h.click_text("All players");
        h.click_text("Choose players");
        h.click_text("Anna");
        h.click_text("Save");
        h.frames(3);
        assert!(h.find_text("Show to them").is_none(), "narrowing never asks");
        frames_until(&mut h, "the board for Anna alone", |h| matches!(board(h).visibility, Visibility::Members(ref m) if m.len() == 1));
    }
}
