//! The GM's stash and hidden things, in the GM's app and in the player's,
//! on a server; their shots (target/shots/*-stash-*, *-hidden-*).

use chummer_core::campaign::{MemberId, StashNote, STASH};
use chummer_core::command::{Command, RecordRef};
use chummer_core::hidden;
use chummer_core::items::Purchase;
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::{CharacterId, PlayerSession};

use super::*;
use crate::gm_screen::drawer::GmPage;

struct Table {
    h: Harness,
    /// The player's app.
    p: Harness,
    pc: MemberId,
    pc_name: String,
    c: CharacterId,
    _anna: PlayerSession,
    _keep: (std::path::PathBuf, chummer_sync::server::Server),
}

/// A campaign online, its first character played by Anna, whose app has
/// it open.
fn table(kind: ThemeKind) -> Table {
    let mut h = Harness::new(kind);
    h.size = Vec2::new(1500.0, 950.0);
    let keep = online_campaign(&mut h);
    let (pc, pc_name) = {
        let m = &h.app.gm.as_ref().unwrap().campaign.members[0];
        (m.id, m.name.clone())
    };
    let c = crate::gm_screen::online::character_id(pc);
    let rt = h.app.online.handle();
    let gm = gm_session(&h);
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let anna = {
        let _g = rt.enter();
        PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    rt.block_on(anna.sync());
    frames_until(&mut h, "Anna has it", |h| h.app.gm.as_ref().unwrap().campaign.member(pc).unwrap().is_player() && anna.try_replica().is_some_and(|r| r.character(&c).is_some()));
    let mut p = Harness::new(kind);
    p.size = Vec2::new(1500.0, 950.0);
    p.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
    p.app.open_player(0, c.clone());
    p.frames(5);
    Table { h, p, pc, pc_name, c, _anna: anna, _keep: keep }
}

fn add(h: &mut Harness, m: MemberId, tag: &str, name: &str, parent: Option<String>) -> String {
    let d = h.app.gm.as_mut().unwrap().member_doc_mut(&mut h.app.views, m).expect("its document");
    let guids = |ch: &chummer_core::character::Character| -> Vec<String> { ch.doc.elements().flat_map(|l| l.elements()).filter(|e| e.get("name") == name).map(|e| e.get("guid")).collect() };
    let had = guids(d.ch());
    let purchase = Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, parent, ..Default::default() };
    d.apply(Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase }).unwrap_or_else(|e| panic!("{name}: {}", e.reason));
    guids(d.ch()).into_iter().find(|g| !had.contains(g)).unwrap_or_default()
}

fn has(h: &Harness, m: MemberId, name: &str) -> usize {
    let id = crate::gm_screen::online::character_id(m);
    let s = gm_session(h);
    let r = s.replica();
    r.confirmed(&id).map_or(0, |ch| hidden::KINDS.iter().flat_map(|(l, t)| ch.items(l, t)).filter(|e| e.get("name") == name).count())
}

fn page(h: &mut Harness, p: GmPage) {
    h.app.home = Some(Home::Campaign);
    h.app.ws_go(crate::workspace::DocKey::Campaign, Section::GmPage(p));
    h.frames(20);
    h.app.status = None;
    h.frames(2);
}

/// Prepared, given by a drag, taken back, given hidden, revealed; the
/// player's app has it when it should, and says so.
#[test]
fn from_the_stash_to_a_player_and_back() {
    stash_and_hidden(ThemeKind::Dark, None);
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_stash() {
    stash_and_hidden(ThemeKind::Dark, Some("dark"));
    stash_and_hidden(ThemeKind::Light, Some("light"));
}

fn stash_and_hidden(kind: ThemeKind, tag: Option<&str>) {
    let Table { mut h, mut p, pc, pc_name, c, _anna, _keep } = table(kind);
    let shot = |h: &mut Harness, name: &str| {
        if let Some(t) = tag {
            h.shot(&format!("{t}-{name}"));
        }
    };
    page(&mut h, GmPage::Stash);
    assert!(h.find_text("Nothing in the stash").is_some(), "{:?}", h.on_screen());
    shot(&mut h, "stash-empty");
    // The first thing makes the stash, and opens it.
    h.click_text("Prepare something");
    frames_until(&mut h, "the stash's tab", |h| h.app.views.iter().any(|v| v.is_stash()));
    assert!(h.app.gm.as_ref().unwrap().campaign.members.iter().all(|m| m.id != STASH));
    let gun = add(&mut h, STASH, "weapon", "Ares Alpha", None);
    add(&mut h, STASH, "accessory", "Laser Sight", Some(gun.clone()));
    let car = add(&mut h, STASH, "vehicle", "Steel Lynx Combat Drone (Large)", None);
    let ware = add(&mut h, STASH, "cyberware", "Cybereyes Basic System", None);
    add(&mut h, STASH, "gear", "Medkit", None);
    for _ in 0..4 {
        add(&mut h, STASH, "cyberware", "Wired Reflexes", None);
    }
    h.frames(20);
    shot(&mut h, "stash-tab");
    {
        let gm = h.app.gm.as_mut().unwrap();
        gm.campaign.set_stash_note(StashNote { id: gun.clone(), note: "In the locker by the pier".into(), group: "Warehouse".into(), meant: Some(pc) });
        gm.campaign.set_stash_note(StashNote { id: car.clone(), note: String::new(), group: "Warehouse".into(), meant: None });
        gm.campaign.set_stash_note(StashNote { id: ware.clone(), note: "Before the memory loss".into(), group: String::new(), meant: Some(pc) });
        gm.changed = true;
    }
    page(&mut h, GmPage::Stash);
    assert!(h.find_text("Ares Alpha").is_some(), "{:?}", h.on_screen());
    shot(&mut h, "stash-page");
    // The menus.
    let give = h.find_text("Give").unwrap().center();
    h.click_at(give);
    h.frames(5);
    shot(&mut h, "stash-give");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    if tag.is_some() {
        for w in [1100.0, 900.0] {
            h.size = Vec2::new(w, 900.0);
            h.frames(5);
            shot(&mut h, &format!("stash-page-{w}"));
        }
        h.size = Vec2::new(1500.0, 950.0);
        h.frames(5);
        let at = h.find_text("Ares Alpha").unwrap().center();
        right_click(&mut h, at);
        shot(&mut h, "stash-menu");
        let at = h.find_where(|t| t.contains("Note, group")).unwrap().center();
        h.click_at(at);
        h.frames(10);
        shot(&mut h, "stash-note");
        h.click_text("Cancel");
        h.frames(5);
    }
    // Dragged onto the player's character.
    let from = h.find_text("Ares Alpha").unwrap().center();
    let to = h.texts.iter().filter(|(t, r)| *t == pc_name && r.left() > 1200.0).map(|(_, r)| r.center()).next().expect("in the roster");
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=8 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
    }
    h.frames(2);
    shot(&mut h, "stash-drag");
    h.frame(vec![button(to, false)]);
    frames_until(&mut h, "given", |h| has(h, pc, "Ares Alpha") == 1 && has(h, STASH, "Ares Alpha") == 0);
    frames_until(&mut h, "said", |h| h.app.status.as_ref().is_some_and(|s| !s.1 && s.0.starts_with("Gave Ares Alpha")));
    frames_until(&mut p, "it reaches the player, who is told", |p| p.app.status.as_ref().is_some_and(|s| s.0.contains("got Ares Alpha")));
    // (The chat can say so before the character's change is there.)
    frames_until(&mut p, "it is on the sheet", |p| p.app.views[0].doc().ch().items("weapons", "weapon").iter().any(|w| w.get("guid") == gun));
    assert_eq!(p.app.views[0].doc().ch().items("weapons", "weapon").iter().find(|w| w.get("guid") == gun).unwrap().child("accessories").unwrap().elements().filter(|a| a.get("name") == "Laser Sight").count(), 1, "with what is on it");
    // Given hidden: the numbers, not the thing.
    h.app.gm.as_mut().unwrap().stash_give(&h.app.engine.clone(), &crate::gm_screen::stash::DragStash { guid: ware.clone(), name: "Cybereyes".into() }, pc, true, &h.app.lang);
    frames_until(&mut h, "given hidden", |h| has(h, pc, "Cybereyes Basic System") == 1);
    let essence = |h: &Harness| h.app.engine.sheet(gm_session(h).replica().confirmed(&c).unwrap()).essence;
    let gm_essence = essence(&h);
    frames_until(&mut p, "the player's essence", |p| (p.app.engine.sheet(p.app.views[0].doc().ch()).essence - gm_essence).abs() < 1e-9);
    assert!(p.app.views[0].doc().ch().items("cyberwares", "cyberware").iter().all(|e| e.get("name") != "Cybereyes Basic System"));
    // On the GM's sheet: marked; the player's: nothing there.
    h.app.open_member(pc);
    let i = h.app.views.iter().position(|v| v.campaign_member == Some(pc)).unwrap();
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.frames(20);
    h.app.status = None;
    h.frames(2);
    assert!(h.find_where(|t| t.ends_with(" Hidden")).is_some(), "{:?}", h.on_screen());
    shot(&mut h, "hidden-gm");
    p.app.views[0].ws_go(Section::Page(Tab::Cyberware));
    p.frames(20);
    shot(&mut p, "hidden-player");
    let row = first(&h, "Cybereyes");
    right_click(&mut h, row);
    shot(&mut h, "hidden-menu");
    let at = h.find_where(|t| t.contains("What the player sees")).unwrap().center();
    h.click_at(at);
    h.frames(10);
    h.type_text("An itch");
    h.frames(3);
    shot(&mut h, "hidden-hint");
    h.click_text("Done");
    h.frames(5);
    // Its words in the player's breakdown: an attribute the GM's hidden
    // ware raises.
    let g = add(&mut h, pc, "bioware", "Suprathyroid Gland", None);
    h.app.views[i].doc_mut().apply(Command::SetHidden { container: "cyberwares".into(), guid: g.clone(), hidden: Some("A racing heart".into()) }).unwrap();
    frames_until(&mut p, "its words", |p| p.app.views[0].attribute_sources("STR").iter().any(|s| s.contains("A racing heart")));
    p.app.views[0].ws_go(Section::Page(Tab::Common));
    p.frames(20);
    shot(&mut p, "hidden-player-attributes");
    // Revealed: there, and said.
    h.frames(20);
    let row = first(&h, "Cybereyes");
    right_click(&mut h, row);
    let at = h.find_where(|t| t.contains("Reveal to the player")).unwrap_or_else(|| panic!("{row:?} {:?}", h.on_screen().split_off(130))).center();
    h.click_at(at);
    frames_until(&mut p, "told", |p| p.app.status.as_ref().is_some_and(|s| s.0.contains("found out about Cybereyes")));
    frames_until(&mut p, "their own row", |p| p.app.views[0].doc().ch().items("cyberwares", "cyberware").iter().any(|e| e.get("name") == "Cybereyes Basic System"));
    // Back to the stash, from its row.
    h.app.views[i].ws_go(Section::Gear(2));
    h.frames(20);
    let row = first(&h, "Ares Alpha");
    right_click(&mut h, row);
    let at = h.find_where(|t| t.contains("Take back to the stash")).unwrap().center();
    h.click_at(at);
    frames_until(&mut h, "taken back", |h| has(h, pc, "Ares Alpha") == 0 && has(h, STASH, "Ares Alpha") == 1);
    // A quality: hidden from its row, by its eye.
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.size = Vec2::new(1500.0, 1900.0);
    h.frames(20);
    let q = h.app.views[i].doc().ch().items("qualities", "quality")[0].get("name");
    let row = first(&h, &q);
    let eye = h.texts.iter().filter(|(t, r)| *t == crate::workspace::icons::EYE && r.center().y > 300.0).map(|(_, r)| r.center()).min_by(|a, b| (a.y - row.y).abs().total_cmp(&(b.y - row.y).abs())).expect("its eye");
    h.click_at(eye);
    h.frames(5);
    let at = h.find_where(|t| t.contains("Hide from the player")).unwrap().center();
    h.click_at(at);
    frames_until(&mut h, "hidden", |h| h.app.views[i].doc().ch().items("qualities", "quality")[0].child(hidden::MARK).is_some());
    h.frames(5);
    shot(&mut h, "hidden-qualities");
    frames_until(&mut p, "gone from the player's", |p| p.app.views[0].doc().ch().items("qualities", "quality").iter().all(|e| e.get("name") != q));
    h.size = Vec2::new(1500.0, 950.0);
    // Contacts: the mark, and the button in the details.
    let who = h.app.views[i].doc().ch().items("contacts", "contact")[0].get("guid");
    h.app.views[i].doc_mut().apply(Command::SetHidden { container: "contacts".into(), guid: who, hidden: Some(String::new()) }).unwrap();
    h.app.views[i].ws_go(Section::Page(Tab::Relationships));
    h.frames(20);
    let c0 = h.app.views[i].doc().ch().items("contacts", "contact")[0].get("name");
    let row = first(&h, &c0);
    h.click_at(row);
    h.frames(20);
    shot(&mut h, "hidden-contacts");
    // The catalog's switch.
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.app.views[i].ws_open_catalog((Tab::Cyberware, 0), "cyberware");
    h.frames(20);
    h.click_text("Datajack");
    h.frames(20);
    let eye = h.texts.iter().filter(|(t, r)| *t == crate::workspace::icons::EYE_SLASH && r.left() > 900.0).map(|(_, r)| r.center()).next_back().expect("the Hidden switch");
    h.click_at(eye);
    h.frames(5);
    shot(&mut h, "hidden-catalog");
}

/// The item's row (its details are below).
fn first(h: &Harness, name: &str) -> Pos2 {
    h.texts.iter().find(|(t, _)| t.starts_with(name)).unwrap_or_else(|| panic!("{name}: {:?}", h.on_screen())).1.center()
}

fn right_click(h: &mut Harness, at: Pos2) {
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frames(10);
}
