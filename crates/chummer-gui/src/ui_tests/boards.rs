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
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Boards;
    h.frames(3);
    h
}

/// Make a board and name it; add a note by keyboard and mouse, write in it,
/// drag it, undo and redo the drag, delete it and undo that; share the board.
#[test]
fn gm_board_notes_drag_undo_and_share() {
    let mut h = boards_page(ThemeKind::Dark);
    h.click_text("New");
    h.frames(2);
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

    // Share it with the players.
    h.click_text("Players");
    h.frames(2);
    assert_eq!(board(&h).visibility, Visibility::Players);
    assert!(h.app.gm.as_ref().unwrap().campaign.scenes.iter().any(|s| s.for_players().is_some()));
}

/// A rectangle drawn with the mouse, an arrow, text; then the shot.
#[test]
fn gm_board_shapes_and_shot() {
    let mut h = boards_page(ThemeKind::Dark);
    h.click_text("New");
    h.frames(2);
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
    h.type_text("Warehouse 7, Nadodrze");
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::N, Modifiers::NONE);
    h.click_at(c + Vec2::new(180.0, 0.0));
    h.frames(2);
    h.type_text("Meet the fixer at 23:00. Bring the chip.");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    let kinds: Vec<&str> = board(&h).objects.iter().map(|o| o.kind.noun()).collect();
    assert_eq!(kinds, ["Rectangle", "Arrow", "Text", "Note"], "{:?}", board(&h).objects);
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
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Boards;
    h.frames(3);
    h.click_text("New");
    h.frames(2);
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
    h.click_text("Players");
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
