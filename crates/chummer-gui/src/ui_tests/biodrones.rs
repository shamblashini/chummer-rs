//! A rigger's biodrone, at the table and on the battle map, and a
//! critter's bite.

use super::boards::battle_with_rigger;
use super::commlink::Scene;
use super::*;
use chummer_core::campaign::{Member, MemberKind};
use chummer_core::character::Character;
use chummer_core::command::{Command, RecordRef};
use chummer_core::contacts::ContactType;
use chummer_core::engine::Engine;
use chummer_core::items::Purchase;
use chummer_core::play::rigging::{Mode, MODE_FIELD};
use chummer_sync::commlink::Ident;
use chummer_sync::msg::AdminRequest;

fn ware(name: &str) -> Command {
    Command::AddItem { tag: "cyberware".into(), record: RecordRef { name: name.into(), ..Default::default() }, purchase: Purchase { free: true, rating: 1, ..Default::default() } }
}

/// A dog with CAST and TRACES.
fn dog(engine: &Engine) -> Character {
    let spec = chummer_core::gm::critter::NewCritter { settings_id: "223a11ff-80e0-428b-89a9-6ef1c243b8b6".into(), metatype: "Dog".into(), name: "Biscuit".into(), ..Default::default() };
    let mut ch = chummer_core::gm::critter::create(engine, &spec).unwrap();
    for (k, n) in ["CAST", "TRACES"].into_iter().enumerate() {
        chummer_core::command::apply(&mut ch, engine, &chummer_core::command::Envelope::new(ware(n), k as u64 + 1, 0, "")).unwrap();
    }
    ch
}

/// The weapon and its dice on a tile that starts with `label`.
fn tile(h: &Harness, label: &str) -> egui::Rect {
    h.find_where(|t| t.starts_with(label)).unwrap_or_else(|| panic!("{label}: {:?}", h.on_screen()))
}

fn at_the_table(kind: ThemeKind) {
    let mut s = Scene::new(kind);
    let tag = if kind == ThemeKind::Dark { "dark" } else { "light" };
    let Ident::Pc(pc) = s.anna_pc.clone() else { unreachable!() };
    let engine = s.gm.app.engine.clone();
    frames_until(&mut s.gm, "the players in the roster", |h| h.app.gm.as_ref().unwrap().campaign.members.iter().filter(|m| m.owner.is_some()).count() == 2);
    let ch = dog(&engine);
    let mid = s.gm.app.gm.as_mut().unwrap().add_member(Member::embedded(MemberKind::Critter, &ch), ch, &engine);
    let id = crate::gm_screen::online::character_id(mid);
    let gs = s.gs.clone();
    frames_until(&mut s.gm, "the critter on the server", |_| gs.try_replica().is_some_and(|r| r.character(&id).is_some()));
    // Hers to play, and linked as her pet.
    let owner = gs.replica().membership().unwrap().characters.iter().find(|c| c.id == pc).unwrap().owner;
    gs.admin_now(AdminRequest::SetOwner { id: id.clone(), owner });
    let a = s.a.clone();
    let h = &mut s.anna;
    frames_until(h, "the dog in her app", |_| a.try_replica().is_some_and(|r| r.character(&id).is_some()));
    let v = h.app.views[0].doc_mut();
    v.apply(ware("Control Rig")).unwrap();
    v.apply(Command::AddContact { kind: ContactType::Pet }).unwrap();
    let contact = v.ch().items("contacts", "contact").last().unwrap().get("guid");
    v.apply(Command::LinkContactMember { contact: contact.clone(), character: id.0.clone(), name: "Biscuit".into(), metatype: "Dog".into() }).unwrap();
    h.size = Vec2::new(1500.0, 1500.0);
    go_special(h, Section::Play);
    h.size = Vec2::new(1500.0, 1500.0);
    h.frames(6);
    assert!(h.find_text("Biscuit").is_some() && h.find_text("Directed").is_some(), "{:?}", h.on_screen());
    tile(h, "Claws/Bite");
    h.shot(&format!("{tag}-biodrone-own"));
    h.click_text("Cold");
    h.frames(4);
    let mode = |h: &Harness| h.app.views[0].ch().items("contacts", "contact").iter().find(|c| c.get("guid") == contact).map(|c| c.get(MODE_FIELD));
    assert_eq!(mode(h).as_deref(), Some(Mode::Cold.key()));
    h.shot(&format!("{tag}-biodrone-jumped-in"));
    // Its bite rolls the rigger's dice.
    let rolls = h.app.views[0].ws_roll_count();
    let at = tile(h, "Claws/Bite").center();
    h.click_at(at);
    h.frames(3);
    assert_eq!(h.app.views[0].ws_roll_count(), rolls + 1);
    // Hurt while jumped in: the dog's own track, and biofeedback.
    a.edit_now(&id, Command::SetPhysicalDamage { filled: 2 }).unwrap();
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("2/")).is_some(), "{:?}", h.on_screen());
}

#[test]
fn a_rigger_controls_a_critter_at_the_table() {
    at_the_table(ThemeKind::Dark);
}

#[test]
#[ignore = "pictures"]
fn shots_biodrone_light() {
    at_the_table(ThemeKind::Light);
}

fn on_the_map(kind: ThemeKind) {
    let (mut h, members) = gm_with_campaign(kind);
    let tag = if kind == ThemeKind::Dark { "dark" } else { "light" };
    let engine = h.app.engine.clone();
    let ch = dog(&engine);
    let mid = h.app.gm.as_mut().unwrap().add_member(Member::embedded(MemberKind::Critter, &ch), ch, &engine);
    {
        let App { gm, views, .. } = &mut h.app;
        let d = gm.as_mut().unwrap().member_doc_mut(views, members[0].0).unwrap();
        d.apply(ware("Control Rig")).unwrap();
        d.apply(Command::AddContact { kind: ContactType::Pet }).unwrap();
        let contact = d.ch().items("contacts", "contact").last().unwrap().get("guid");
        d.apply(Command::LinkContactMember { contact, character: mid.to_string(), name: "Biscuit".into(), metatype: "Dog".into() }).unwrap();
    }
    h.size = Vec2::new(1500.0, 1300.0);
    battle_with_rigger(&mut h);
    h.click_where("the wheel's rigger console", |t| t == crate::workspace::icons::ROBOT);
    h.frames(40);
    assert!(h.find_text("Biscuit").is_some(), "{:?}", h.on_screen());
    let deploy = h.texts.iter().filter(|(t, _)| t == "Deploy").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    h.click_at(deploy.center());
    h.frames(4);
    let on_map = |h: &Harness| h.app.gm.as_ref().unwrap().open_battle().objects.iter().any(|o| matches!(&o.kind, chummer_core::campaign::scene::Kind::Token { member: Some(m), vehicle: None, .. } if *m == mid.to_string()));
    assert!(on_map(&h), "its token");
    // (The drone's switch has a Hot too: the dog's is the lower.)
    let hot = h.texts.iter().filter(|(t, _)| t == "Hot").map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    h.click_at(hot.center());
    h.frames(4);
    let App { gm, views, .. } = &mut h.app;
    let d = gm.as_mut().unwrap().member_doc_mut(views, members[0].0).unwrap();
    assert!(d.ch().items("contacts", "contact").iter().any(|c| c.get(MODE_FIELD) == Mode::Hot.key()));
    h.shot(&format!("{tag}-biodrone-console"));
}

#[test]
fn a_biodrone_on_the_battle_map() {
    on_the_map(ThemeKind::Dark);
}

#[test]
#[ignore = "pictures"]
fn shots_biodrone_map_light() {
    on_the_map(ThemeKind::Light);
}

/// A critter from before: its bite is text on its power until the notice
/// on its weapons makes it one.
#[test]
fn an_old_critters_bite_becomes_a_weapon() {
    let mut h = Harness::new(ThemeKind::Dark);
    let engine = h.app.engine.clone();
    let mut ch = dog(&engine);
    let bite = ch.items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Claws/Bite").unwrap().get("guid");
    ch.remove_item("weapons", &bite);
    h.app.views.push(crate::view::CharacterView::new(ch, &engine));
    h.app.active = h.app.views.len() - 1;
    h.app.home = None;
    h.size = WIDE;
    go_special(&mut h, Section::Play);
    h.frames(4);
    h.shot("dark-bite-notice");
    h.click_text("Make it a weapon");
    h.frames(4);
    assert!(h.find_text("Make it a weapon").is_none() && h.find_text("Claws/Bite").is_some(), "{:?}", h.on_screen());
    h.shot("dark-bite-weapon");
}

/// A real gun goes into a Custom cybergun like a commlink into its
/// implant: selecting the ware makes the catalog sell its guns.
#[test]
fn a_custom_cybergun_takes_a_real_gun() {
    custom_gun(ThemeKind::Dark);
}

#[test]
#[ignore = "pictures"]
fn shots_custom_cybergun_light() {
    custom_gun(ThemeKind::Light);
}

fn custom_gun(kind: ThemeKind) {
    let tag = if kind == ThemeKind::Dark { "dark" } else { "light" };
    let mut h = Harness::new(kind);
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.size = Vec2::new(1700.0, 900.0);
    crate::prefs::Catalog { left: false, always: true }.set(&h.ctx).unwrap();
    h.app.status = None;
    let d = h.app.views[i].doc_mut();
    for n in ["Custom Submachine Gun", "Submachine Gun"] {
        d.apply(ware(n)).unwrap();
    }
    h.app.views[i].ws_go(Section::Page(crate::view::Tab::Cyberware));
    h.frames(20);
    h.click_text("Submachine Gun");
    h.frames(20);
    h.shot(&format!("{tag}-cybergun-catalog"));
    assert!(h.find_text("Laser Sight").is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("Flametosser, Expanded Tank").is_none(), "not on this gun");
    h.click_text("Custom Submachine Gun");
    h.frames(20);
    h.shot(&format!("{tag}-custom-gun-catalog"));
    assert!(h.find_text("Ares Crusader II").is_none() && h.find_text("Colt Cobra TZ-120").is_some(), "{:?}", h.on_screen());
    let g = |h: &Harness, n: &str| h.app.views[i].ch().items("cyberwares", "cyberware").iter().find(|w| w.get("name") == n).unwrap().get("guid");
    let parent = g(&h, "Custom Submachine Gun");
    h.app.views[i].doc_mut().apply(Command::AddItem { tag: "weapon".into(), record: RecordRef { name: "Colt Cobra TZ-120".into(), ..Default::default() }, purchase: Purchase { free: true, qty: 1.0, parent: Some(parent), ..Default::default() } }).unwrap();
    h.frames(6);
    h.shot(&format!("{tag}-custom-gun-in"));
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["cyberware"], Some("cyberware")), "it has its gun");
    go_special(&mut h, Section::Play);
    h.frames(4);
    assert!(h.find_text("Colt Cobra TZ-120").is_some() && h.find_text("Cyber Submachine Gun").is_some(), "{:?}", h.on_screen());
}

/// The GM's switch in Finish creation: off, errors stop it; on, it asks
/// and finishes.
#[test]
fn creation_finishes_with_its_rules_ignored() {
    finish_anyway(ThemeKind::Dark);
}

#[test]
#[ignore = "pictures"]
fn shots_finish_anyway_light() {
    finish_anyway(ThemeKind::Light);
}

fn finish_anyway(kind: ThemeKind) {
    let tag = if kind == ThemeKind::Dark { "dark" } else { "light" };
    let mut h = Harness::new(kind);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.size = Vec2::new(1500.0, 1100.0);
    for n in ["Quenya", "Sindarin"] {
        h.app.views[i].doc_mut().apply(Command::AddKnowledgeSkill { name: n.into(), kind: "Language".into(), native: true }).unwrap();
    }
    h.app.views[i].ws_go(Section::Page(crate::view::Tab::Skills));
    h.frames(20);
    h.app.status = None;
    h.shot(&format!("{tag}-finish-off"));
    h.click_text("Finish creation");
    h.frames(4);
    assert!(h.find_text("Finish creation?").is_none(), "errors stop it");
    h.click_text(crate::workspace::icons::PROHIBIT);
    h.frames(6);
    h.shot(&format!("{tag}-finish-on"));
    h.click_text("Finish creation");
    h.frames(6);
    h.shot(&format!("{tag}-finish-ask"));
    h.click_text("Finish");
    h.frames(6);
    assert!(h.app.views[i].ch().created, "{:?}", h.on_screen());
}
