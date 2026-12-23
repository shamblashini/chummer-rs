//! The commlink messenger: a player's page and the GM's, over a server.

use super::*;
use chummer_sync::commlink::{Body, CommChange, Ident, Pasted, ThreadId, ThreadKind, Who, PARTY};
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::{CharacterId, PlayerSession};

/// The GM's app, Anna's app at her character's Commlink page, and Bob's
/// session, all on one server.
pub(super) struct Scene {
    pub(super) gm: Harness,
    pub(super) anna: Harness,
    pub(super) gs: PlayerSession,
    pub(super) a: PlayerSession,
    bob: PlayerSession,
    pub(super) anna_pc: Ident,
    bob_pc: Ident,
    _server: chummer_sync::server::Server,
}

fn text(s: &str) -> Body {
    Body::Text(s.to_owned())
}

impl Scene {
    pub(super) fn new(kind: ThemeKind) -> Scene {
        let mut h = Harness::new(kind);
        let (_file, server) = online_campaign(&mut h);
        let members: Vec<_> = h.app.gm.as_ref().unwrap().campaign.members.iter().map(|m| m.id).collect();
        let pc = |i: usize| crate::gm_screen::online::character_id(members[i]);
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let invite = |c: &CharacterId, label: &str| {
            let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: label.into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
            chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() }
        };
        let (la, lb) = (invite(&pc(0), "Anna"), invite(&pc(1), "Bob"));
        let join = |h: &Harness, key, name: &str, link| {
            let rt = h.app.online.handle();
            let _g = rt.enter();
            let s = PlayerSession::new(key, h.app.engine.clone(), chummer_sync::PlayerConfig::new(name, link)).unwrap();
            assert_eq!(rt.block_on(s.sync()), chummer_sync::SyncMode::Online);
            rt.spawn(s.clone().keep_synced(std::time::Duration::from_secs(30)));
            s
        };
        let bob = join(&h, chummer_net::SecretKey::generate(), "Bob", lb);
        let mut hp = Harness::new(kind);
        let key = hp.app.online.secret().unwrap();
        let a = join(&hp, key, "Anna", la);
        frames_until(&mut hp, "her character", |_| a.try_replica().is_some_and(|r| r.character(&pc(0)).is_some() && r.commlink().threads.contains_key(&PARTY)));
        hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: a.clone(), gm: false });
        hp.app.open_player(0, pc(0));
        hp.app.home = None;
        h.app.home = Some(Home::Campaign);
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Commlink;
        let (anna_pc, bob_pc) = (Ident::Pc(pc(0)), Ident::Pc(pc(1)));
        Scene { gm: h, anna: hp, gs: gm, a, bob, anna_pc, bob_pc, _server: server }
    }

    /// The GM's app sends `c`; waits for its answer.
    fn gm(&mut self, c: CommChange) {
        self.gs.edit_commlink(|x| x.queue(c));
        self.gs.sync_soon();
        let s = self.gs.clone();
        frames_until(&mut self.gm, "the GM's change", |_| s.try_replica().is_some_and(|r| r.commlink().outbox().is_empty()));
        assert!(!self.gm.app.status.as_ref().is_some_and(|s| s.1), "{:?}", self.gm.app.status);
    }

    /// The GM's conversation of `kind` with `who` by name.
    fn thread(&self, kind: ThreadKind, who: &str) -> ThreadId {
        let r = self.gs.replica();
        let c = r.commlink();
        c.threads.values().find(|t| t.kind == kind && t.members.iter().any(|m| c.name(m) == who)).unwrap_or_else(|| panic!("no {kind:?} with {who}")).id
    }

    /// What Anna's app has of `t`, in order.
    fn hers(&self, t: ThreadId) -> Vec<String> {
        self.a.replica().commlink().thread_messages(t).iter().map(|m| if let Body::Text(t) = &m.body { t.clone() } else { "…".into() }).collect()
    }
}

/// A player: a message said wherever she is, the unread count in the
/// page list, reading, writing (Enter
/// sends, Shift+Enter does not), a new conversation by a typed name.
#[test]
fn a_player_reads_and_writes_on_the_commlink_page() {
    let mut s = Scene::new(ThemeKind::Dark);
    s.anna.frames(3);
    s.bob.edit_commlink(|c| c.queue(CommChange::say_to(s.anna_pc.clone(), s.bob_pc.clone(), text("Got the van?"))));
    s.bob.sync_soon();
    let h = &mut s.anna;
    let a = s.a.clone();
    frames_until(h, "Bob's message", |_| a.try_replica().is_some_and(|r| r.commlink().threads.keys().any(|t| r.commlink().unread(*t) == 1)));
    h.frames(2);
    // Said on whatever page she is.
    assert!(h.app.status.as_ref().is_some_and(|x| x.0.starts_with("Commlink, ") && x.0.ends_with(": Got the van?")), "{:?}", h.app.status);
    let nav = h.find_text("Commlink").expect("a page of the list");
    assert!(h.texts.iter().any(|(t, r)| t == "1" && (r.center().y - nav.center().y).abs() < 6.0 && r.left() > nav.right()), "its unread count: {:?}", h.on_screen());
    h.click_at(nav.center());
    h.click_text("Got the van?");
    frames_until(h, "read", |_| a.try_replica().is_some_and(|r| r.commlink().threads.keys().all(|t| r.commlink().unread(*t) == 0)));
    h.type_text("Not yet");
    h.key(Key::Enter, Modifiers::SHIFT);
    h.type_text("Tomorrow");
    h.key(Key::Enter, Modifiers::NONE);
    let bob = s.bob.clone();
    frames_until(h, "her answer at Bob's", |_| bob.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == text("Not yet\nTomorrow"))));
    assert!(h.find_text("Pick who writes").is_none() && h.find_text("GM only").is_none(), "no GM tools");
    // Someone she only has the name of.
    h.click_text("New");
    h.frames(3);
    h.type_text("Whistler");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    h.click_text("Write to Whistler");
    h.frames(3);
    h.type_text("Is this line safe?");
    h.key(Key::Enter, Modifiers::NONE);
    let gs = s.gs.clone();
    frames_until(h, "at the GM's", |_| gs.try_replica().is_some_and(|r| r.commlink().people.values().any(|p| p.name == "Whistler")));
    h.frames(6);
    assert!(h.find_text("Is this line safe?").is_some(), "{:?}", h.on_screen());
}

/// The GM: a conversation prepared unseen, written as a player's
/// character and as someone new, into the past, dated, edited, pasted,
/// then shown.
#[test]
fn the_gm_makes_up_a_conversation() {
    let mut s = Scene::new(ThemeKind::Dark);
    let (gs, anna) = (s.gs.clone(), s.gs.replica().commlink().name(&s.anna_pc));
    let h = &mut s.gm;
    frames_until(h, "the page", |h| h.find_text("New").is_some());
    h.click_text("New");
    h.frames(3);
    h.type_text("Old Friend");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    // (Her row, not one of her contacts': those name her too.)
    let row = h.settled(|h| h.texts.iter().find(|(t, r)| *t == anna && r.left() > 400.0).map(|t| t.1)).expect("Anna's row");
    h.click_at(row.center());
    h.frames(2);
    assert!(h.find_text("Start").is_some(), "{:?}", h.on_screen());
    h.click_text("Start");
    frames_until(h, "the conversation", |h| h.find_text("GM only").is_some());
    let count = |n: usize| {
        let gs = gs.clone();
        move |_: &Harness| gs.try_replica().is_some_and(|r| r.commlink().messages.len() == n && r.commlink().outbox().is_empty())
    };
    // He is lit first (Anna's words are never written by accident); then
    // she, by the keys.
    h.type_text("Is it you?");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(h, "his message", count(1));
    h.key(Key::ArrowDown, Modifiers::ALT);
    h.frames(2);
    h.type_text("Who is this?");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(h, "hers", count(2));
    h.frames(3);
    let t = s.thread(ThreadKind::Direct, "Old Friend");
    let h = &mut s.gm;
    // Between the two, dated.
    let (one, two) = (h.find_text("Is it you?").unwrap(), h.find_text("Who is this?").unwrap());
    let id_of = |b: &str| gs.replica().commlink().messages.values().find(|m| m.body == text(b)).unwrap().clone();
    assert_eq!((id_of("Who is this?").from, id_of("Who is this?").written_by_gm), (s.anna_pc.clone(), true));
    assert!(two.left() < one.left(), "the player's on the left, the GM's on the right");
    let menu = |h: &mut Harness, at: Pos2, entry: &str| {
        let b = |pressed| Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(at)]);
        h.frame(vec![b(true)]);
        h.frame(vec![b(false)]);
        h.frames(2);
        h.click_text(entry);
        h.frames(2);
    };
    menu(h, two.center(), "Write before this");
    assert!(h.find_where(|t| t.starts_with("Writing before")).is_some(), "{:?}", h.on_screen());
    h.click_text(crate::workspace::icons::CALENDAR_BLANK);
    h.frames(2);
    h.click_text("Day");
    h.type_text("Week 3, 2080");
    h.click_text("22:10");
    h.type_text("23:05");
    h.click_text("Write a message");
    h.type_text("Say something");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(h, "in place", count(3));
    assert_eq!(gs.replica().commlink().thread_messages(t).iter().map(|m| m.body.clone()).collect::<Vec<_>>(), [text("Is it you?"), text("Say something"), text("Who is this?")]);
    assert_eq!(id_of("Say something").game_date.as_deref(), Some("Week 3, 2080, 23:05"));
    // Changed: its words; the sender and the date stay.
    h.frames(3);
    let at = h.find_text("Is it you?").unwrap();
    menu(h, at.center(), "Edit");
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("Is that you?");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(h, "the edit", |_| gs.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == text("Is that you?"))));
    assert!(h.find_where(|t| t.starts_with("Writing before")).is_some(), "back to what it was doing");
    // Nothing of it at Anna's; then shown, quietly.
    assert!(!s.a.replica().commlink().threads.contains_key(&t) && !s.a.replica().commlink().people.values().any(|p| p.name == "Old Friend"));
    h.click_text("GM only");
    h.frames(2);
    h.click_text("The players in it");
    h.frames(2);
    h.click_text("Show to them");
    let a = s.a.clone();
    frames_until(&mut s.gm, "at Anna's", |_| a.try_replica().is_some_and(|r| r.commlink().thread_messages(t).len() == 3));
    assert_eq!(s.hers(t), ["Is that you?", "Say something", "Who is this?"]);
    let r = a.replica();
    assert!(r.commlink().unread(t) == 0 && r.commlink().messages.values().all(|m| !m.written_by_gm && m.author.is_none()));
}

/// Several messages of both sides, picked with Shift, go back in time and
/// to where they belong, and back again; then to another place by hand.
#[test]
fn the_gm_moves_messages_in_time() {
    moves_in_time(ThemeKind::Dark, "dark");
}

/// (For its pictures.)
#[test]
fn shots_moves_in_time_light() {
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        moves_in_time(ThemeKind::Light, "light");
    }
}

fn moves_in_time(kind: ThemeKind, tag: &str) {
    use crate::workspace::icons;
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    let mut s = Scene::new(kind);
    let a = s.anna_pc.clone();
    s.gm(CommChange::NewThread { title: String::new(), members: vec![a.clone().into(), Who::Named("Fixer".into())], shared: true });
    let t = s.thread(ThreadKind::Direct, "Fixer");
    let line = |her: bool, d: &str, b: &str| Pasted { from: if her { a.clone().into() } else { Who::Named("Fixer".into()) }, game_date: Some(d.into()), body: text(b) };
    s.gm(CommChange::SendMany { thread: t, before: None, lines: vec![
        line(false, "Week 11, 2080 (14 Mar), 10:00", "alpha"),
        line(true, "Week 12, 2080 (18 Mar), 22:10", "bravo"),
        line(false, "Week 12, 2080 (18 Mar), 22:15", "charlie"),
        line(true, "Week 12, 2080 (18 Mar), 22:30", "delta"),
        line(false, "Week 12, 2080 (20 Mar), 08:00", "echo"),
    ] });
    let gs = s.gs.clone();
    let list = move || gs.replica().commlink().thread_messages(t).iter().map(|m| (if let Body::Text(b) = &m.body { b.clone() } else { String::new() }, m.game_date.clone().unwrap_or_default())).collect::<Vec<_>>();
    let was = list();
    let h = &mut s.gm;
    h.frames(4);
    h.click_where("the conversation", |t| t.starts_with("Fixer, "));
    h.frames(5);
    let click = |h: &mut Harness, what: &str, m: Modifiers| {
        let at = h.settled(|h| h.find_text(what)).unwrap_or_else(|| panic!("{what}: {:?}", h.on_screen()));
        h.mods = m;
        h.click_at(at.center());
        h.mods = Modifiers::NONE;
        h.frames(3);
    };
    click(h, "charlie", Modifiers::COMMAND);
    assert!(h.find_text("1 message selected").is_some(), "{:?}", h.on_screen());
    click(h, "echo", Modifiers::SHIFT);
    assert!(h.find_text("3 messages selected").is_some(), "{:?}", h.on_screen());
    // (A plain click takes one out while some are picked.)
    click(h, "echo", Modifiers::NONE);
    if shots {
        h.shot(&format!("{tag}-move-picked"));
    }
    h.click_text("Date…");
    h.frames(3);
    // The steps are in two rows, earlier first.
    let step = |h: &mut Harness, what: &str| {
        let at = h.settled(|h| h.texts.iter().filter(|x| x.0 == what).map(|x| x.1).min_by(|a, b| a.top().total_cmp(&b.top()))).unwrap_or_else(|| panic!("{what}: {:?}", h.on_screen()));
        h.click_at(at.center());
        h.frames(2);
    };
    step(h, "1 day");
    step(h, "1 day");
    step(h, "1 hour");
    assert!(h.find_text("Saturday, 16 March 2080, 21:15 to 21:30").is_some(), "what comes of it: {:?}", h.on_screen());
    if shots {
        h.shot(&format!("{tag}-move-date"));
    }
    h.click_text("Change the date");
    let l = list.clone();
    frames_until(h, "moved", |_| l()[1].0 == "charlie");
    let now = list();
    assert_eq!(now.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["alpha", "charlie", "delta", "bravo", "echo"]);
    assert!(now[1].1.ends_with("16 Mar 2080, 21:15") && now[2].1.ends_with("16 Mar 2080, 21:30"), "{now:?}");
    h.frames(4);
    if shots {
        h.shot(&format!("{tag}-move-done"));
    }
    h.click_text("Undo");
    let (l, w) = (list.clone(), was.clone());
    frames_until(h, "as it was", |_| l() == w);
    // By its day's line, to another place.
    h.frames(4);
    h.click_text("Monday, 18 March 2080");
    h.frames(3);
    assert!(h.find_text("3 messages selected").is_some(), "{:?}", h.on_screen());
    h.click_text("Move…");
    h.frames(3);
    let at = h.find_text("alpha").unwrap();
    h.frame(vec![Event::PointerMoved(Pos2::new(at.center().x, at.top() - 14.0))]);
    h.frames(2);
    if shots {
        h.shot(&format!("{tag}-move-place"));
    }
    // (The day's line is over the first: its gap is the strip between.)
    let gap = (0..24).map(|k| Pos2::new(at.center().x, at.top() - 6.0 - k as f32 * 2.0)).find(|p| {
        h.frame(vec![Event::PointerMoved(*p)]);
        h.frames(2);
        h.find_text("Move here").is_some()
    });
    h.click_at(gap.expect("a place before the first"));
    let l = list.clone();
    frames_until(h, "at the front", |_| l()[0].0 == "bravo");
    let now = list();
    assert_eq!(now.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["bravo", "charlie", "delta", "alpha", "echo"]);
    assert_eq!([&now[0].1, &now[1].1, &now[2].1].map(|d| d.rsplit_once(", ").unwrap()), ["09:40", "09:45", "10:00"].map(|t| ("Week 11, 2080 (14 Mar)", t)));
    // Like a real chat; and the day gets a name, by its pencil.
    h.frames(4);
    h.click_text("Thursday, 14 March 2080");
    h.frames(3);
    h.click_text("Re-time");
    let l = list.clone();
    frames_until(h, "re-timed", |_| l() != now);
    h.frames(4);
    assert!(h.find_text("Changed the time of 4 messages").is_some(), "{:?}", h.on_screen());
    let line = h.settled(|h| h.find_text("Thursday, 14 March 2080")).unwrap();
    h.click_at(Pos2::new(line.right() + 19.0, line.center().y));
    h.frames(3);
    if shots {
        h.shot(&format!("{tag}-day-name"));
    }
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("The night of the fire");
    h.key(Key::Enter, Modifiers::NONE);
    let l = list.clone();
    frames_until(h, "renamed", |_| l()[..4].iter().all(|x| x.1.starts_with("The night of the fire, ")));
    // Shift: the menu's entries beside the message.
    h.frames(4);
    let at = h.settled(|h| h.find_text("alpha")).unwrap().center();
    h.mods = Modifiers::SHIFT;
    h.frame(vec![Event::PointerMoved(at)]);
    h.frames(3);
    if shots {
        h.shot(&format!("{tag}-quick"));
    }
    h.click_text(icons::PENCIL_SIMPLE);
    h.mods = Modifiers::NONE;
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("Changing")).is_some(), "{:?}", h.on_screen());
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    // Deleted together, asked first.
    h.frames(4);
    click(h, "charlie", Modifiers::COMMAND);
    click(h, "delta", Modifiers::COMMAND);
    h.click_text(icons::TRASH);
    h.frames(3);
    assert!(h.find_text("Delete 2 messages?").is_some(), "{:?}", h.on_screen());
    if shots {
        h.shot(&format!("{tag}-move-delete"));
    }
    h.click_text("Delete");
    let l = list.clone();
    frames_until(h, "gone", |_| l().len() == 3);
}

/// The campaign's in-game time: the GM starts it from the top bar and lets
/// a day go by; live messages get it, days are told from it, and a player
/// sees it.
#[test]
fn the_gm_keeps_the_in_game_time() {
    keeps_time(ThemeKind::Dark, "dark");
}

/// (For its pictures.)
#[test]
fn shots_in_game_time_light() {
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        keeps_time(ThemeKind::Light, "light");
    }
}

fn keeps_time(kind: ThemeKind, tag: &str) {
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    let mut s = Scene::new(kind);
    let bob = s.bob_pc.clone();
    s.gm(CommChange::say(PARTY, bob.clone(), text("before the clock")));
    s.anna.frames(3);
    assert!(s.anna.find_text("In-game time").is_none(), "nothing for a player to set");
    let (gs, a) = (s.gs.clone(), s.a.clone());
    let h = &mut s.gm;
    h.frames(4);
    h.click_text("Party");
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("Today, ")).is_some(), "the real day: {:?}", h.on_screen());
    h.click_text("In-game time");
    h.frames(3);
    // Another month and day, then the time.
    let first = h.find_where(|t| t.ends_with(" 2080") && t.split(' ').count() == 2).expect("the month");
    assert!(first.width() > 0.0);
    h.click_text(crate::workspace::icons::CARET_DOUBLE_RIGHT);
    h.frames(2);
    assert!(h.find_where(|t| t.ends_with(" 2081") && t.split(' ').count() == 2).is_some(), "{:?}", h.on_screen());
    h.click_text(crate::workspace::icons::CARET_DOUBLE_LEFT);
    h.frames(2);
    h.click_text("15");
    h.frames(2);
    h.click_text("19:00");
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("21:30");
    h.frames(2);
    if shots {
        h.shot(&format!("{tag}-clock-start"));
    }
    h.click_text("Start the clock here");
    let now = |s: &PlayerSession| s.try_replica().and_then(|r| r.commlink().game_now());
    frames_until(h, "the clock at the player's", |_| now(&a).is_some());
    let at = now(&a).unwrap();
    let (y, _, d) = chummer_core::calendar::day_parts(at.div_euclid(86_400));
    assert_eq!((y, d, at.rem_euclid(86_400) / 60), (2080, 15, 21 * 60 + 30));
    assert!(a.replica().commlink().clock().unwrap().flows, "it runs: the GM is here");
    h.frames(3);
    h.click_text("1 day");
    frames_until(h, "a day later", |_| now(&a).is_some_and(|n| n >= at + 86_400));
    h.frames(4);
    if shots {
        h.shot(&format!("{tag}-clock-set"));
    }
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    // A live message gets it; the real one keeps its own day.
    s.bob.edit_commlink(|c| c.queue(CommChange::say(PARTY, bob, text("after"))));
    s.bob.sync_soon();
    let h = &mut s.gm;
    frames_until(h, "Bob's message", |_| gs.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == text("after"))));
    let date = gs.replica().commlink().messages.values().find(|m| m.body == text("after")).unwrap().game_date.clone().unwrap();
    assert!(date.starts_with("16 ") && date.contains(" 2080, 21:3"), "{date}");
    h.frames(4);
    assert!(h.find_where(|t| t.starts_with("Today, 16 ")).is_some() && h.find_where(|t| t.starts_with("Sent ")).is_some(), "{:?}", h.on_screen());
    if shots {
        h.shot(&format!("{tag}-clock-chat"));
        h.size = Vec2::new(900.0, 800.0);
        h.frames(4);
        h.shot(&format!("{tag}-clock-900"));
    }
    s.anna.frames(5);
    assert!(s.anna.find_where(|t| t.contains("16 ") && t.contains("21:3")).is_some(), "in her top bar: {:?}", s.anna.on_screen());
    if shots {
        s.anna.shot(&format!("{tag}-clock-player"));
    }
}

/// The GM at a player's character: the same page as the player's, with
/// that character's conversations and the GM's tools; members ticked in
/// and out in the row of the field.
#[test]
fn the_gm_has_the_commlink_on_a_characters_tab() {
    let mut s = Scene::new(ThemeKind::Dark);
    let (anna, bob) = (s.anna_pc.clone(), s.bob_pc.clone());
    let named = |n: &str| Who::Named(n.to_owned());
    s.gm(CommChange::NewThread { title: String::new(), members: vec![anna.clone().into(), named("Fixer")], shared: true });
    s.gm(CommChange::NewThread { title: String::new(), members: vec![bob.clone().into(), named("Tailor")], shared: true });
    s.gm(CommChange::NewThread { title: String::new(), members: vec![anna.clone().into(), bob.clone().into()], shared: true });
    let t = s.thread(ThreadKind::Direct, "Fixer");
    let Ident::Pc(id) = &anna else { unreachable!() };
    let h = &mut s.gm;
    let m = h.app.gm.as_ref().unwrap().campaign.members.iter().map(|m| m.id).find(|m| crate::gm_screen::online::character_id(*m) == *id).unwrap();
    let rows = |h: &Harness, name: &str| h.texts.iter().filter(|(t, r)| t == name && r.left() < 700.0).count();
    h.app.open_member(m);
    h.app.home = None;
    h.frames(6);
    let nav = h.settled(|h| h.find_text("Commlink")).unwrap_or_else(|| panic!("the page: {:?}", h.on_screen()));
    h.click_at(nav.center());
    frames_until(h, "her conversations", |h| h.find_text("Fixer").is_some());
    assert!(rows(h, "Tailor") == 0, "{:?}", h.on_screen());
    h.click_text("Fixer");
    h.frames(4);
    // The fixer writes to her, as on the campaign's page.
    h.type_text("Got work.");
    h.key(Key::Enter, Modifiers::NONE);
    let gs = s.gs.clone();
    let said = |b: &'static str| {
        let gs = gs.clone();
        move |_: &Harness| gs.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == text(b)))
    };
    frames_until(h, "his message", said("Got work."));
    let from = |b: &str| gs.replica().commlink().messages.values().find(|m| m.body == text(b)).unwrap().from.clone();
    assert_ne!(from("Got work."), anna);
    // As her: picked in the field's row.
    let field = h.settled(|h| h.find_text("Write a message")).expect("the field");
    let sender = h.texts.iter().filter(|(t, r)| t == "Fixer" && r.left() > field.right() && (r.center().y - field.center().y).abs() < 8.0).map(|x| x.1).next().unwrap_or_else(|| panic!("who writes, right of the field: {:?}", h.on_screen()));
    h.click_at(sender.center());
    h.frames(3);
    h.type_text(&gs.replica().commlink().name(&anna));
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    h.type_text("What kind?");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(h, "hers", said("What kind?"));
    assert_eq!(from("What kind?"), anna);
    // Someone joins, by the members' list.
    h.frames(3);
    let at = egui::Id::new("comm_members");
    let r = h.ctx.read_response(at).expect("the members").rect;
    h.click_at(r.center());
    h.frames(3);
    h.type_text("Tailor");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(h, "three of them", |_| gs.try_replica().is_some_and(|r| r.commlink().threads[&t].members.len() == 3));
    let again = h.ctx.read_response(at).expect("the members").rect;
    assert_eq!(again.width(), r.width());
}

/// A Matrix icon on the sheet is the character's picture on everyone's
/// commlink; reference art goes to those who see the sheet only.
#[test]
fn a_matrix_icon_reaches_the_other_players() {
    use chummer_core::command::Command;
    let mut s = Scene::new(ThemeKind::Dark);
    let px = |c: u8| crate::canvas::images::import_rgba(40, 40, &[c, 90, 200, 255].repeat(1600)).unwrap();
    let (icon, art) = (px(10), px(250));
    s.anna.frames(3);
    let doc = s.anna.app.views[0].doc_mut();
    assert!(doc.set(Command::SetMatrixIcon { picture: Some(icon.clone()) }) && doc.set(Command::AddPicture { picture: art.clone() }));
    let (bob, anna) = (s.bob.clone(), s.anna_pc.clone());
    frames_until(&mut s.anna, "her icon at Bob's", |_| bob.try_replica().is_some_and(|r| r.commlink().people.get(&anna).is_some_and(|p| p.portrait.as_ref() == Some(&icon))));
    // The server has both; Bob may fetch the one he sees.
    let rt = s.anna.app.online.handle();
    let get = |id: &chummer_core::blob::BlobId| {
        let (token, _) = rt.block_on(s.bob.blob_token()).unwrap();
        let url = format!("{}/blob/{}/{id}", s.bob.server().as_str(), s.bob.campaign_id());
        rt.block_on(reqwest::Client::new().get(url).bearer_auth(token).send()).unwrap().status().as_u16()
    };
    let hub = s._server.campaigns().into_iter().next().unwrap();
    frames_until(&mut s.anna, "the uploads", |_| hub.has_blob(&icon.id) && hub.has_blob(&art.id));
    assert_eq!((get(&icon.id), get(&art.id)), (200, 404));
}

/// The pictures for a look by eye (`CHUMMER_SHOTS` names the folder; else
/// nothing is done).
#[test]
fn shots_commlink() {
    if std::env::var_os("CHUMMER_SHOTS").is_none() {
        return;
    }
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut s = Scene::new(kind);
        let (anna, bob) = (s.anna_pc.clone(), s.bob_pc.clone());
        let new = |members: Vec<Who>, title: &str, shared| CommChange::NewThread { title: title.into(), members, shared };
        let named = |n: &str| Who::Named(n.to_owned());
        s.gm.frames(4);
        s.gm.shot(&format!("{tag}-gm-empty"));
        // A long one with a date, a direct one with a picture, a payment
        // and a file, a group with a long name, one being prepared.
        s.gm(new(vec![anna.clone().into(), named("Mr. Johnson")], "", true));
        s.gm(new(vec![anna.clone().into(), bob.clone().into(), named("Professor Maximiliana Featherstonehaugh-Montgomery"), named("Dispatcher")], "The warehouse on the far side of the river, and who pays for it", true));
        s.gm(new(vec![anna.clone().into(), named("Old Friend")], "", false));
        let (direct, group, old) = (s.thread(ThreadKind::Direct, "Mr. Johnson"), s.thread(ThreadKind::Group, "Dispatcher"), s.thread(ThreadKind::Direct, "Old Friend"));
        let line = |w: Who, d: Option<&str>, t: &str| Pasted { from: w, game_date: d.map(Into::into), body: text(t) };
        let (d1, d2) = ("Week 12, 2080 (21 Mar), 22:10", "Week 13, 2080 (28 Mar), 08:45");
        let j = || named("Mr. Johnson");
        let a = || Who::Is(anna.clone());
        s.gm(CommChange::SendMany { thread: direct, before: None, lines: vec![
            line(j(), Some(d1), "Good evening. I am told you find things that do not want to be found."),
            line(j(), Some(d1), "Are you free this week?"),
            line(a(), Some(d1), "Depends on the thing."),
            line(j(), Some(d2), "A case. Grey, about this wide, no markings. It left the airport on Friday in the wrong van, and the people who have it do not know yet what it is worth. I would like it back before they do.\n\nHalf now, half when it is on my desk."),
            line(a(), Some(d2), "How wide is “this wide”?"),
        ] });
        let rgba: Vec<u8> = (0..320 * 200).flat_map(|i| { let (x, y) = (i % 320, i / 320); [(x * 255 / 320) as u8, (y * 255 / 200) as u8, if (x / 20 + y / 20) % 2 == 0 { 200 } else { 120 }, 255] }).collect();
        let picture = crate::canvas::images::import_rgba(320, 200, &rgba).unwrap();
        let face = crate::canvas::images::import_rgba(200, 200, &rgba[..200 * 200 * 4]).unwrap();
        let file = chummer_core::blob::Store::user().unwrap().put(&[7u8; 48_000]).unwrap();
        let from = |who: Who, body: Body, thread: ThreadId, date: &str| CommChange::Send { thread: Some(thread), to: None, from: who, body, before: None, game_date: Some(date.to_owned()), move_money: false };
        s.gm(from(j(), Body::Photo { picture: picture.clone(), caption: "Like this one.".into() }, direct, d2));
        s.gm(from(j(), Body::Transfer { amount: 12_500, to: anna.clone(), note: "The first half".into() }, direct, d2));
        s.gm(from(j(), Body::File { blob: file, name: "flight-manifest-and-crew-list-final-v3.pdf".into(), size: 48_000 }, direct, d2));
        s.gm(from(a(), text("Fine."), direct, d2));
        let johnson = s.gs.replica().commlink().people.values().find(|p| p.name == "Mr. Johnson").unwrap().id.clone();
        s.gm(CommChange::EditPerson { id: johnson, change: chummer_sync::commlink::PersonChange::Portrait(Some(face)) });
        let who = [named("Dispatcher"), a(), Who::Is(bob.clone()), named("Professor Maximiliana Featherstonehaugh-Montgomery")];
        s.gm(CommChange::SendMany { thread: group, before: None, lines: (0..120).map(|i| line(who[(i / 2 + i / 7) % 4].clone(), Some(&format!("Week {}, 2080 (day {}), {:02}:{:02}", 10 + i / 40, i / 40, 9 + (i % 40) / 4, (i * 7) % 60)), ["Van 4 is at the gate.", "Copy.", "The night shift changes at ten, the dogs an hour later. Nobody walks the north fence when it rains.", "Did anyone feed the dogs?"][i % 4])).collect() });
        s.gm(CommChange::SendMany { thread: old, before: None, lines: vec![line(named("Old Friend"), Some("Week 2, 2079, 03:15"), "You said you would never come back here."), line(a(), Some("Week 2, 2079, 03:20"), "I remember nothing of that.")] });
        s.gm(CommChange::say(PARTY, bob.clone(), text("Dinner first.")));
        let (h, hp) = (&mut s.gm, &mut s.anna);
        let sa = s.a.clone();
        frames_until(hp, "all at Anna's", |_| sa.try_replica().is_some_and(|r| r.commlink().messages.len() == 130));
        let nav = hp.settled(|h| h.find_text("Commlink")).expect("the page");
        hp.click_at(nav.center());
        let sizes = [("wide", Vec2::new(1500.0, 950.0), 1.0), ("900", Vec2::new(900.0, 800.0), 1.0), ("narrow", Vec2::new(700.0, 800.0), 1.0), ("wide-150", Vec2::new(1280.0, 800.0), 1.5)];
        let click = |h: &mut Harness, back: &str, row: &str| {
            if h.find_where(|t| t.starts_with(row)).is_none() {
                h.click_text(back);
                h.frames(3);
            }
            h.click_where(row, |t| t.starts_with(row));
            h.frames(20);
        };
        let back = crate::workspace::icons::ARROW_LEFT;
        for (size, v, zoom) in sizes {
            for (who, h) in [("player", &mut *hp), ("gm", &mut *h)] {
                h.ctx.set_zoom_factor(zoom);
                h.size = v;
                h.frames(6);
                if h.find_text(back).is_some() {
                    h.click_text(back);
                    h.frames(3);
                }
                h.shot(&format!("{tag}-{who}-{size}-list"));
                click(h, back, "Mr. Johnson");
                std::thread::sleep(std::time::Duration::from_millis(400));
                h.frames(10);
                h.shot(&format!("{tag}-{who}-{size}-direct"));
                click(h, back, "The ware");
                h.shot(&format!("{tag}-{who}-{size}-group"));
                if who == "gm" {
                    click(h, back, "Old F");
                    h.shot(&format!("{tag}-{who}-{size}-unseen"));
                }
            }
        }
        for h in [&mut *h, &mut *hp] {
            h.ctx.set_zoom_factor(1.0);
            h.size = Vec2::new(1280.0, 850.0);
            h.frames(5);
        }
        // The members' and the sender's lists.
        click(h, back, "The ware");
        for id in ["comm_members", "comm_sender"] {
            let r = h.ctx.read_response(egui::Id::new(id)).expect("in the row").rect;
            h.click_at(r.center());
            h.frames(5);
            h.shot(&format!("{tag}-gm-{id}"));
            h.key(Key::Escape, Modifiers::NONE);
            h.frames(3);
        }
        // The GM at work: writing into the past, the dialogs.
        click(h, back, "Mr. Johnson");
        h.app.status = None;
        h.frames(3);
        let at = h.find_text("Fine.").unwrap().center();
        let right = |h: &mut Harness, at: Pos2| {
            let b = |pressed| Event::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
            h.frame(vec![Event::PointerMoved(at)]);
            h.frame(vec![b(true)]);
            h.frame(vec![b(false)]);
            h.frames(3);
        };
        right(h, at);
        h.shot(&format!("{tag}-gm-menu"));
        h.click_text("Write before this");
        h.frames(3);
        h.click_text(crate::workspace::icons::CALENDAR_BLANK);
        h.settled(|h| h.find_text("Day")).unwrap_or_else(|| panic!("the date's popup: {:?}", h.on_screen()));
        h.shot(&format!("{tag}-gm-date"));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(2);
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(3);
        for (entry, name, typed) in [("Names and pictures…", "about", ""), ("Paste a conversation…", "paste", "Mr. Johnson: Is this still your number?\nMunin: Who asks?\nA friend of a friend: He does.\n[Week 14, 2080, 09:30]\nMr. Johnson: Good morning.")] {
            h.click_text(crate::workspace::icons::DOTS_THREE_VERTICAL);
            h.frames(3);
            h.click_text(entry);
            h.frames(5);
            if !typed.is_empty() {
                h.type_text(typed);
                h.frames(3);
            }
            h.shot(&format!("{tag}-gm-{name}"));
            h.key(Key::Escape, Modifiers::NONE);
            h.frames(3);
        }
        click(h, back, "Old F");
        h.click_text("GM only");
        h.frames(3);
        h.shot(&format!("{tag}-gm-chip"));
        h.click_text("The players in it");
        h.frames(3);
        h.shot(&format!("{tag}-gm-show"));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(3);
        for (who, h) in [("player", &mut *hp), ("gm", &mut *h)] {
            click(h, back, "Mr. Johnson");
            h.click_text(crate::workspace::icons::PLUS);
            h.frames(3);
            h.shot(&format!("{tag}-{who}-plus"));
            h.click_text("Payment");
            h.frames(3);
            h.shot(&format!("{tag}-{who}-pay"));
            h.click_text("Cancel");
            h.frames(3);
            h.click_text("New");
            h.frames(5);
            h.shot(&format!("{tag}-{who}-new"));
            h.key(Key::Escape, Modifiers::NONE);
            h.frames(3);
        }
    }
}

/// The GM makes a critter of the campaign a player's pet, no file needed.
/// The link alone gives the player nothing; the GM's "Played by" does (not
/// for a hidden pet), and then they open it from their Pets.
#[test]
fn a_campaign_critter_becomes_a_players_pet() {
    campaign_pet(ThemeKind::Dark);
}

#[test]
#[ignore = "pictures"]
fn shots_campaign_pet_light() {
    campaign_pet(ThemeKind::Light);
}

fn campaign_pet(kind: ThemeKind) {
    use chummer_core::command::Command;
    use chummer_core::contacts::{self, ContactType};
    let mut s = Scene::new(kind);
    let tag = if kind == ThemeKind::Dark { "dark" } else { "light" };
    let Ident::Pc(pc) = s.anna_pc.clone() else { unreachable!() };
    let h = &mut s.gm;
    // (The server's copy of the campaign comes in first.)
    frames_until(h, "the players in the roster", |h| h.app.gm.as_ref().unwrap().campaign.members.iter().filter(|m| m.owner.is_some()).count() == 2);
    for _ in 0..40 {
        h.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let engine = h.app.engine.clone();
    let mut dog = chummer_core::character::Character::load(&fixture("Munin_Career.chum5")).unwrap();
    for (k, v) in [("iscritter", "True"), ("alias", "Biscuit"), ("metatype", "Dog"), ("metavariant", "")] {
        dog.doc.set_child_text(k, v);
    }
    let dog = chummer_core::command::restore(&chummer_core::command::snapshot(&dog)).unwrap();
    let m = chummer_core::campaign::Member::embedded(chummer_core::campaign::MemberKind::Critter, &dog);
    let mid = h.app.gm.as_mut().unwrap().add_member(m, dog, &engine);
    let id = crate::gm_screen::online::character_id(mid);
    let gs = s.gs.clone();
    frames_until(h, "the critter on the server", |_| gs.try_replica().is_some_and(|r| r.character(&id).is_some() && r.membership().is_some_and(|m| m.characters.iter().any(|c| c.id == id))));
    let owner = crate::gm_screen::online::member_id(&pc).unwrap();
    h.app.open_member(owner);
    h.app.home = None;
    h.size = WIDE;
    let vi = h.app.views.iter().position(|v| v.campaign_member == Some(owner)).unwrap();
    h.app.views[vi].doc_mut().apply(Command::AddContact { kind: ContactType::Pet }).unwrap();
    h.app.views[vi].ws_go(Section::Page(crate::view::Tab::Relationships));
    h.frames(6);
    h.click_where("the pets", |t| t.starts_with("Pets & Cohorts"));
    h.frames(4);
    h.click_text("No name");
    h.frames(4);
    h.click_text("Attach Character");
    h.frames(4);
    h.shot(&format!("{tag}-pet-menu"));
    h.click_text("Biscuit");
    frames_until(h, "linked", |h| h.find_text("Open Character").is_some());
    h.frames(6);
    h.shot(&format!("{tag}-pet-linked"));
    // Linked only: still the GM's. Hidden: the switch does nothing.
    let owned = |r: &chummer_sync::replica::Replica| r.membership().is_some_and(|m| m.characters.iter().any(|c| c.id == id && c.owner.is_some()));
    assert!(!owned(&gs.replica()));
    h.click_text("Hide from the player");
    frames_until(h, "hidden", |h| h.find_text("Reveal to the player").is_some());
    h.frames(3);
    h.click_text("The GM");
    h.frames(3);
    h.shot(&format!("{tag}-pet-hidden"));
    h.click_text("Anna");
    for _ in 0..30 {
        h.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(!owned(&gs.replica()), "a hidden pet stays the GM's");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(3);
    h.click_text("Reveal to the player");
    frames_until(h, "revealed", |h| h.find_text("Hide from the player").is_some());
    h.frames(3);
    h.click_text("The GM");
    h.frames(3);
    h.click_text("Anna");
    frames_until(h, "given", |_| gs.try_replica().is_some_and(|r| owned(&r)));
    h.frames(6);
    h.shot(&format!("{tag}-pet-given"));
    // Hers now, in her app too.
    let a = s.a.clone();
    let hp = &mut s.anna;
    let pet = |r: &chummer_sync::replica::Replica| r.character(&pc).and_then(|c| contacts::of_type(c, ContactType::Pet).first().and_then(|p| contacts::member_of(p)));
    frames_until(hp, "the pet and its critter", |_| a.try_replica().is_some_and(|r| r.character(&id).is_some() && pet(&r).as_deref() == Some(id.0.as_str())));
    hp.size = WIDE;
    hp.app.views[0].ws_go(Section::Page(crate::view::Tab::Relationships));
    hp.frames(6);
    hp.click_where("the pets", |t| t.starts_with("Pets & Cohorts"));
    hp.frames(4);
    hp.click_text("Biscuit");
    frames_until(hp, "its details", |h| h.find_text("Open Character").is_some());
    hp.shot(&format!("{tag}-pet-player"));
    hp.click_text("Open Character");
    hp.frames(6);
    assert!(hp.app.views.iter().any(|v| v.doc().player_key().is_some_and(|k| k.1 == id)), "it opens");
    frames_until(&mut s.gm, "the roster says whose", |h| h.app.gm.as_ref().unwrap().campaign.member(mid).is_some_and(|m| m.is_player()));
    s.gm.click_text("Anna");
    s.gm.frames(3);
    s.gm.click_text("The GM");
    let a = s.a.clone();
    frames_until(&mut s.gm, "taken back", |_| a.try_replica().is_some_and(|r| r.character(&id).is_none()));
}
