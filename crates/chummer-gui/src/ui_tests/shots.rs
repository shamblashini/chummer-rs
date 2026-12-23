//! `cargo test -p chummer-gui shots -- --ignored --nocapture`: PNGs of
//! every Workspace page for a few fixtures, Home and the tool windows,
//! in target/shots (or `$CHUMMER_SHOTS`). For looking at the UI while
//! working on it; it checks nothing. `CHUMMER_SHOT_FIXTURES` (comma
//! separated file names) and `CHUMMER_SHOT_LIGHT=1` choose what to draw.

use super::*;

fn slug(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect::<String>().split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots() {
    let light = std::env::var("CHUMMER_SHOT_LIGHT").is_ok_and(|v| v == "1");
    let kind = if light { ThemeKind::Light } else { ThemeKind::Dark };
    let tag = if light { "light" } else { "dark" };
    let mut h = Harness::new(kind);
    h.size = Vec2::new(std::env::var("CHUMMER_SHOT_W").ok().and_then(|v| v.parse().ok()).unwrap_or(1600.0), std::env::var("CHUMMER_SHOT_H").ok().and_then(|v| v.parse().ok()).unwrap_or(1000.0));
    let size = h.size;
    if std::env::var("CHUMMER_SHOT_ONLY").map_or(true, |o| o.contains("home")) {
        h.shot(&format!("{tag}-00-home"));
        h.app.home = Some(Home::MasterIndex);
        let engine = h.app.engine.clone();
        h.app.browser.show_record(&engine.store, 18, 3);
        h.shot(&format!("{tag}-01-master-index"));
        h.app.home = None;
    }
    let names = std::env::var("CHUMMER_SHOT_FIXTURES").unwrap_or_else(|_| "Munin_Career.chum5,Mittens Chargen.chum5".into());
    for name in names.split(',') {
        let i = h.open(&fixture(name.trim()));
        h.app.active = i;
        h.app.home = None;
        let who = slug(name.trim_end_matches(".chum5"));
        let only: Vec<String> = std::env::var("CHUMMER_SHOT_ONLY").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect();
        for (n, s) in pages(&h, i).into_iter().enumerate() {
            if !only.is_empty() && !only.iter().any(|o| slug(s.label()).contains(o.as_str())) {
                continue;
            }
            match s {
                Section::Page(_) | Section::Gear(_) | Section::Review => {
                    let id = h.app.views[i].ws_id();
                    h.app.ws.leave_special(id);
                    h.app.views[i].ws_go(s)
                }
                Section::Play | Section::History => go_special(&mut h, s),
                _ => continue,
            }
            h.size = size;
            h.frames(3);
            h.shot(&format!("{tag}-{who}-{n:02}-{}", slug(s.label())));
        }
    }
    if std::env::var_os("CHUMMER_SHOT_ONLY").is_some() {
        return;
    }
    // Tool windows over the last character.
    for (name, f) in [("dice", (|a: &mut App| a.show_dice = true) as fn(&mut App)), ("print", |a| a.show_print = true), ("initiative", |a| a.show_initiative = true)] {
        f(&mut h.app);
        h.frames(3);
        h.shot(&format!("{tag}-win-{name}"));
        h.reset_windows();
    }
    h.app.wizard = Some(crate::wizard::Wizard::new());
    h.frames(3);
    h.shot(&format!("{tag}-win-new-character"));
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_gm() {
    gm_shots(ThemeKind::Dark, "dark");
    gm_shots(ThemeKind::Light, "light");
}

fn gm_shots(kind: ThemeKind, tag: &str) {
    let (mut h, _) = gm_with_campaign(kind);
    h.size = Vec2::new(1600.0, 1000.0);
    h.app.home = Some(Home::Campaign);
    h.frames(5);
    h.shot(&format!("{tag}-gm-screen"));
    h.size = Vec2::new(1000.0, 700.0);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Table;
    h.frames(6);
    h.shot(&format!("{tag}-gm-table-narrow"));
    h.size = Vec2::new(1600.0, 1000.0);
    h.frames(6);
    h.shot(&format!("{tag}-gm-table"));
    // The chat with rolls of every kind, and the drawer's tabs.
    for cmd in ["/r 1d6 + 10", "/r 12d6 Pistols", "/r 8 t2 limit 3 Perception", "/r 4d6kh3", "hoi chummers"] {
        h.click_text("Message, or / for commands");
        h.type_text(cmd);
        h.key(egui::Key::Enter, egui::Modifiers::NONE);
        h.frames(2);
    }
    h.frames(3);
    h.shot(&format!("{tag}-gm-chat"));
    for (page, name) in [(crate::gm_screen::drawer::GmPage::Players, "players"), (crate::gm_screen::drawer::GmPage::Activity, "activity"), (crate::gm_screen::drawer::GmPage::Notes, "notes")] {
        h.app.gm.as_mut().unwrap().page = page;
        h.frames(3);
        h.shot(&format!("{tag}-gm-page-{name}"));
    }
    h.app.gm.as_mut().unwrap().page = Default::default();
    // A filter on and a search: the toolbar shows both.
    h.app.gm.as_mut().unwrap().drawer.filter = crate::gm_screen::drawer::Filter::Players;
    h.app.gm.as_mut().unwrap().drawer.search = "mun".into();
    h.frames(10);
    h.shot(&format!("{tag}-gm-drawer-filtered"));
    h.app.gm.as_mut().unwrap().drawer.filter = Default::default();
    h.app.gm.as_mut().unwrap().drawer.search.clear();
    h.app.gm.as_mut().unwrap().put_form = Some(None);
    h.frames(3);
    h.shot(&format!("{tag}-gm-put-online"));
    h.app.gm.as_mut().unwrap().put_form = None;
    // The PACKS kit picker: the list, then a kit picked (the list folds).
    h.app.gm.as_mut().unwrap().kit = Some(crate::campaign_ui::KitForm::new(&h.app.engine));
    h.frames(30);
    h.shot(&format!("{tag}-gm-kit-list"));
    h.app.gm.as_mut().unwrap().kit.as_mut().unwrap().pick_first();
    h.frames(30);
    h.shot(&format!("{tag}-gm-kit-picked"));
    h.app.gm.as_mut().unwrap().kit = None;
    // Every Campaign section of the sidebar.
    let labels: Vec<String> = h.texts.iter().map(|(t, _)| t.clone()).collect();
    let _ = labels;
}

/// The roster: players, two groups and ungrouped, the row's menu, its
/// submenus and a drag onto a group.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_roster() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = roster_harness(kind);
        h.shot(&format!("{tag}-roster"));
        let row = leftmost(&h, "Lieutenant").center();
        let button = |button, pressed| Event::PointerButton { pos: row, button, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(row)]);
        h.frame(vec![button(PointerButton::Secondary, true)]);
        h.frame(vec![button(PointerButton::Secondary, false)]);
        h.frames(2);
        for (item, name) in [("Move to group", "group"), ("Played by", "played")] {
            let at = h.find_where(|t| t.contains(item)).unwrap().center();
            h.click_at(at);
            h.frames(3);
            h.shot(&format!("{tag}-roster-menu-{name}"));
        }
        h.key(Key::Escape, Modifiers::NONE);
        h.click_at(egui::pos2(700.0, 500.0));
        h.frames(3);
        // Dragged onto another group.
        let from = leftmost(&h, "Lieutenant").center();
        let to = h.find_where(|t| t == "DOCKERS").unwrap().center();
        h.frame(vec![Event::PointerMoved(from)]);
        h.frame(vec![Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }]);
        for k in 1..=8 {
            h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
        }
        h.frames(2);
        h.shot(&format!("{tag}-roster-drag"));
    }
}

/// The chat's commands: the blocks at each stage, what may go there, an
/// error, the help window, the cards; wide and narrow.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_commands() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = roster_harness(kind);
        let id = h.app.gm.as_ref().unwrap().campaign.members[0].id;
        h.app.gm.as_mut().unwrap().select_member(id);
        h.frames(2);
        for (name, text) in [
            ("start", "/"),
            ("roll-what", "/r "),
            ("roll-typing", "/r pis"),
            ("roll-ready", "/r Pistols "),
            ("roll-full", "/r Pistols +2 t3 l6 @Ganger \"in the dark\""),
            ("roll-who", "/r Pistols @"),
            ("roll-error", "/r Pistls t2 "),
            ("roll-pool", "/r 12 "),
            ("roll-dice", "/r 2d6 + 3"),
            ("roll-soak", "/r soak 8P -4"),
            ("roll-everyone", "/r Perception @Ganger @Lieutenant @Hellhound"),
            ("ask", "/ask @Ganger Perception t2"),
            ("ask-who", "/ask "),
            ("me", "/me looks around"),
        ] {
            h.click_text("Message, or / for commands");
            h.type_text(text);
            h.frames(3);
            h.shot(&format!("{tag}-command-{name}"));
            if name == "roll-error" {
                h.key(Key::Enter, Modifiers::NONE);
                h.frames(3);
                h.shot(&format!("{tag}-command-roll-refused"));
            }
            h.key(Key::A, Modifiers::COMMAND);
            h.key(Key::Backspace, Modifiers::NONE);
            h.frames(2);
        }
        for text in ["/r Pistols +2 t3", "/r 14 Sneaking past the guards", "/r soak 14P -4", "/r 2d6 + 3", "/r initiative @Ganger"] {
            h.type_text(text);
            h.key(Key::Enter, Modifiers::NONE);
            h.frames(90);
        }
        h.shot(&format!("{tag}-command-cards"));
        h.type_text("/help");
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(4);
        h.shot(&format!("{tag}-command-help"));
        h.key(Key::Escape, Modifiers::NONE);
        // The dice window beside it: its own field.
        h.app.show_dice = true;
        h.frames(4);
        h.shot(&format!("{tag}-command-dice-window"));
        let field = h.texts.iter().filter(|(t, _)| t == "Message, or / for commands").map(|(_, r)| *r).max_by(|a, b| a.left().total_cmp(&b.left())).expect("the window's field");
        h.click_at(field.center());
        h.type_text("/r 12 t3 ");
        h.frames(3);
        h.shot(&format!("{tag}-command-dice-window-strip"));
        h.key(Key::A, Modifiers::COMMAND);
        h.key(Key::Backspace, Modifiers::NONE);
        h.app.show_dice = false;
        {
            let App { gm, views, .. } = &mut h.app;
            for g in [chummer_core::campaign::RosterGroup::Players, chummer_core::campaign::RosterGroup::Named("Night Crew".into())] {
                gm.as_mut().unwrap().add_group_to_encounter(&g, views);
            }
        }
        h.click_text("Message, or / for commands");
        for text in ["/r initiative @everyone", "/r 2d6 @everyone"] {
            h.type_text(text);
            h.key(Key::Enter, Modifiers::NONE);
            h.frames(60);
        }
        h.shot(&format!("{tag}-command-encounter"));
        h.app.show_initiative = true;
        h.frames(4);
        h.shot(&format!("{tag}-command-initiative-window"));
    }
}

/// The command blocks where a player is there to be written to (/w, /gm),
/// in a player's own chat and on a character of this computer.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_commands_players() {
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let strips = |h: &mut Harness, tag: &str, list: &[(&str, &str)]| {
        for (name, text) in list {
            h.click_text("Message, or / for commands");
            h.type_text(text);
            h.frames(3);
            h.shot(&format!("{tag}-command-{name}"));
            h.key(Key::A, Modifiers::COMMAND);
            h.key(Key::Backspace, Modifiers::NONE);
            h.frames(2);
        }
    };
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.ws.chat_folded = Some(false);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        super::go_special(&mut h, Section::Play);
        h.size = Vec2::new(1600.0, 1000.0);
        h.frames(6);
        strips(&mut h, tag, &[("play-start", "/"), ("play-roll", "/r pis"), ("play-ready", "/r Pistols +2 t3 "), ("play-initiative", "/r initiative")]);
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        let (_file, _server) = online_campaign(&mut h);
        let m = h.app.gm.as_ref().unwrap().campaign.members[0].id;
        let c = crate::gm_screen::online::character_id(m);
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
        let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
        let anna = {
            let _g = rt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
        };
        assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        frames_until(&mut h, "Anna in the membership", |_| gm.try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.members.iter().any(|x| x.name == "Anna"))));
        frames_until(&mut h, "Anna's character", |_| anna.try_replica().is_some_and(|r| r.character(&c).is_some()));
        strips(&mut h, tag, &[("w-start", "/w "), ("w-typing", "/w An"), ("w-text", "/w @Anna meet me at the docks"), ("gm-start", "/gm "), ("gm-roll", "/gm Perception @"), ("ask-player", "/ask @")]);
        let mut hp = Harness::new(kind);
        hp.size = Vec2::new(1600.0, 1000.0);
        hp.app.ws.chat_folded = Some(false);
        hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
        hp.app.open_player(0, c.clone());
        let ws_id = hp.app.views.last().expect("her tab").ws_id();
        hp.app.ws_go(crate::workspace::DocKey::Character(ws_id), Section::Play);
        frames_until(&mut hp, "her chat", |hp| hp.find_text("Message, or / for commands").is_some());
        hp.app.home = Some(Home::Joined(hp.app.online.joined.first().map(|c| crate::workspace::space_key(&c.key)).unwrap()));
        hp.frames(6);
        hp.shot(&format!("{tag}-player-campaign"));
        hp.app.ws_go(crate::workspace::DocKey::Character(ws_id), Section::Play);
        hp.frames(4);
        strips(&mut hp, tag, &[("player-start", "/"), ("player-roll", "/r Pistols t2 "), ("player-w", "/w "), ("player-gm", "/gm Pistols ")]);
        hp.app.online.joined.clear();
        anna.close();
        assert!(h.app.close_campaign(true));
    }
}

/// The Play page as it narrows, a character with vehicles.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_play_widths() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for (name, file) in [("rigger", "Serpent.chum5"), ("munin", "Munin_Career.chum5")] {
            let mut h = Harness::new(kind);
            let i = h.open(&fixture(file));
            h.app.active = i;
            h.app.home = None;
            super::go_special(&mut h, Section::Play);
            for w in [853.0, 1000.0, 1280.0, 1600.0] {
                h.size = Vec2::new(w, 1500.0);
                h.app.status = None;
                h.frames(8);
                h.shot(&format!("{tag}-play-{name}-{w}"));
            }
        }
    }
}

/// The GM screen with players, two groups and one in none.
pub(super) fn roster_harness(kind: ThemeKind) -> Harness {
    let (mut h, members) = gm_with_campaign(kind);
    h.size = Vec2::new(1600.0, 1000.0);
    h.app.home = Some(Home::Campaign);
    let gm = h.app.gm.as_mut().unwrap();
    let ch = gm.campaign.member(members[2].0).unwrap().load_character(None).unwrap();
    use chummer_core::campaign::MemberKind;
    for (name, group, kind) in [("Ganger", "Night Crew", MemberKind::Enemy), ("Lieutenant", "Night Crew", MemberKind::Npc), ("Crane boss", "Dockers", MemberKind::Npc), ("Hellhound", "", MemberKind::Critter)] {
        let mut ch = ch.clone();
        ch.set_field("alias", name);
        let id = gm.add_numbered(kind, ch, &h.app.engine, &mut h.app.views, &mut h.app.status);
        gm.campaign.member_mut(id).unwrap().group = group.into();
    }
    h.frames(6);
    h
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1600.0, 1000.0);
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Gear(2));
    h.frames(4);
    h.shot("dark-catalog-folded");
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 2), "weapon");
    h.frames(4);
    h.shot("dark-catalog-open");
    h.click_where("the Filters button", |t| t.starts_with("Filters"));
    h.frames(4);
    h.shot("dark-catalog-filters");
    // Key tiles with long values (a grenade's damage) and a long name
    // in the table.
    egui::Popup::close_all(&h.ctx);
    super::catalog_search(&mut h, i, "Grenade: Flash-Bang, Aerodynamic");
    h.frames(6);
    h.shot("dark-catalog-card-tiles");
    // The purchase card under a selected record.
    egui::Popup::close_all(&h.ctx);
    h.app.views[i].ws_go(Section::Gear(0));
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 0), "gear");
    h.frames(4);
    super::catalog_search(&mut h, i, "Stealth Autosoft");
    h.frames(6);
    h.shot("dark-catalog-card-choice");
    super::catalog_search(&mut h, i, "Fake SIN");
    h.frames(6);
    h.shot("dark-catalog-card-rating");
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.app.views[i].ws_open_catalog((Tab::Cyberware, 0), "cyberware");
    h.frames(4);
    super::catalog_search(&mut h, i, "Wired Reflexes");
    h.frames(6);
    h.shot("dark-catalog-card-grade");
    // Stacked, in a small window: Add must still be in view.
    h.size = Vec2::new(1000.0, 800.0);
    h.app.views[i].ws_go(Section::Gear(0));
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 0), "gear");
    h.frames(4);
    super::catalog_search(&mut h, i, "Stealth Autosoft");
    h.frames(6);
    h.shot("dark-catalog-card-narrow");
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_filters() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        for (section, page, what, w) in [
            (Section::Gear(0), (Tab::StreetGear, 0), "gear", 1600.0),
            (Section::Gear(0), (Tab::StreetGear, 0), "gear-narrow", 700.0),
            (Section::Page(Tab::Cyberware), (Tab::Cyberware, 0), "cyberware", 1600.0),
            (Section::Page(Tab::Vehicles), (Tab::Vehicles, 0), "vehicle", 1600.0),
        ] {
            h.size = Vec2::new(w, 1000.0);
            egui::Popup::close_all(&h.ctx);
            h.app.views[i].ws_go(section);
            let kind = if what.starts_with("gear") { "gear" } else { what };
            h.app.views[i].ws_open_catalog(page, kind);
            h.frames(4);
            h.shot(&format!("{tag}-filters-{what}"));
            h.click_where("the Filters button", |t| t.starts_with("Filters"));
            h.frames(4);
            h.shot(&format!("{tag}-filters-{what}-more"));
        }
        // Creation: the availability limit, behind the Fits switch.
        egui::Popup::close_all(&h.ctx);
        h.size = Vec2::new(1600.0, 1000.0);
        let j = h.open(&fixture("Munin.chum5"));
        h.app.active = j;
        h.app.views[j].ws_go(Section::Gear(0));
        h.app.views[j].ws_open_catalog((Tab::StreetGear, 0), "gear");
        h.frames(4);
        h.shot(&format!("{tag}-filters-creation"));
    }
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_rigging() {
    rigging_shots(ThemeKind::Dark, "dark");
    rigging_shots(ThemeKind::Light, "light");
}

fn rigging_shots(kind: ThemeKind, tag: &str) {
    let mut h = Harness::new(kind);
    h.size = Vec2::new(1600.0, 1400.0);
    let i = h.open(&fixture("Serpent.chum5"));
    h.app.active = i;
    h.app.home = None;
    super::go_special(&mut h, Section::Play);
    h.size = Vec2::new(1600.0, 1400.0);
    h.frames(6);
    h.shot(&format!("{tag}-play-rigging"));
    // A vehicle's item panel: its pilot skill, a guess until picked.
    h.size = Vec2::new(1600.0, 1000.0);
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(4);
    let row = inventory_row(&h, "Saeder-Krupp LT-21 (Delivery Van)").center();
    h.click_at(row);
    h.click_at(row);
    h.frames(4);
    h.shot(&format!("{tag}-vehicle-pilot-skill"));
    h.click_text("Pilot Ground Craft");
    h.frames(3);
    h.click_text("Pilot Watercraft");
    h.frames(3);
    h.shot(&format!("{tag}-vehicle-pilot-skill-picked"));
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_buy_ammo() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1600.0, 1000.0);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Gear(2));
    h.frames(2);
    buy_item(&mut h, i, "weapon", "Ares Predator V", None, None);
    h.frames(2);
    // A double click opens its details.
    let row = inventory_row(&h, "Ares Predator V").center();
    h.click_at(row);
    h.click_at(row);
    h.frames(4);
    h.shot("dark-weapon-ammo");
    h.click_text(&h.app.lang.tr("Buy ammunition…"));
    h.frames(6);
    h.shot("dark-weapon-buy-ammo");
    // The weapon category is preset on what is picked.
    super::catalog_search(&mut h, i, "Regular Ammo");
    h.frames(6);
    h.shot("dark-weapon-buy-ammo-card");
    // Career: the play section has it too.
    let j = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = j;
    h.app.views[j].ws_go(Section::Gear(2));
    h.frames(4);
    let row = inventory_row(&h, "Defiance EX Shocker").center();
    h.click_at(row);
    h.click_at(row);
    h.frames(4);
    h.shot("dark-weapon-ammo-career");
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_table_scrolled_under_header() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1400.0, 700.0);
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(4);
    // Scroll the inventory by part of a row.
    let at = inventory_row(&h, "Agent").center();
    h.frame(vec![Event::PointerMoved(at)]);
    h.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -40.0), modifiers: Modifiers::NONE }]);
    h.frames(6);
    h.shot("dark-table-scrolled");
}

/// The catalog's comparison for several kinds: two vehicle mods, then a
/// vehicle with them (mixed kinds), three weapons, ware.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_compare() {
    for (kind, tag, w) in [(ThemeKind::Dark, "dark", 1600.0), (ThemeKind::Light, "light", 1000.0)] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(w, 1000.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        let keep = |h: &mut Harness, search: &str| {
            super::catalog_search(h, i, search);
            h.frames(6);
            h.click_text(crate::workspace::icons::SCALES);
            h.frames(4);
        };
        h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
        h.app.views[i].ws_open_catalog((Tab::Vehicles, 0), "mod");
        h.frames(30);
        keep(&mut h, "Rigger Interface");
        keep(&mut h, "Manual Operation");
        h.shot(&format!("{tag}-compare-mods"));
        let vehicle = h.app.lang.tr("Vehicle");
        h.click_text(&vehicle);
        h.frames(4);
        keep(&mut h, "Ford Americar");
        h.shot(&format!("{tag}-compare-mixed"));
        h.app.views[i].ws_go(Section::Gear(2));
        h.app.views[i].ws_open_catalog((Tab::StreetGear, 2), "weapon");
        h.frames(30);
        for w in ["Ares Predator V", "Colt America L36", "Ares Alpha"] {
            keep(&mut h, w);
        }
        h.shot(&format!("{tag}-compare-weapons"));
        h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
        h.app.views[i].ws_open_catalog((Tab::Cyberware, 0), "cyberware");
        h.frames(30);
        keep(&mut h, "Wired Reflexes");
        keep(&mut h, "Cybereyes Basic System");
        h.shot(&format!("{tag}-compare-ware"));
        h.app.views[i].ws_go(Section::Gear(1));
        h.app.views[i].ws_open_catalog((Tab::StreetGear, 1), "armor");
        h.frames(30);
        keep(&mut h, "Armor Jacket");
        keep(&mut h, "Lined Coat");
        keep(&mut h, "Ballistic Shield");
        h.shot(&format!("{tag}-compare-armor"));
    }
}

/// The room an item takes in what it goes into, on the catalog's card
/// (a mod in a car, an armor mod in a jacket), and a van's mod slots in
/// its details.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_room() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1600.0, 1000.0);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    super::buy_item(&mut h, i, "vehicle", "Ford Americar (Sedan)", None, None);
    h.frames(2);
    let row = super::inventory_row(&h, "Ford Americar (Sedan)");
    h.click_at(row.center());
    h.frames(4);
    h.app.views[i].ws_open_catalog_here((Tab::Vehicles, 0), "mod");
    h.frames(30);
    super::catalog_search(&mut h, i, "Rigger Interface");
    h.frames(6);
    h.shot("dark-room-mod");
    h.app.views[i].ws_go(Section::Gear(1));
    h.frames(2);
    super::buy_item(&mut h, i, "armor", "Armor Jacket", None, None);
    h.frames(2);
    let row = super::inventory_row(&h, "Armor Jacket");
    h.click_at(row.center());
    h.frames(4);
    h.app.views[i].ws_open_catalog_here((Tab::StreetGear, 1), "armormod");
    h.frames(30);
    super::catalog_search(&mut h, i, "Fire Resistance");
    h.frames(6);
    h.shot("dark-room-armormod");
    let j = h.open(&fixture("Serpent.chum5"));
    h.app.active = j;
    h.app.views[j].ws_go(Section::Page(Tab::Vehicles));
    h.frames(4);
    let row = super::inventory_row(&h, "Saeder-Krupp LT-21 (Delivery Van)");
    h.click_at(row.center());
    h.frames(6);
    h.shot("dark-room-van");
}

/// Narrow item pages: the values the table folds away show as tiles in
/// the details (a van's stats); a vehicle's weapons and a weapon's
/// accessories with their values beside the name.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_folded() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1000.0, 1000.0);
    let i = h.open(&fixture("Serpent.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(4);
    let row = super::inventory_row(&h, "Saeder-Krupp LT-21 (Delivery Van)");
    h.click_at(row.center());
    h.frames(6);
    h.shot("dark-folded-van");
    h.size = Vec2::new(1600.0, 1000.0);
    let j = h.open(&fixture("Barrett.chum5"));
    h.app.active = j;
    h.app.views[j].ws_go(Section::Gear(2));
    h.frames(6);
    h.shot("dark-folded-weapons");
    h.app.active = i;
    h.size = Vec2::new(1600.0, 3200.0);
    h.frames(6);
    h.shot("dark-folded-vehicle-weapons");
}

/// A Black Market Pipeline (weapons): the catalog card's Add carries the
/// discount switch, and the cost reads −10%.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_black_market() {
    use chummer_core::command::{Command, RecordRef};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1600.0, 1000.0);
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = i;
    h.app.home = None;
    let q = Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: "Black Market Pipeline".into() }, purchase: chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, answer: Some("Weapons".into()), free: true, ..Default::default() } };
    h.app.views[i].doc_mut().apply(q).expect("the quality");
    h.app.views[i].ws_go(Section::Gear(2));
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 2), "weapon");
    h.frames(30);
    super::catalog_search(&mut h, i, "Ares Predator V");
    h.frames(6);
    h.shot("dark-black-market");
}

/// The settings editor: General with the creation budget, Options and
/// Karma costs by section, a changed option marked.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_settings() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1400.0, 950.0);
        let name = super::unique_preset("shots");
        let dir = h.app.engine.settings_dir().unwrap();
        let standard = h.app.engine.settings().find("Standard").unwrap().clone();
        let path = chummer_core::settings::duplicate(&standard, &name, &dir).unwrap();
        h.app.engine.reload_settings().unwrap();
        let key = path.file_name().unwrap().to_string_lossy().into_owned();
        h.app.settings_editor.current = Some(key);
        h.app.open_settings(crate::settings_page::Part::HouseRules);
        h.frames(12);
        h.shot(&format!("{tag}-settings-general"));
        h.click_text("Options");
        h.frames(2);
        h.click_text("Allow initiation in creation");
        h.frames(1);
        h.shot(&format!("{tag}-settings-options-top"));
        h.click_text("Gear & availability");
        h.frames(40);
        h.click_text("Restricted items cost more");
        h.frames(3);
        h.shot(&format!("{tag}-settings-options"));
        h.click_text("Karma costs");
        h.frames(2);
        h.click_text("Foci (× force)");
        h.frames(40);
        h.shot(&format!("{tag}-settings-karma"));
        let _ = std::fs::remove_file(&path);
    }
}

/// The Settings page, each part, both themes, wide and narrow; and a
/// character page without its title row (its buttons in the budget
/// strip), with the character's ⋯ menu open.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_settings_page() {
    use crate::settings_page::Part;
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for w in [1500.0, 1000.0] {
            let mut h = Harness::new(kind);
            h.size = Vec2::new(w, 900.0);
            let i = h.open(&fixture("Munin_Career.chum5"));
            h.app.active = i;
            h.app.home = None;
            h.frames(4);
            if w > 1200.0 {
                h.shot(&format!("{tag}-page-character"));
                h.click_text(crate::workspace::icons::DOTS_THREE_VERTICAL);
                h.frames(3);
                h.shot(&format!("{tag}-page-character-menu"));
                egui::Popup::close_all(&h.ctx);
            }
            for p in Part::ALL {
                h.app.open_settings(p);
                h.frames(20);
                h.shot(&format!("{tag}-{}-settings-{}", w as u32, format!("{p:?}").to_lowercase()));
                // A built-in preset's options: values as text.
                if p == Part::HouseRules && w > 1200.0 {
                    h.click_text("Options");
                    h.frames(4);
                    h.shot(&format!("{tag}-settings-readonly-options"));
                    h.click_text("Books");
                    h.frames(4);
                    h.shot(&format!("{tag}-settings-readonly-books"));
                    h.click_text("General");
                    h.frames(2);
                }
            }
        }
    }
}

/// Armor encumbrance on the attribute table: Agility and Reaction in the
/// warning colour with a weight mark.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_encumbrance() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Gear(1));
    h.frames(2);
    for _ in 0..2 {
        super::buy_item(&mut h, i, "armor", "Ballistic Shield", None, None);
    }
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.frames(6);
    h.shot("dark-encumbrance");
}

/// "Rules ignored": the chip in the character's header, its hover.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_rules_ignored() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1400.0, 800.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].doc_mut().set(chummer_core::command::Command::SetIgnoreRules { on: true });
        h.frames(4);
        let chip = h.find_where(|t| t.contains("Rules ignored")).expect("the chip");
        h.frame(vec![egui::Event::PointerMoved(chip.center())]);
        h.frames(30);
        h.shot(&format!("{tag}-rules-ignored"));
        assert!(h.app.views[i].ch().flag("ignorerules"));
        h.app.views[i].doc_mut().set(chummer_core::command::Command::SetIgnoreRules { on: false });
        h.frames(2);
        assert!(h.find_where(|t| t.contains("Rules ignored")).is_none());
        // One undo step brings it back.
        h.key(Key::Z, Modifiers::COMMAND);
        h.frames(2);
        assert!(h.app.views[i].ch().flag("ignorerules"), "undone");
        assert!(h.find_where(|t| t.contains("Rules ignored")).is_some());
    }
}

/// The priority grid: in the new-character wizard (Standard, then
/// Sum-to-Ten with its sum), and on a priority character's build page.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_priority_grid() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1400.0, 1000.0);
        h.app.home = None;
        let engine = h.app.engine.clone();
        h.app.wizard = Some(crate::wizard::Wizard::with_preset(&engine, chummer_core::settings::STANDARD_ID, None, false));
        h.frames(6);
        h.shot(&format!("{tag}-priority-wizard"));
        // A click: Resources at A (Attributes gives its A away, takes C).
        h.click_where("450,000¥", |t| t == "450,000¥");
        h.frames(2);
        h.shot(&format!("{tag}-priority-wizard-moving"));
        h.frames(30);
        h.shot(&format!("{tag}-priority-wizard-swapped"));
        let sum = engine.settings().presets.iter().find(|p| p.name() == "Sum-to-Ten").map(|p| p.key()).unwrap();
        h.app.wizard = Some(crate::wizard::Wizard::with_preset(&engine, &sum, None, false));
        h.frames(6);
        h.shot(&format!("{tag}-priority-wizard-sum-to-ten"));
        h.app.wizard = None;
        let i = h.open(&fixture("Miko.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Common));
        h.frames(6);
        h.shot(&format!("{tag}-priority-build-page"));
        h.close_all();
        // Street Scum: its priorities have no A (shown, not taken).
        let scum = engine.settings().presets.iter().find(|p| p.name() == "Street Scum (BCDEE)").map(|p| p.key()).unwrap();
        h.app.wizard = Some(crate::wizard::Wizard::with_preset(&engine, &scum, None, false));
        h.frames(6);
        let before = h.app.wizard.as_ref().unwrap().priorities();
        h.click_where("24 points", |t| t == "24 points");
        h.frames(30);
        assert_eq!(h.app.wizard.as_ref().unwrap().priorities(), before, "no A in Street Scum");
        h.shot(&format!("{tag}-priority-wizard-street-scum"));
        h.app.wizard = None;
        // Sum-to-Ten in creation, 1000 wide: a click that breaks the sum
        // is a draft until it adds up; back to the character's letters.
        h.size = Vec2::new(1000.0, 900.0);
        let i = h.open(&fixture("Barrett.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Common));
        h.frames(6);
        h.shot(&format!("{tag}-priority-build-page-1000"));
        let saved = h.app.views[i].doc().field("priorityresources");
        h.click_where("140,000¥", |t| t == "140,000¥");
        h.frames(30);
        h.shot(&format!("{tag}-priority-build-page-draft"));
        assert_eq!(h.app.views[i].doc().field("priorityresources"), saved, "a draft changes nothing yet");
        h.click_text("Back to the character's priorities");
        h.frames(30);
        assert!(h.find_text("Back to the character's priorities").is_none());
        h.close_all();
        h.size = Vec2::new(1400.0, 1000.0);
    }
}

/// Every item page in both themes at 1000 and 1500 wide, with the
/// catalog closed, open, and open with a record picked.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_item_pages() {
    let pages: [(&str, Section, (Tab, usize), &str); 7] = [
        ("gear", Section::Gear(0), (Tab::StreetGear, 0), "gear"),
        ("armor", Section::Gear(1), (Tab::StreetGear, 1), "armor"),
        ("weapons", Section::Gear(2), (Tab::StreetGear, 2), "weapon"),
        ("drugs", Section::Gear(3), (Tab::StreetGear, 3), ""),
        ("lifestyles", Section::Gear(4), (Tab::StreetGear, 4), "lifestyle"),
        ("cyberware", Section::Page(Tab::Cyberware), (Tab::Cyberware, 0), "cyberware"),
        ("vehicles", Section::Page(Tab::Vehicles), (Tab::Vehicles, 0), "vehicle"),
    ];
    let only = std::env::var("ITEM_PAGES").ok();
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for w in [1000.0, 1500.0] {
            let mut h = Harness::new(kind);
            h.size = Vec2::new(w, 900.0);
            let i = h.open(&fixture("Munin.chum5"));
            h.app.active = i;
            h.app.home = None;
            for (name, sec, page, k) in &pages {
                if only.as_deref().is_some_and(|o| !o.split(',').any(|x| x == *name)) {
                    continue;
                }
                h.app.views[i].ws_go(*sec);
                h.frames(4);
                h.shot(&format!("{tag}-items-{name}-{w}-closed"));
                if k.is_empty() {
                    continue;
                }
                // The inventory's title: where it is, catalog closed.
                let titles = ["Installed", "Your gear", "Armor", "Weapons", "Lifestyles", "Vehicles & Drones", "Vehicles"];
                let title = |h: &Harness| h.texts.iter().find(|(t, r)| r.left() > 210.0 && titles.contains(&t.as_str())).map(|(t, r)| (t.clone(), r.min));
                let before = title(&h);
                h.app.views[i].ws_open_catalog(*page, k);
                h.frames(20);
                h.shot(&format!("{tag}-items-{name}-{w}-open"));
                assert!(before.is_some(), "{name}: the inventory's title");
                assert_eq!(title(&h), before, "{name} at {w}: the inventory stays put");
                // A record picked: its purchase card, the bar's before → after.
                let pick = match *name {
                    "cyberware" => Some("Wired Reflexes"),
                    "gear" => Some("Fake SIN"),
                    _ => None,
                };
                if let Some(q) = pick {
                    super::catalog_search(&mut h, i, q);
                    h.frames(8);
                    h.shot(&format!("{tag}-items-{name}-{w}-picked"));
                    assert_eq!(title(&h), before, "{name} at {w}: a picked record moves nothing");
                }
                // A lifestyle selected: its editor in the details.
                if *name == "lifestyles" {
                    h.click_where("the lifestyle row", |t| t == "Coalfield Bellevue apartment");
                    h.frames(6);
                    h.shot(&format!("{tag}-items-{name}-{w}-selected"));
                }
                h.app.views[i].ws_gear_close_catalog();
                h.frames(20);
            }
        }
    }
}

/// The page's hint in the budget strip: guided (the step's chip, its
/// popup) and not (the page's issue count).
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_hint_chip() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1400.0, 800.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Skills));
        h.frames(4);
        h.shot(&format!("{tag}-hint-chip"));
        let chip = h.find_where(|t| t.contains("to fix here")).expect("the chip");
        h.click_at(chip.center());
        h.frames(4);
        h.shot(&format!("{tag}-hint-chip-open"));
        egui::Popup::close_all(&h.ctx);
        h.app.views[i].set_guided(true);
        h.frames(4);
        h.shot(&format!("{tag}-hint-chip-guided"));
    }
}

/// The README's inventory pictures: the catalog adding into the selected
/// glasses (both themes), a drag onto them, the table in career with a
/// row's ⋯ menu, and Weapons.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_readme_inventory() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1300.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Gear(0));
        h.frames(3);
        super::click_catalog_strip(&mut h);
        h.frames(30);
        h.click_at(super::inventory_row(&h, "Glasses").center());
        h.frames(6);
        h.shot(&format!("{tag}-readme-inventory-target"));
        if tag == "dark" {
            // Dragging a record onto the glasses: stopped over them.
            let from = h.texts.iter().filter(|(_, r)| r.left() > 900.0 && r.top() > 300.0).map(|(_, r)| *r).next().expect("a catalog row");
            let to = super::inventory_row(&h, "Glasses").center();
            let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
            h.frame(vec![egui::Event::PointerMoved(from.center())]);
            h.frame(vec![button(from.center(), true)]);
            for k in 1..=8 {
                let t = k as f32 / 8.0;
                h.frame(vec![egui::Event::PointerMoved(from.center() + (to - from.center()) * t)]);
            }
            h.frames(2);
            h.shot("dark-readme-inventory-drag");
            h.frame(vec![egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
            h.frame(vec![button(to, false)]);
            h.frames(2);
        }
    }
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1600.0, 1300.0);
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(3);
    h.click_at(super::inventory_row(&h, "Glasses").center());
    h.frames(4);
    h.shot("dark-readme-inventory-table");
    let row = super::inventory_row(&h, "Glasses");
    h.frame(vec![egui::Event::PointerMoved(row.center())]);
    h.frame(vec![egui::Event::PointerButton { pos: row.center(), button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
    h.frame(vec![egui::Event::PointerButton { pos: row.center(), button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
    h.frames(3);
    h.shot("dark-readme-inventory-menu");
    egui::Popup::close_all(&h.ctx);
    h.app.views[i].ws_go(Section::Gear(2));
    h.frames(4);
    h.shot("dark-readme-inventory-weapons");
}

/// Qualities from the catalog: the drawer beside Attributes & Qualities,
/// a record picked (its card, the budget strip's karma after).
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_qualities() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for w in [1000.0, 1500.0] {
            let mut h = Harness::new(kind);
            h.size = Vec2::new(w, 900.0);
            let i = h.open(&fixture("Munin.chum5"));
            h.app.active = i;
            h.app.home = None;
            h.app.views[i].ws_go(Section::Page(Tab::Common));
            h.frames(3);
            h.app.views[i].ws_open_catalog((Tab::Common, 0), "quality");
            h.frames(30);
            h.shot(&format!("{tag}-qualities-{w}-open"));
            super::catalog_search(&mut h, i, "Toughness");
            h.frames(8);
            h.shot(&format!("{tag}-qualities-{w}-picked"));
            super::catalog_search(&mut h, i, "Allergy");
            h.frames(8);
            h.shot(&format!("{tag}-qualities-{w}-choice"));
        }
    }
}

/// A page's catalog for a kind (beside the page): opened, then each of
/// `picks` searched and picked; both themes, 1000 and 1500 wide.
fn catalog_page_shots(name: &str, file: &str, tab: Tab, kind: &str, picks: &[&str]) {
    catalog_page_shots_of(name, &fixture(file), tab, kind, picks);
}

fn catalog_page_shots_of(name: &str, file: &std::path::Path, tab: Tab, kind: &str, picks: &[&str]) {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for w in [1000.0, 1500.0] {
            let mut h = Harness::new(theme);
            h.size = Vec2::new(w, 900.0);
            let i = h.open(file);
            h.app.active = i;
            h.app.home = None;
            h.app.views[i].ws_go(Section::Page(tab));
            h.frames(3);
            h.app.views[i].ws_open_catalog((tab, 0), kind);
            h.frames(30);
            h.shot(&format!("{tag}-{name}-{w}-open"));
            for (k, p) in picks.iter().enumerate() {
                super::catalog_search(&mut h, i, p);
                h.frames(8);
                h.shot(&format!("{tag}-{name}-{w}-pick{k}"));
            }
        }
    }
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_powers() {
    catalog_page_shots("powers", "Harmony.chum5", Tab::Adept, "power", &["Improved Reflexes", "Killing Hands"]);
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_complex_forms() {
    catalog_page_shots("complexforms", "SCSi.chum5", Tab::Technomancer, "complexform", &["Puppeteer", "Resonance Spike"]);
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_spells() {
    catalog_page_shots("spells", "Harmony.chum5", Tab::Magician, "spell", &["Stunbolt", "Detect Life"]);
}

/// The summon card (Spells & Spirits) and the compile card (sprites).
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_summon_card() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for (file, tab, name) in [("Miko.chum5", Tab::Magician, "summon"), ("SCSi.chum5", Tab::Technomancer, "compile")] {
            let mut h = Harness::new(theme);
            h.size = Vec2::new(1400.0, 1300.0);
            let i = h.open(&fixture(file));
            h.app.active = i;
            h.app.home = None;
            h.app.views[i].ws_go(Section::Page(tab));
            h.frames(4);
            h.shot(&format!("{tag}-{name}-card"));
        }
    }
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_ai_programs() {
    catalog_page_shots_of("aiprograms", &super::ai_fixture("Munin.chum5"), Tab::AdvancedPrograms, "aiprogram", &["Browse", "Exploit"]);
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_martial_arts() {
    catalog_page_shots("martialarts", "Munin.chum5", Tab::MartialArts, "martialart", &["Krav Maga", "Capoeira"]);
}

#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_catalog_critter_powers() {
    catalog_page_shots("critterpowers", "Mittens Chargen.chum5", Tab::Critter, "critterpower", &["Natural Weapon", "Fear"]);
}

/// The attribute radar: a troll and an elf, creation and career, both
/// themes, 1000 and 1500 wide; mid-drag; a purchase previewed.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_radar() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        for (file, who) in [("Gentle Earthquake.chum5", "troll"), ("Munin.chum5", "elf"), ("Munin_Career.chum5", "elf-career")] {
            for w in [1000.0, 1500.0] {
                let mut h = Harness::new(theme);
                h.size = Vec2::new(w, 1000.0);
                let i = h.open(&fixture(file));
                h.app.active = i;
                h.app.home = None;
                h.app.views[i].ws_go(Section::Page(Tab::Common));
                h.frames(30);
                h.shot(&format!("{tag}-radar-{who}-{w}"));
            }
        }
        // Mid-drag: Munin's Agility pulled out a point, still held.
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1500.0, 1000.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Common));
        h.frames(30);
        let (from, to) = super::radar_drag_points(&h, i, "AGI", 2);
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![egui::Event::PointerMoved(from)]);
        h.frame(vec![button(from, true)]);
        for k in 1..=6 {
            h.frame(vec![egui::Event::PointerMoved(from + (to - from) * (k as f32 / 6.0))]);
        }
        h.frames(4);
        h.shot(&format!("{tag}-radar-drag"));
        h.frame(vec![button(to, false)]);
        // A purchase previewed: a quality that raises an attribute (tall
        // enough for the radar above the table beside the catalog).
        h.size = Vec2::new(1500.0, 1700.0);
        h.app.views[i].ws_open_catalog((Tab::Common, 0), "quality");
        h.frames(30);
        super::catalog_search(&mut h, i, "Infected: Ghoul (Elf)");
        h.frames(10);
        h.shot(&format!("{tag}-radar-preview"));
    }
}

/// The radar as a portrait: on Home's Continue cards and on the GM
/// screen's member card, both themes.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_radar_portraits() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1500.0, 900.0);
        h.app.recent = ["Munin.chum5", "Gentle Earthquake.chum5", "Miko.chum5"].iter().map(|f| fixture(f)).collect();
        h.app.home = Some(Home::Roster);
        for _ in 0..60 {
            h.frames(2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.shot(&format!("{tag}-radar-home"));
        let (mut h, members) = gm_with_campaign(theme);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.home = Some(Home::Campaign);
        h.app.gm.as_mut().unwrap().select_member(members[0].0);
        h.frames(6);
        h.shot(&format!("{tag}-radar-gm-card"));
    }
}

/// The radar while a quality that only raises a maximum is previewed:
/// the old ring dashed inside the new one.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_radar_max_preview() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1500.0, 1700.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Common));
        h.frames(3);
        h.app.views[i].ws_open_catalog((Tab::Common, 0), "quality");
        h.frames(30);
        super::catalog_search(&mut h, i, "Exceptional Attribute");
        h.frames(10);
        h.shot(&format!("{tag}-radar-max-preview"));
    }
}

/// Unlocks and blocks shown where they act: Cyber-snob's grades greyed in
/// the catalog (saying why); the Technoshaman stream's sprite fettering.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_unlocks_shown() {
    use chummer_core::command::{Command, RecordRef};
    let quality = |name: &str| Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: name.into() }, purchase: chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() } };
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1500.0, 900.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].doc_mut().apply(quality("Cyber-snob")).expect("Cyber-snob");
        h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
        h.frames(3);
        h.app.views[i].ws_open_catalog((Tab::Cyberware, 0), "cyberware");
        h.frames(30);
        super::catalog_search(&mut h, i, "Wired Reflexes");
        h.frames(6);
        h.click_where("the grade", |t| t == "Betaware");
        h.frames(3);
        let r = h.find_where(|t| t.contains("Standard (ess")).expect("Standard listed");
        h.frame(vec![egui::Event::PointerMoved(r.center())]);
        h.frames(40);
        h.shot(&format!("{tag}-grade-blocked"));
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1400.0, 900.0);
        let i = h.open(&fixture("SCSi.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].doc_mut().apply(quality("Resonant Stream: Technoshaman")).expect("the stream");
        h.app.views[i].ws_go(Section::Page(Tab::Technomancer));
        h.frames(3);
        h.click_where("Compile", |t| t.starts_with("Compile "));
        h.frames(4);
        h.shot(&format!("{tag}-sprite-fettering"));
    }
}

/// Simplified drone rules: the chip at the table, and the house rule it
/// opens in Settings.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_simple_drones_chip() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1600.0, 1400.0);
        let i = h.open(&fixture("Serpent.chum5"));
        h.app.active = i;
        h.app.home = None;
        super::go_special(&mut h, Section::Play);
        h.size = Vec2::new(1600.0, 1400.0);
        h.app.views[i].rules.simple_drones = true;
        h.frames(6);
        h.shot(&format!("{tag}-simple-drones-chip"));
        h.click_where("the chip", |t| t.contains("Simplified drone rules"));
        h.frames(6);
        h.shot(&format!("{tag}-simple-drones-setting"));
    }
}

/// Audit: Home, Master Index, the knowledge base, Character Info,
/// History, At the table and the print preview, in a theme.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_audit_rest() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1500.0, 950.0);
        h.app.recent = ["Munin.chum5", "Gentle Earthquake.chum5", "Miko.chum5"].iter().map(|f| fixture(f)).collect();
        h.app.home = Some(Home::Roster);
        for _ in 0..40 {
            h.frames(2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.shot(&format!("{tag}-audit-home"));
        h.app.home = Some(Home::MasterIndex);
        h.frames(10);
        h.shot(&format!("{tag}-audit-master-index"));
        h.click_where("the search", |t| t.starts_with("Search name"));
        h.type_text("smart");
        h.frames(4);
        h.click_text("Smartlink");
        h.frames(4);
        h.shot(&format!("{tag}-audit-master-index-found"));
        h.app.home = Some(Home::Roster);
        h.frames(2);
        crate::knowledge_ui::request(&h.ctx, crate::knowledge_ui::Request::Open);
        h.frames(10);
        h.shot(&format!("{tag}-audit-knowledge"));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(2);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::CharacterInfo));
        let px = |w: u32, t: u32, c: u8| crate::canvas::images::import_rgba(w, t, &(0..w * t).flat_map(|i| [c, (i % w * 255 / w) as u8, (i / w * 255 / t) as u8, 255]).collect::<Vec<_>>()).unwrap();
        h.frames(3);
        h.shot(&format!("{tag}-audit-character-info-no-pictures"));
        h.app.views[i].doc_mut().set(chummer_core::command::Command::SetMatrixIcon { picture: Some(px(200, 200, 90)) });
        for (w, t, c) in [(300, 400, 40), (640, 360, 160), (200, 900, 220)] {
            h.app.views[i].doc_mut().set(chummer_core::command::Command::AddPicture { picture: px(w, t, c) });
        }
        h.frames(10);
        std::thread::sleep(std::time::Duration::from_millis(300));
        h.frames(6);
        h.shot(&format!("{tag}-audit-character-info"));
        h.app.views[i].ws_go(Section::History);
        h.frames(6);
        h.shot(&format!("{tag}-audit-history"));
        super::go_special(&mut h, Section::Play);
        h.size = Vec2::new(1500.0, 1600.0);
        h.frames(6);
        h.shot(&format!("{tag}-audit-play"));
    }
}

/// Audit: the character sheet (print) and export dialogs.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_audit_print_export() {
    for (theme, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(theme);
        h.size = Vec2::new(1500.0, 950.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.show_print = true;
        h.frames(6);
        h.shot(&format!("{tag}-audit-print"));
        h.app.show_print = false;
        h.app.show_export = true;
        h.frames(6);
        h.shot(&format!("{tag}-audit-export"));
        h.app.show_export = false;
        super::go_special(&mut h, Section::History);
        h.frames(6);
        h.shot(&format!("{tag}-audit-history"));
    }
}

/// The story pages: contacts (closed, open, narrow), pets, the calendar
/// (empty and kept) and the game notes.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_story_pages() {
    use chummer_core::command::Command;
    use chummer_core::contacts::ContactType;
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1500.0, 900.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Calendar));
        h.frames(6);
        h.shot(&format!("{tag}-calendar-empty"));
        let d = h.app.views[i].doc_mut();
        d.set(Command::AddWeekAt { year: 2080, week: 9 });
        d.set(Command::AddWeek);
        d.set(Command::AddWeek);
        for (w, text) in chummer_core::calendar::weeks(d).into_iter().zip(["Met the Johnson at the noodle bar.", "The warehouse job.\nTwo guards, one drone, no alarm.\nPaid in full.\nLay low until the heat is gone."]) {
            d.set(Command::SetWeekNotes { week: w.guid, notes: text.into() });
        }
        d.set(Command::SetField { key: "gamenotes".into(), value: "# Open jobs\n\n- **Warehouse**: the crates are still *missing*\n- Pay back the fixer\n\n## Rumours\n\nSomeone is buying up old drones.\n".into() });
        let contacts: Vec<String> = chummer_core::contacts::of_type(d, ContactType::Contact).iter().map(|c| c.get("guid")).collect();
        d.set(Command::SetContactField { contact: contacts[0].clone(), key: "family".into(), value: "True".into() });
        d.set(Command::SetContactField { contact: contacts[0].clone(), key: "notes".into(), value: "Owes me one since the warehouse.".into() });
        h.app.views[i].doc_mut().set(Command::AddContact { kind: ContactType::Pet });
        h.frames(4);
        h.shot(&format!("{tag}-calendar"));
        h.app.views[i].ws_go(Section::Page(Tab::Notes));
        h.frames(4);
        h.shot(&format!("{tag}-game-notes"));
        for (tab, name) in [(Tab::Karma, "karma"), (Tab::Improvements, "improvements")] {
            h.app.views[i].ws_go(Section::Page(tab));
            h.frames(4);
            h.shot(&format!("{tag}-{name}"));
        }
        let doc = crate::workspace::DocKey::Character(h.app.views[i].ws_id());
        h.app.ws_go(doc, Section::History);
        h.frames(4);
        h.shot(&format!("{tag}-versions"));
        h.app.ws_go(doc, Section::Page(Tab::Relationships));
        h.app.views[i].ws_go(Section::Page(Tab::Relationships));
        h.frames(4);
        h.shot(&format!("{tag}-contacts"));
        h.click_text("Add Contact");
        h.frames(6);
        h.shot(&format!("{tag}-contact-new"));
        h.size = Vec2::new(1000.0, 800.0);
        h.frames(6);
        h.shot(&format!("{tag}-contacts-narrow"));
        h.size = Vec2::new(1500.0, 900.0);
        h.frames(2);
        h.click_where("Pets", |t| t.starts_with("Pets"));
        h.frames(4);
        h.shot(&format!("{tag}-pets"));
    }
}

/// A contact a quality added (Made Man): read-only, its values as text.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_readonly_contact() {
    use chummer_core::command::{Command, RecordRef};
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1500.0, 800.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        let p = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() };
        h.app.views[i].doc_mut().apply(Command::AddItem { tag: "quality".into(), record: RecordRef { id: String::new(), name: "Made Man".into() }, purchase: p }).unwrap();
        h.app.views[i].ws_go(Section::Page(Tab::Relationships));
        h.frames(6);
        h.shot(&format!("{tag}-contact-readonly"));
    }
}

/// The item panel of each kind in career mode (weapon, armor, ware,
/// gear with a matrix, lifestyle): the same rows, tracks and chips.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_item_panels() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        for (section, name, file) in [
            (Section::Gear(2), "Defiance EX Shocker", "weapon"),
            (Section::Gear(1), "Armor Jacket", "armor"),
            (Section::Page(Tab::Cyberware), "Perfect Eyes", "ware"),
            (Section::Gear(0), "Nixdorf Sekretar w/ Liebesekretar", "gear"),
            (Section::Gear(4), "Coalfield Bellevue apartment", "lifestyle"),
        ] {
            h.app.views[i].ws_go(section);
            h.frames(4);
            let row = inventory_row(&h, name).center();
            h.click_at(row);
            h.frames(3);
            if h.find_where(|t| t.starts_with("Select an item")).is_some() {
                h.click_at(row);
            }
            h.frames(4);
            h.shot(&format!("{tag}-item-panel-{file}"));
        }
    }
}

/// At the table: the Sustaining card (Sustain adds the picked spell, ×
/// releases it), the modifier beside the wound modifier and in the
/// pools; both themes.
#[test]
fn play_sustaining_card() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1100.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        super::go_special(&mut h, Section::Play);
        h.frames(6);
        let pool = |h: &Harness| h.app.views[i].sheet.skills.iter().find(|s| s.name == "Pistols").unwrap().pool;
        let before = pool(&h);
        assert!(h.find_text("Sustaining").is_some(), "the card: {:?}", h.on_screen());
        h.click_text("Sustain");
        h.frames(3);
        assert_eq!(h.app.views[i].sheet.sustained.len(), 1, "sustained: {:?}", h.on_screen());
        assert_eq!(pool(&h), before - 2, "the pools lose 2 dice");
        assert!(h.find_where(|t| t.starts_with("Sustaining -2") || t.starts_with("Sustaining −2")).is_some(), "the tag: {:?}", h.on_screen());
        // On whom: typed in the row, saved with it.
        h.click_text("on whom");
        h.frames(1);
        h.type_text("the troll");
        h.key(Key::Tab, Modifiers::NONE);
        h.frames(2);
        assert_eq!(h.app.views[i].sheet.sustained[0].note, "the troll");
        h.click_text("Sustain");
        h.frames(3);
        h.shot(&format!("{tag}-play-sustaining"));
        // × releases one.
        let card = h.find_text("Sustaining").expect("the card's title");
        let x = h.texts.iter().filter(|(t, _)| t == crate::workspace::icons::X).map(|(_, r)| *r).filter(|r| r.top() > card.bottom() && r.left() < h.size.x * 0.6).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("a release button: {:?}", h.on_screen()));
        h.click_at(x.center());
        h.frames(3);
        assert_eq!(h.app.views[i].sheet.sustained.len(), 1);
        assert_eq!(pool(&h), before - 2);
        // The chat's roll button starts a command; a roll off the sheet
        // has the modifier in it.
        h.app.ws.chat_folded = Some(false);
        h.frames(3);
        let dice = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::DICE_FIVE && r.left() < 520.0).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("the builder's button: {:?}", h.on_screen()));
        h.click_at(dice.center());
        h.frames(3);
        h.type_text("pistols ");
        h.frames(3);
        let dice = format!("{} dice", pool(&h));
        assert!(h.find_where(|t| t.contains(&dice)).is_some(), "{dice}: {:?}", h.on_screen());
        h.shot(&format!("{tag}-play-sustaining-builder"));
        h.app.ws.chat_folded = Some(true);
        // Focused Concentration 3: the Force 3 spell is free.
        let p = chummer_core::items::Purchase { qty: 1.0, rating: 3, cost_multiplier: 1.0, free: true, ..Default::default() };
        h.app.views[i].doc_mut().apply(chummer_core::command::Command::AddItem { tag: "quality".into(), record: chummer_core::command::RecordRef { id: String::new(), name: "Focused Concentration".into() }, purchase: p }).unwrap();
        h.frames(4);
        assert!(h.find_text("Focused Concentration").is_some(), "{:?}", h.on_screen());
        assert_eq!(h.app.views[i].sheet.sustain_modifier, 0);
        h.shot(&format!("{tag}-play-sustaining-concentration"));
    }
}

/// A character page's chat panel: a local character's roll log (a quick
/// roll lands in it), folded to a rail with the unread count, opened
/// again; both themes.
#[test]
fn character_chat_panel_folds() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.ws.chat_folded = Some(false);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        super::go_special(&mut h, Section::Play);
        h.frames(6);
        assert!(h.find_text("Rolls").is_some(), "the roll log's title: {:?}", h.on_screen());
        h.click_text("Composure");
        h.frames(4);
        assert!(h.texts.iter().any(|(t, r)| t.contains("Composure") && r.left() < 520.0), "the roll in the chat: {:?}", h.on_screen());
        h.shot(&format!("{tag}-chat-panel-local"));
        // Fold: a rail; a roll meanwhile shows on it.
        h.click_text(crate::workspace::icons::CARET_DOUBLE_LEFT);
        h.frames(3);
        assert_eq!(h.app.ws.chat_folded, Some(true));
        h.click_text("Composure");
        h.frames(4);
        assert!(h.find_text("1").is_some(), "the unread count: {:?}", h.on_screen());
        h.shot(&format!("{tag}-chat-panel-rail"));
        h.click_text(crate::workspace::icons::CHAT_CIRCLE_DOTS);
        h.frames(3);
        assert_eq!(h.app.ws.chat_folded, Some(false));
    }
}

/// The GM screen's chat folds to a rail that keeps undo, redo, Settings
/// and the theme; both themes.
#[test]
fn gm_chat_folds_to_a_rail() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let (mut h, _) = gm_with_campaign(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.frames(4);
        h.click_text(crate::workspace::icons::CARET_DOUBLE_LEFT);
        h.frames(3);
        assert!(h.app.ws.campaign_chat_folded);
        assert!(h.find_text(crate::workspace::icons::GEAR_SIX).is_some_and(|r| r.left() < 40.0), "Settings on the rail: {:?}", h.on_screen());
        h.shot(&format!("{tag}-gm-chat-rail"));
        h.click_text(crate::workspace::icons::CHAT_CIRCLE_DOTS);
        h.frames(3);
        assert!(!h.app.ws.campaign_chat_folded);
    }
}

/// Edge after a roll, on its chat card (SR5 p. 56): Second Chance and
/// Push the Limit offered on the character's own roll; Push the Limit
/// spends 1 Edge and the card shows the dice it added and the hits now;
/// nothing more is offered (one Edge per test); both themes.
#[test]
fn chat_card_edge_after_the_roll() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.ws.chat_folded = Some(false);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        super::go_special(&mut h, Section::Play);
        h.frames(4);
        h.click_text("Composure");
        h.frames(4);
        // Both behind one button: the card is too narrow for two beside
        // its rule chip.
        h.click_text("Spend Edge");
        h.frames(2);
        assert!(h.find_where(|t| t.ends_with("Second Chance")).is_some(), "offered: {:?}", h.on_screen());
        h.shot(&format!("{tag}-chat-edge-menu"));
        let used = |h: &Harness| h.app.views[i].ch().doc.get_i32("edgeused").unwrap_or(0);
        let before = used(&h);
        h.click_where("Push the Limit", |t| t.ends_with("Push the Limit"));
        h.frames(4);
        assert_eq!(used(&h), before + 1, "1 Edge spent");
        assert!(h.find_where(|t| t.starts_with("Push the Limit (1 Edge)")).is_some(), "the follow-up on the card: {:?}", h.on_screen());
        assert!(h.find_text("Spend Edge").is_none(), "one Edge per test");
        h.shot(&format!("{tag}-chat-edge-after"));
    }
}

/// Create Spell (a choice made, an option on), Create PACKS Kit and the
/// critter wizard.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_make_dialogs() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1280.0, 900.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].ws_go(Section::Page(Tab::Magician));
        h.frames(4);
        h.click_text("Create Spell…");
        h.frames(6);
        h.click_text("Indirect");
        h.click_text("Element effects (+2)");
        h.click_text("Restricted (-1)");
        h.frames(3);
        h.app.status = None;
        h.shot(&format!("{tag}-create-spell"));
        h.click_text("Combat");
        h.frames(2);
        h.click_text("Detection");
        h.frames(3);
        h.shot(&format!("{tag}-create-spell-detection"));
        h.key(Key::Escape, Modifiers::NONE);
        h.reset_windows();
        h.app.critter = Some(crate::gm_ui::CritterWizard::new());
        h.frames(4);
        h.click_text("Ghoul");
        h.frames(3);
        h.shot(&format!("{tag}-critter-wizard-variant"));
        h.click_text("Search");
        h.type_text("spirit of");
        h.frames(6);
        h.shot(&format!("{tag}-critter-wizard"));
        h.app.critter = None;
    }
}

/// Pages at a UI size of 125 and 150 % in a window of 1600 × 1000 px.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_dialogs_and_ui_sizes() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1280.0, 900.0);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        for zoom in [1.25, 1.5] {
            let pc = (zoom * 100.0) as i32;
            h.ctx.set_zoom_factor(zoom);
            h.size = (Vec2::new(1600.0, 1000.0) / zoom).round();
            h.frames(3);
            for (s, name) in [(Section::Page(Tab::Common), "attributes"), (Section::Page(Tab::Magician), "spells"), (Section::Gear(2), "weapons")] {
                h.app.views[i].ws_go(s);
                h.frames(4);
                if name == "weapons" {
                    let row = inventory_row(&h, "Defiance EX Shocker").center();
                    h.click_at(row);
                    h.frames(6);
                }
                h.app.status = None;
                h.shot(&format!("{tag}-{pc}pc-{name}"));
            }
            for (p, name) in [(crate::settings_page::Part::Appearance, "appearance"), (crate::settings_page::Part::HouseRules, "houserules"), (crate::settings_page::Part::Sourcebooks, "sourcebooks"), (crate::settings_page::Part::Online, "online")] {
                h.app.open_settings(p);
                h.frames(6);
                h.shot(&format!("{tag}-{pc}pc-settings-{name}"));
            }
            h.app.ws.settings_part = None;
            h.app.home = None;
        }
        h.ctx.set_zoom_factor(1.0);
        h.size = Vec2::new(1280.0, 900.0);
        let c = h.open(&fixture("Mittens Chargen.chum5"));
        h.app.active = c;
        h.app.views[c].ws_go(Section::Page(Tab::Common));
        h.frames(4);
        h.click_text("Add or make…");
        h.frames(4);
        h.app.status = None;
        h.shot(&format!("{tag}-packs-menu"));
for (entry, name) in [("Add a kit…", "add"), ("Make a kit of this character…", "make")] {
            if h.find_where(|t| t.contains(entry)).is_none() {
                h.click_text("Add or make…");
                h.frames(4);
            }
            h.click_where(entry, |t| t.contains(entry));
            h.frames(6);
            h.shot(&format!("{tag}-packs-{name}"));
            h.key(Key::Escape, Modifiers::NONE);
            h.reset_windows();
            h.frames(2);
        }
    }
}

/// The first-start setup, step by step, and a new character's guide.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_setup_and_guide() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1280.0, 900.0);
        h.app.open_setup();
        for n in 0..8 {
            h.frames(4);
            h.shot(&format!("{tag}-setup-{n}"));
            if h.find_text("Next").is_none() {
                break;
            }
            h.click_text("Next");
        }
        // Japanese: with the computer's own font, not boxes.
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1280.0, 900.0);
        h.app.open_setup();
        h.app.set_language("ja-jp");
        h.frames(4);
        h.shot(&format!("{tag}-setup-ja"));
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1280.0, 900.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        h.app.views[i].set_guided(true);
        h.frames(6);
        h.shot(&format!("{tag}-guided"));
        h.size = Vec2::new(853.0, 900.0);
        h.frames(6);
        h.shot(&format!("{tag}-guided-853"));
    }
}

/// The GM's encounter page: empty, before initiative, and under way.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_encounter() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let (mut h, _) = gm_with_campaign(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.home = Some(Home::Campaign);
        h.frames(5);
        h.shot(&format!("{tag}-encounter-empty"));
        let ids: Vec<_> = h.app.gm.as_ref().unwrap().campaign.members.iter().map(|m| m.id).collect();
        let app = &mut h.app;
        let gm = app.gm.as_mut().unwrap();
        for id in ids {
            gm.add_to_encounter(id, &app.views, true);
        }
        gm.adhoc = ("Ganger with a very long nickname".into(), 8, 1);
        gm.add_adhoc();
        h.frames(5);
        h.shot(&format!("{tag}-encounter-ready"));
        let app = &mut h.app;
        app.gm.as_mut().unwrap().roll_initiative(&app.views);
        h.frames(5);
        h.click_text("Next");
        h.frames(5);
        h.shot(&format!("{tag}-encounter-running"));
        h.size = Vec2::new(1000.0, 700.0);
        h.frames(6);
        h.shot(&format!("{tag}-encounter-running-1000"));
    }
}

/// The on/off box and the pick-one box where there are most of them: a
/// contact's facts and the lifestyle's fields.
#[test]
#[ignore = "writes screenshots; run by hand"]
fn shots_check_boxes() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1300.0, 760.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Page(Tab::Relationships));
        h.frames(4);
        let c = chummer_core::contacts::of_type(h.app.views[i].ch(), chummer_core::contacts::ContactType::Contact)[0];
        let (guid, name) = (c.get("guid"), c.get("name"));
        for key in ["group", "family"] {
            h.app.views[i].doc_mut().apply(chummer_core::command::Command::SetContactField { contact: guid.clone(), key: key.into(), value: "True".into() }).unwrap();
        }
        h.frames(2);
        h.click_text(&name);
        h.frames(4);
        h.shot(&format!("{tag}-check-contact"));
    }
}
