//! Commlinks: who sees which thread, what only the GM may do (speak as
//! anyone, write into the past, edit, prepare unseen), unread counts, the
//! wallet, files of delta.11; then end to end on a server.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chummer_core::blob::{BlobId, BlobRef};
use chummer_core::character::Character;
use chummer_core::command;
use chummer_core::engine::Engine;
use chummer_net::client::Connection;
use chummer_net::invite::{CampaignId, InviteLink, ServerUrl};
use chummer_net::wire::ServerRequest;
use chummer_net::{EndpointId, SecretKey};
use chummer_sync::commlink::{Moved, Place, split_date, Body, Campaign, CommChange, CommCopies, CommOp, CommReply, CommStore, Ident, Message, MessageChange, Pasted, PersonChange, ThreadChange, ThreadId, ThreadKind, Viewer, Who, PARTY};
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::server::Server;
use chummer_sync::{CharacterId, PlayerConfig, PlayerSession, SyncMode};

/// A campaign of characters with nuyen, by hand.
#[derive(Default)]
struct Fake {
    pcs: Vec<CharacterId>,
    nuyen: BTreeMap<CharacterId, f64>,
    refuses_gain: BTreeSet<CharacterId>,
    closed: BTreeSet<CharacterId>,
    dates: BTreeMap<CharacterId, String>,
    /// Characters the GM holds (no player).
    held: BTreeSet<CharacterId>,
}

impl Campaign for Fake {
    fn pcs(&self) -> Vec<CharacterId> {
        self.pcs.clone()
    }
    fn characters(&self) -> Vec<CharacterId> {
        self.pcs.iter().chain(&self.held).cloned().collect()
    }
    fn nuyen(&self, c: &CharacterId) -> Option<f64> {
        self.nuyen.get(c).copied()
    }
    fn name(&self, c: &CharacterId) -> String {
        c.to_string()
    }
    fn ledger(&mut self, c: &CharacterId, gain: bool, amount: u64, _: &str) -> Result<(), String> {
        if gain && self.refuses_gain.contains(c) {
            return Err("the sheet refused it".into());
        }
        *self.nuyen.entry(c.clone()).or_default() += if gain { amount as f64 } else { -(amount as f64) };
        Ok(())
    }
    fn can_book(&self, c: &CharacterId) -> bool {
        !self.closed.contains(c)
    }
    fn game_date(&self, c: &CharacterId) -> Option<String> {
        self.dates.get(c).cloned()
    }
}

fn id() -> EndpointId {
    SecretKey::generate().public()
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-comm-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn text(s: &str) -> Body {
    Body::Text(s.into())
}

fn named(s: &str) -> Who {
    Who::Named(s.into())
}

/// A store, three players (with their characters and apps) and the GM.
struct Table {
    st: CommStore,
    camp: Fake,
    dir: PathBuf,
    ids: [EndpointId; 4],
    apps: [CommCopies; 4],
    n: u64,
}

const ANNA: usize = 0;
const BOB: usize = 1;
const CAROL: usize = 2;
const GM: usize = 3;

fn ch(i: usize) -> CharacterId {
    CharacterId::new(["anna", "bob", "carol"][i])
}

fn pc(i: usize) -> Ident {
    Ident::Pc(ch(i))
}

impl Table {
    fn new(name: &str) -> Table {
        let dir = tmp(name);
        let mut camp = Fake { pcs: (0..3).map(ch).collect(), ..Default::default() };
        camp.nuyen.insert(ch(ANNA), 1000.0);
        camp.nuyen.insert(ch(BOB), 0.0);
        Table { st: CommStore::open(&dir.join("commlink.json")), camp, dir, ids: std::array::from_fn(|_| id()), apps: Default::default(), n: 0 }
    }

    fn viewer(who: usize) -> Viewer {
        if who == GM {
            Viewer { gm: true, mine: BTreeSet::new() }
        } else {
            Viewer { gm: false, mine: [ch(who)].into() }
        }
    }

    /// What the server sends `who` now, taken by their app.
    fn sync(&mut self, who: usize) -> CommReply {
        let r = self.st.outgoing(self.ids[who], &Table::viewer(who), &self.camp);
        self.apps[who].take(&r);
        r
    }

    fn sync_all(&mut self) {
        for i in 0..4 {
            self.sync(i);
        }
    }

    /// `who` asks for `change`; everyone gets what it did.
    fn ask(&mut self, who: usize, change: CommChange) -> Result<(), String> {
        self.n += 1;
        let ops = vec![CommOp { op: self.n, change }];
        let now = self.n as i64 * 1000;
        let (r, changed) = self.st.apply(self.ids[who], &Table::viewer(who), ops, &mut self.camp, now);
        self.sync_all();
        match r.refused.into_iter().next() {
            Some((_, e)) => {
                assert!(!changed, "a refused change changes nothing");
                Err(e)
            }
            None => Ok(()),
        }
    }

    /// The texts of a thread as `who`'s app shows them.
    fn texts(&self, who: usize, t: ThreadId) -> Vec<String> {
        self.apps[who].thread_messages(t).iter().map(|m| if let Body::Text(t) = &m.body { t.clone() } else { format!("{:?}", m.body) }).collect()
    }

    fn find(&self, s: &str) -> Message {
        self.st.messages().find(|m| m.body == text(s)).unwrap_or_else(|| panic!("no message {s:?}")).clone()
    }

    fn person(&self, name: &str) -> Ident {
        self.apps[GM].people.values().find(|p| p.name == name).unwrap_or_else(|| panic!("nobody called {name}")).id.clone()
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn past(t: ThreadId, from: Ident, body: Body, before: u64) -> CommChange {
    CommChange::Send { thread: Some(t), to: None, from: from.into(), body, before: Some(before), game_date: None, move_money: false }
}

#[test]
fn who_sees_and_writes_what() {
    let mut t = Table::new("sees");
    // Anna to Bob, directly: Carol never sees it; the GM does.
    t.ask(ANNA, CommChange::say_to(pc(BOB), pc(ANNA), text("Meet me at the docks"))).unwrap();
    let direct = t.find("Meet me at the docks").thread;
    for (who, sees) in [(ANNA, true), (BOB, true), (CAROL, false), (GM, true)] {
        assert_eq!(t.apps[who].threads.contains_key(&direct) && !t.texts(who, direct).is_empty(), sees, "{who}");
    }
    // The party's: everyone. A name typed is a new person, once.
    t.ask(BOB, CommChange::say(PARTY, pc(BOB), text("Party line"))).unwrap();
    assert!((0..4).all(|w| t.texts(w, PARTY) == ["Party line"]));
    t.ask(ANNA, CommChange::say_to(named("Fixer"), pc(ANNA), text("Got work?"))).unwrap();
    t.ask(CAROL, CommChange::say_to(named(" fixer "), pc(CAROL), text("Me too"))).unwrap();
    assert_eq!(t.apps[GM].people.values().filter(|p| p.name.eq_ignore_ascii_case("fixer")).count(), 1);
    assert!(!t.apps[BOB].people.values().any(|p| p.name == "Fixer"), "Bob never met them");
    // A character the GM holds: written to by those it has met, read by
    // the GM.
    let held = Ident::Pc(CharacterId::new("held"));
    t.camp.held.insert(CharacterId::new("held"));
    assert!(t.ask(ANNA, CommChange::say_to(held.clone(), pc(ANNA), text("Hello runner"))).is_err());
    t.ask(GM, CommChange::say_to(pc(ANNA), held.clone(), text("We should meet"))).unwrap();
    t.ask(ANNA, CommChange::say_to(held, pc(ANNA), text("Hello runner"))).unwrap();
    assert!(!t.texts(GM, t.find("Hello runner").thread).is_empty());
    // A thread of one's own characters or with one of them; no other's.
    t.ask(ANNA, CommChange::NewThread { title: "Split".into(), members: vec![pc(ANNA).into(), pc(CAROL).into(), named("Fixer")], shared: true }).unwrap();
    assert!(t.apps[CAROL].threads.values().any(|x| x.title == "Split" && x.kind == ThreadKind::Group));
    assert!(t.ask(ANNA, CommChange::NewThread { title: "Not mine".into(), members: vec![pc(BOB).into(), pc(CAROL).into()], shared: true }).is_err());
    // A resent op is taken once.
    let (r, changed) = t.st.apply(t.ids[BOB], &Table::viewer(BOB), vec![CommOp { op: 2, change: CommChange::say(PARTY, pc(BOB), text("Party line")) }], &mut t.camp, 99);
    assert!(!changed && r.acked == vec![2]);
    // The in-game date: the sender's calendar's, else a member's.
    t.camp.dates.insert(ch(ANNA), "Week 11, 2080 (Mar 11)".into());
    t.ask(ANNA, CommChange::say(PARTY, pc(ANNA), text("Dated"))).unwrap();
    t.ask(GM, CommChange::say_to(pc(ANNA), t.person("Fixer"), text("An offer"))).unwrap();
    assert!(["Dated", "An offer"].iter().all(|m| t.find(m).game_date.as_deref() == Some("Week 11, 2080 (Mar 11)")));
    // Kept across a restart.
    let st = CommStore::open(&t.dir.join("commlink.json"));
    assert!(st.messages().any(|m| m.body == text("Meet me at the docks")) && st.threads().any(|t| t.title == "Split"));
    // Taken out of a thread: it is gone from their app.
    let split = t.apps[GM].threads.values().find(|x| x.title == "Split").unwrap().id;
    t.ask(GM, CommChange::EditThread { id: split, change: ThreadChange::Members(vec![pc(ANNA).into(), named("Fixer")]) }).unwrap();
    assert!(!t.apps[CAROL].threads.contains_key(&split) && t.apps[ANNA].threads.contains_key(&split));
}

#[test]
fn a_player_cannot_do_what_is_the_gms() {
    let mut t = Table::new("refused");
    t.ask(BOB, CommChange::say(PARTY, pc(BOB), text("Mine"))).unwrap();
    t.ask(ANNA, CommChange::say_to(named("Fixer"), pc(ANNA), text("Work?"))).unwrap();
    let (m, th, fixer) = (t.find("Mine").id, t.find("Work?").thread, t.person("Fixer"));
    let line = || Pasted { from: pc(BOB).into(), game_date: None, body: text("x") };
    let mine = |body, before, date: Option<&str>| CommChange::Send { thread: Some(PARTY), to: None, from: pc(BOB).into(), body, before, game_date: date.map(Into::into), move_money: false };
    let refused = [
        // As someone else, by any way of naming them.
        CommChange::say(PARTY, pc(ANNA), text("I am Anna")),
        CommChange::Send { thread: Some(PARTY), to: None, from: named("anna"), body: text("I am Anna"), before: None, game_date: None, move_money: false },
        CommChange::say_to(pc(BOB), fixer.clone(), text("I am the fixer")),
        // In a thread they do not see, or to someone they cannot know.
        CommChange::say(th, pc(BOB), text("peek")),
        CommChange::say_to(fixer.clone(), pc(BOB), text("a guessed number")),
        // At a chosen place or date.
        mine(text("earlier"), Some(m), None),
        mine(text("dated"), None, Some("Mar 1, 2080")),
        mine(Body::Removed, None, None),
        // Every edit, their own message's too.
        CommChange::SendMany { thread: PARTY, before: None, lines: vec![line()] },
        CommChange::EditMessage { id: m, change: MessageChange::Body(text("other")) },
        CommChange::EditMessage { id: m, change: MessageChange::From(pc(ANNA).into()) },
        CommChange::EditMessage { id: m, change: MessageChange::Date(Some("Mar 1".into())) },
        CommChange::EditMessage { id: m, change: MessageChange::Before(None) },
        CommChange::RemoveMessage { id: m },
        CommChange::EditThread { id: PARTY, change: ThreadChange::Title("Ours".into()) },
        CommChange::EditThread { id: th, change: ThreadChange::Members(vec![pc(BOB).into(), pc(ANNA).into()]) },
        CommChange::EditThread { id: th, change: ThreadChange::Shared { on: false, notify: false } },
        CommChange::RemoveThread { id: th },
        CommChange::EditPerson { id: fixer, change: PersonChange::Name("Rat".into()) },
        CommChange::EditPerson { id: pc(BOB), change: PersonChange::Portrait(None) },
        CommChange::NewThread { title: "Hidden".into(), members: vec![pc(BOB).into(), named("Someone")], shared: false },
    ];
    let before: Vec<Message> = t.st.messages().cloned().collect();
    let (threads, people) = (t.st.threads().cloned().collect::<Vec<_>>(), t.apps[GM].people.clone());
    for c in refused {
        let what = format!("{c:?}");
        assert!(t.ask(BOB, c).is_err(), "{what}");
    }
    assert_eq!(t.st.messages().cloned().collect::<Vec<_>>(), before);
    assert_eq!(t.st.threads().cloned().collect::<Vec<_>>(), threads);
    assert_eq!(t.apps[GM].people, people, "a refused change leaves nobody behind");
    // A character's picture is their sheet's: not even the GM's to set here.
    assert!(t.ask(GM, CommChange::EditPerson { id: pc(BOB), change: PersonChange::Portrait(None) }).is_err());
}

#[test]
fn an_unshared_thread_and_the_gms_hand_never_reach_a_player() {
    let mut t = Table::new("unseen");
    t.sync_all();
    t.ask(GM, CommChange::NewThread { title: String::new(), members: vec![pc(ANNA).into(), named("Old Friend")], shared: false }).unwrap();
    let old = t.person("Old Friend");
    let th = t.apps[GM].threads.values().find(|x| x.kind == ThreadKind::Direct).unwrap().id;
    let line = |w: &Who, s: &str| Pasted { from: w.clone(), game_date: Some("Mar 1, 2079, 22:10".into()), body: text(s) };
    let (a, o) = (Who::Is(pc(ANNA)), Who::Is(old.clone()));
    t.ask(GM, CommChange::SendMany { thread: th, before: None, lines: vec![line(&a, "Remember me?"), line(&o, "Who is this?"), line(&a, "Anna")] }).unwrap();
    // A picture in it, a portrait of him.
    let (pic, face) = (BlobId::of(b"photo"), BlobId::of(b"face"));
    let r = |id: &BlobId| BlobRef { id: id.clone(), width: 4, height: 3 };
    t.ask(GM, CommChange::say(th, old.clone(), Body::Photo { picture: r(&pic), caption: String::new() })).unwrap();
    t.ask(GM, CommChange::EditPerson { id: old.clone(), change: PersonChange::Portrait(Some(r(&face))) }).unwrap();
    // Nothing of it at Anna's app: no thread, message, name or picture.
    let anna = Table::viewer(ANNA);
    let nothing = |t: &Table| {
        let a = &t.apps[ANNA];
        !a.threads.contains_key(&th) && !a.messages.values().any(|m| m.thread == th) && !a.people.contains_key(&old) && !t.st.may_fetch(&anna, &pic, &t.camp) && !t.st.may_fetch(&anna, &face, &t.camp)
    };
    assert!(nothing(&t));
    // Joining again (all is sent anew) neither.
    t.st.forget(&t.ids[ANNA]);
    assert!(t.sync(ANNA).whole && nothing(&t));
    // Nor of a character the GM keeps, though she sends its id: no thread
    // with it, no name.
    let boss = Ident::Pc(CharacterId("the-boss".into()));
    t.camp.held.insert(CharacterId("the-boss".into()));
    assert!(t.ask(ANNA, CommChange::say_to(boss.clone(), pc(ANNA), text("?"))).is_err());
    assert!(t.ask(ANNA, CommChange::NewThread { title: String::new(), members: vec![pc(ANNA).into(), boss.clone().into()], shared: true }).is_err());
    assert!(!t.apps[ANNA].people.contains_key(&boss) && !t.apps[GM].threads.values().any(|x| x.members.contains(&boss)));
    // She may not write in it; writing to him starts a talk of its own.
    assert!(t.ask(ANNA, CommChange::say(th, pc(ANNA), text("?"))).is_err());
    t.ask(ANNA, CommChange::say_to(named("Old Friend"), pc(ANNA), text("New here"))).unwrap();
    let own = t.find("New here").thread;
    assert_ne!(own, th);
    // Shared: one thread, the prepared part first, whole and in order;
    // nothing marks the GM's hand, nothing counts as unread.
    t.ask(GM, CommChange::EditThread { id: th, change: ThreadChange::Shared { on: true, notify: false } }).unwrap();
    let shown = t.apps[ANNA].thread_messages(own);
    assert_eq!(shown.len(), 5);
    assert_eq!(t.texts(ANNA, own)[..3], ["Remember me?", "Who is this?", "Anna"]);
    assert_eq!(t.texts(ANNA, own)[4], "New here");
    assert_eq!(t.texts(GM, own), t.texts(ANNA, own));
    assert!(!t.apps[GM].threads.contains_key(&th));
    assert!(shown.iter().all(|m| m.author.is_none() && !m.written_by_gm));
    assert_eq!(t.apps[ANNA].unread(own), 0);
    assert!(t.st.may_fetch(&anna, &pic, &t.camp) && t.st.may_fetch(&anna, &face, &t.camp));
    assert!(!t.st.may_fetch(&Table::viewer(BOB), &pic, &t.camp));
    // The GM's app does see who wrote what.
    let gm = &t.apps[GM];
    assert!(gm.thread_messages(own).iter().take(4).all(|m| m.written_by_gm && m.author == Some(t.ids[GM])));
    assert!(gm.thread_messages(own).last().is_some_and(|m| !m.written_by_gm && m.author == Some(t.ids[ANNA])));
    // Taken back: gone. Shared again as news: one unread.
    t.ask(GM, CommChange::EditThread { id: own, change: ThreadChange::Shared { on: false, notify: false } }).unwrap();
    assert!(!t.apps[ANNA].threads.contains_key(&own) && !t.apps[ANNA].messages.values().any(|m| m.thread == own));
    t.ask(GM, CommChange::EditThread { id: own, change: ThreadChange::Shared { on: true, notify: true } }).unwrap();
    assert_eq!((t.apps[ANNA].unread(own), t.texts(ANNA, own).len()), (1, 5));
}

#[test]
fn the_gm_writes_into_the_past_and_edits() {
    let mut t = Table::new("past");
    for s in ["one", "four"] {
        t.ask(BOB, CommChange::say(PARTY, pc(BOB), text(s))).unwrap();
    }
    assert_eq!(t.apps[ANNA].unread(PARTY), 2);
    assert_eq!(t.apps[BOB].unread(PARTY), 0, "his own");
    let anna = t.ids[ANNA];
    let read = |t: &mut Table| {
        t.apps[ANNA].read(PARTY);
        let ops = t.apps[ANNA].outbox().to_vec();
        assert_eq!(t.apps[ANNA].unread(PARTY), 0, "at once");
        let r = t.st.apply(anna, &Table::viewer(ANNA), ops, &mut t.camp, 0).0;
        t.apps[ANNA].take(&r);
        t.sync(ANNA);
    };
    read(&mut t);
    // Two before "four", as Anna and as Bob: in place, as old as their
    // neighbour, unread nowhere.
    let four = t.find("four").id;
    t.ask(GM, past(PARTY, pc(ANNA), text("two"), four)).unwrap();
    t.ask(GM, past(PARTY, pc(BOB), text("three"), four)).unwrap();
    for who in 0..4 {
        assert_eq!(t.texts(who, PARTY), ["one", "two", "three", "four"], "{who}");
        assert_eq!(t.apps[who].unread(PARTY), if who == CAROL || who == GM { 2 } else { 0 }, "{who}");
    }
    assert_eq!(t.find("two").at, t.find("one").at);
    assert!(t.st.messages().all(|m| m.author.is_some()));
    // Live as a player's character: news to the others, not to the player.
    t.ask(GM, CommChange::say(PARTY, pc(ANNA), text("five"))).unwrap();
    assert_eq!((t.apps[ANNA].unread(PARTY), t.apps[CAROL].unread(PARTY)), (0, 3));
    // Many times at one place: places run out and are dealt anew.
    for k in 0..60 {
        let first = t.st.messages().filter(|m| m.thread == PARTY).min_by_key(|m| m.pos).unwrap().id;
        let second = t.apps[GM].thread_messages(PARTY)[1].id;
        t.ask(GM, past(PARTY, pc(BOB), text(&format!("squeezed {k}")), if k % 2 == 0 { second } else { first })).unwrap();
    }
    assert_eq!(t.texts(ANNA, PARTY), t.texts(GM, PARTY));
    assert_eq!(t.texts(CAROL, PARTY).len(), 65);
    // Edits: text, sender, date, place; none counts as unread.
    let two = t.find("two").id;
    let edit = |change| CommChange::EditMessage { id: two, change };
    t.ask(GM, edit(MessageChange::Body(text("deux")))).unwrap();
    t.ask(GM, edit(MessageChange::From(named("Passer-by")))).unwrap();
    t.ask(GM, edit(MessageChange::Date(Some("Mar 2, 2080, 9:05".into())))).unwrap();
    t.ask(GM, edit(MessageChange::Before(None))).unwrap();
    let m = t.apps[ANNA].messages[&two].clone();
    assert_eq!((m.body, m.game_date.as_deref()), (text("deux"), Some("Mar 2, 2080, 9:05")));
    assert_eq!(t.texts(ANNA, PARTY).last().unwrap(), "deux");
    assert_eq!(t.apps[ANNA].name(&m.from), "Passer-by", "a new person, in the thread");
    assert!(t.apps[ANNA].threads[&PARTY].members.contains(&m.from));
    assert_eq!(t.apps[ANNA].unread(PARTY), 0);
    // Several at once, both sides' messages, to one place and new dates;
    // they keep their order, and it is all or nothing.
    let ids: Vec<u64> = t.apps[GM].thread_messages(PARTY).iter().map(|m| m.id).collect();
    let tail: Vec<u64> = ids[ids.len() - 3..].to_vec();
    let moved = |id: u64, place, d: &str| Moved { id, place, game_date: Some(d.into()), at: None };
    let moves: Vec<Moved> = tail.iter().map(|i| moved(*i, Place::Before(ids[1]), "Mar 1, 2080")).collect();
    let mut bad = moves.clone();
    bad.push(moved(9_999_999, Place::End, "Mar 1, 2080"));
    assert!(t.ask(GM, CommChange::MoveMessages { moves: bad }).is_err());
    assert!(t.ask(ANNA, CommChange::MoveMessages { moves: moves.clone() }).is_err(), "the GM's");
    assert_eq!(t.apps[ANNA].thread_messages(PARTY).iter().map(|m| m.id).collect::<Vec<_>>(), ids);
    t.ask(GM, CommChange::MoveMessages { moves }).unwrap();
    let now: Vec<u64> = t.apps[ANNA].thread_messages(PARTY).iter().map(|m| m.id).collect();
    assert_eq!((now[0], &now[1..4], now[4]), (ids[0], &tail[..], ids[1]));
    assert!(tail.iter().all(|i| t.apps[ANNA].messages[i].game_date.as_deref() == Some("Mar 1, 2080")));
    assert_eq!(t.apps[ANNA].unread(PARTY), 0, "nothing new to read");
    // Removed: gone from every app, also from one that joins later.
    t.ask(GM, CommChange::RemoveMessage { id: two }).unwrap();
    assert!((0..4).all(|w| !t.apps[w].messages.contains_key(&two)));
    t.st.forget(&anna);
    assert!(!t.sync(ANNA).messages.iter().any(|m| m.id == two));
    // A paste is all or nothing.
    let n = t.st.messages().count();
    let bad = vec![Pasted { from: named("New One"), game_date: None, body: text("fine") }, Pasted { from: pc(BOB).into(), game_date: None, body: text("  ") }];
    assert!(t.ask(GM, CommChange::SendMany { thread: PARTY, before: None, lines: bad }).is_err());
    assert_eq!(t.st.messages().count(), n);
    assert!(!t.apps[GM].people.values().any(|p| p.name == "New One"));
    // A thread removed is gone everywhere; the party's stays.
    t.ask(ANNA, CommChange::say_to(pc(BOB), pc(ANNA), text("direct"))).unwrap();
    let d = t.find("direct").thread;
    t.ask(GM, CommChange::RemoveThread { id: d }).unwrap();
    assert!((0..4).all(|w| !t.apps[w].threads.contains_key(&d) && !t.apps[w].messages.values().any(|m| m.thread == d)));
    assert!(t.ask(GM, CommChange::RemoveThread { id: PARTY }).is_err());
}

#[test]
fn payments_move_money_only_when_they_should() {
    let mut t = Table::new("wallet");
    t.ask(ANNA, CommChange::say_to(pc(BOB), pc(ANNA), text("The van"))).unwrap();
    let d = t.find("The van").thread;
    let pay = |amount, to: usize| Body::Transfer { amount, to: pc(to), note: "for the van".into() };
    let nuyen = |t: &Table| (t.camp.nuyen[&ch(ANNA)], t.camp.nuyen[&ch(BOB)]);
    // A player's: always, or refused.
    t.ask(ANNA, CommChange::say(d, pc(ANNA), pay(400, BOB))).unwrap();
    assert_eq!(nuyen(&t), (600.0, 400.0));
    assert!(t.ask(ANNA, CommChange::say(d, pc(ANNA), pay(5000, BOB))).unwrap_err().contains("not enough"));
    // (She cannot send one that is only a record: the money moves.)
    t.ask(ANNA, CommChange::Send { thread: Some(d), to: None, from: pc(ANNA).into(), body: pay(100, BOB), before: None, game_date: None, move_money: false }).unwrap();
    assert_eq!(nuyen(&t), (500.0, 500.0));
    // All or nothing.
    t.camp.closed.insert(ch(BOB));
    assert!(t.ask(ANNA, CommChange::say(d, pc(ANNA), pay(10, BOB))).is_err());
    t.camp.closed.clear();
    t.camp.refuses_gain.insert(ch(BOB));
    assert!(t.ask(ANNA, CommChange::say(d, pc(ANNA), pay(10, BOB))).unwrap_err().contains("receiving side"));
    t.camp.refuses_gain.clear();
    assert_eq!(nuyen(&t), (500.0, 500.0), "the expense taken back");
    // The GM's made-up ones: a record, however they are written.
    let first = t.find("The van").id;
    t.ask(GM, CommChange::say(d, pc(ANNA), pay(9000, BOB))).unwrap();
    t.ask(GM, past(d, pc(BOB), pay(200, ANNA), first)).unwrap();
    t.ask(GM, CommChange::SendMany { thread: d, before: None, lines: vec![Pasted { from: pc(BOB).into(), game_date: None, body: pay(50, ANNA) }] }).unwrap();
    t.ask(GM, CommChange::EditMessage { id: first, change: MessageChange::Body(pay(77, BOB)) }).unwrap();
    assert_eq!(nuyen(&t), (500.0, 500.0));
    // Asked to: it moves.
    t.ask(GM, CommChange::Send { thread: Some(d), to: None, from: pc(BOB).into(), body: pay(200, ANNA), before: Some(first), game_date: None, move_money: true }).unwrap();
    assert_eq!(nuyen(&t), (700.0, 300.0));
}

#[test]
fn a_date_and_its_time() {
    assert_eq!(split_date("Mar 1, 2079, 22:10"), ("Mar 1, 2079", Some("22:10")));
    assert_eq!(split_date("Week 12, 2072 (Mar 21)"), ("Week 12, 2072 (Mar 21)", None));
    assert_eq!(split_date("9:05"), ("", Some("9:05")));
    assert_eq!(split_date("ratio 2:50"), ("ratio", Some("2:50")));
    assert_eq!(split_date("29:05"), ("29:05", None));
    assert_eq!(split_date(""), ("", None));
}

/// A file delta.11 wrote: every conversation in the order it was shown,
/// what was held for want of a signal delivered (and unread), the read
/// marks kept.
#[test]
fn a_file_of_delta_11_loads() {
    let mut t = Table::new("old");
    let key = |i: usize| serde_json::to_value(t.ids[i]).unwrap();
    let msg = |id: u64, seq: u64, thread: u64, from: serde_json::Value, author: usize, at: i64, body: serde_json::Value, queued: bool| serde_json::json!({"id": id, "seq": seq, "thread": thread, "from": from, "author": key(author), "at": at, "game_date": null, "body": body, "queued": queued});
    let p = |c: &str| serde_json::json!({ "Pc": c });
    let file = serde_json::json!({
        "threads": [
            {"id": 1, "kind": "Party", "title": "Party", "members": []},
            {"id": 4, "kind": "Direct", "title": "", "members": [p("anna"), {"Npc": 3}]},
            {"id": 5, "kind": "Group", "title": "Split", "members": [p("anna"), p("bob")]},
        ],
        "npcs": [{"id": 3, "name": "Fixer", "portrait": null}, {"id": 6, "name": "Lone Wolf", "portrait": null}],
        "messages": [
            msg(1, 1, 1, p("bob"), BOB, 100, serde_json::json!({"Text": "first"}), false),
            // Held by Anna's dead commlink, its place by time in between.
            msg(2, 2, 1, p("anna"), ANNA, 200, serde_json::json!({"Text": "held"}), true),
            msg(3, 3, 1, p("bob"), BOB, 300, serde_json::json!({"Text": "last"}), false),
            msg(4, 4, 4, serde_json::json!({"Npc": 3}), GM, 310, serde_json::json!({"Transfer": {"amount": 500, "to": p("anna"), "note": "advance"}}), false),
        ],
        "next_seq": 9, "next_id": 7,
        "network": [["anna", "Jammed"]], "off": ["bob"],
        "read": [[key(BOB), 1, 3], [key(ANNA), 4, 4]],
    });
    let path = t.dir.join("commlink.json");
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    t.st = CommStore::open(&path);
    t.sync_all();
    for who in [ANNA, BOB, CAROL, GM] {
        assert_eq!(t.texts(who, PARTY), ["first", "held", "last"], "{who}");
    }
    assert_eq!((t.apps[BOB].unread(PARTY), t.apps[CAROL].unread(PARTY)), (1, 3), "the held one is new to Bob");
    assert_eq!((t.apps[ANNA].unread(4), t.apps[ANNA].messages[&4].body.clone()), (0, Body::Transfer { amount: 500, to: pc(ANNA), note: "advance".into() }));
    assert_eq!(t.apps[GM].people.len(), 5, "everyone, Lone Wolf without a thread too");
    assert!(t.apps[BOB].threads.values().any(|x| x.title == "Split" && x.shared));
    // Written again, and read again: the same.
    t.ask(GM, CommChange::say(PARTY, pc(BOB), text("more"))).unwrap();
    let before: Vec<Message> = t.st.messages().cloned().collect();
    let st = CommStore::open(&path);
    assert_eq!(st.messages().cloned().collect::<Vec<_>>(), before);
}

/// What delta.11's app kept of its view, with a message not sent yet:
/// read, and the message goes.
#[test]
fn an_app_of_delta_11_sends_what_it_had_left() {
    use serde::Serialize;
    #[derive(Serialize)]
    enum Change {
        Send { thread: Option<u64>, to: Option<Ident>, from: Ident, body: Body },
        SetNetwork { character: CharacterId, state: Option<Network> },
        Npc { name: String },
    }
    #[derive(Serialize)]
    enum Network {
        Jammed,
    }
    #[derive(Serialize)]
    struct Op {
        op: u64,
        change: Change,
    }
    #[derive(Serialize)]
    struct Old {
        threads: BTreeMap<u64, ()>,
        messages: BTreeMap<u64, ()>,
        npcs: BTreeMap<u64, String>,
        read: BTreeMap<u64, u64>,
        devices: BTreeMap<CharacterId, String>,
        names: BTreeMap<CharacterId, String>,
        pending: Vec<Op>,
        next_op: u64,
        rev: u64,
    }
    let old = Old {
        threads: BTreeMap::new(),
        messages: BTreeMap::new(),
        npcs: [(3, "Fixer".to_owned())].into(),
        read: [(1, 5)].into(),
        devices: [(ch(ANNA), "Ikon".to_owned())].into(),
        names: BTreeMap::new(),
        pending: vec![
            Op { op: 7, change: Change::Npc { name: "Rat".into() } },
            Op { op: 8, change: Change::Send { thread: Some(1), to: None, from: pc(ANNA), body: text("late") } },
            Op { op: 9, change: Change::SetNetwork { character: ch(ANNA), state: Some(Network::Jammed) } },
        ],
        next_op: 9,
        rev: 3,
    };
    let bytes = rmp_serde::to_vec_named(&old).unwrap();
    let mut c: CommCopies = rmp_serde::from_slice(&bytes).unwrap();
    c.upgrade();
    assert_eq!(c.outbox(), [CommOp { op: 8, change: CommChange::say(1, pc(ANNA), text("late")) }]);
}

// ----- end to end -----

fn engine(dir: &Path) -> Arc<Engine> {
    static BASE: OnceLock<()> = OnceLock::new();
    BASE.get_or_init(|| ());
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(Server::settings_dir(dir))).expect("settings"))
}

fn munin() -> Character {
    Character::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5")).unwrap()
}

async fn until(what: &str, mut f: impl FnMut() -> bool) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(90);
    while !f() {
        if Instant::now() > end {
            bail!("timed out waiting for {what}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

/// On a server: Anna pays Bob from her commlink (both ledgers), the GM
/// reads it, Carol is never sent it.
#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_on_a_server() -> Result<()> {
    let dir = tmp("e2e");
    let srv = dir.join("server");
    let server = Server::open(&srv, engine(&srv), Some("let-me-in".into()))?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url: ServerUrl = format!("http://{}", listener.local_addr()?).parse()?;
    tokio::spawn(server.clone().serve(listener, std::future::pending()));
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;
    let gm_key = SecretKey::generate();
    let (c, _) = Connection::connect(&url, &gm_key, tls).await?;
    c.server_request(ServerRequest::Claim { setup_key: "let-me-in".into(), name: "GM".into() }).await?;
    let campaign = CampaignId::random();
    c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Comm".into() }).await?;
    let session = |key: &SecretKey, name: &str, link: InviteLink| -> Result<PlayerSession> {
        let mut cfg = PlayerConfig::new(name, link);
        cfg.path = Some(dir.join(format!("{name}.replica")));
        Ok(PlayerSession::new(key.clone(), engine(&srv), cfg)?)
    };
    let gm = session(&gm_key, "GM", InviteLink { server: url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    let mut players = Vec::new();
    for (name, ch) in [("Anna", "anna"), ("Bob", "bob"), ("Carol", "carol")] {
        let cid = CharacterId::new(ch);
        gm.admin(AdminRequest::AddCharacter { id: cid.clone(), owner: None, snapshot: command::snapshot(&munin()) }).await.map_err(anyhow::Error::msg)?;
        let AdminReply::Invite { member, .. } = gm.admin(AdminRequest::CreateInvite { label: name.into(), assign: Some(cid.clone()), expires: None }).await.map_err(anyhow::Error::msg)? else { bail!("an invite") };
        let p = session(&SecretKey::generate(), name, InviteLink { server: url.clone(), campaign, member: Some(member) })?;
        assert_eq!(p.sync().await, SyncMode::Online);
        until("the character", || p.replica().character(&cid).is_some()).await?;
        players.push((p, cid));
    }
    let (anna, a) = &players[0];
    let (bob, b) = &players[1];
    let (carol, _) = &players[2];
    let before = (anna.replica().character(a).unwrap().nuyen, bob.replica().character(b).unwrap().nuyen);
    anna.edit_commlink(|c| c.queue(CommChange::say_to(Ident::Pc(b.clone()), Ident::Pc(a.clone()), text("Here"))));
    anna.sync().await;
    until("Bob's thread", || bob.replica().commlink().messages.values().any(|m| m.body == Body::Text("Here".into()))).await?;
    let thread = bob.replica().commlink().messages.values().find(|m| m.body == Body::Text("Here".into())).unwrap().thread;
    anna.edit_commlink(|c| c.queue(CommChange::say(thread, Ident::Pc(a.clone()), Body::Transfer { amount: 250, to: Ident::Pc(b.clone()), note: "the van".into() })));
    anna.sync().await;
    until("the ledgers", || anna.replica().character(a).map(|c| c.nuyen) == Some(before.0 - 250.0) && bob.replica().character(b).map(|c| c.nuyen) == Some(before.1 + 250.0)).await?;
    until("the GM reads it", || gm.replica().commlink().messages.values().any(|m| matches!(m.body, Body::Transfer { amount: 250, .. }))).await?;
    carol.sync().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!carol.replica().commlink().messages.values().any(|m| m.thread == thread), "Carol is never sent it");
    assert!(carol.replica().commlink().threads.contains_key(&PARTY), "the Party thread");
    for (p, _) in &players {
        p.close();
    }
    gm.close();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// The campaign's clock: the GM's alone; live messages get its date and
/// time; every app hears of it; it runs only while a GM is there.
#[test]
fn the_campaign_has_an_in_game_now() {
    use chummer_core::calendar::{day_number, stamp};
    use chummer_sync::commlink::ClockChange;
    let mut t = Table::new("clock");
    t.sync_all();
    assert!(t.apps[ANNA].clock().is_none());
    assert!(t.ask(GM, CommChange::Clock(ClockChange::Pass(60))).is_err(), "none to move yet");
    let at = day_number(2080, 3, 18).unwrap() * 86_400 + 19 * 3600 + 4 * 60;
    assert!(t.ask(ANNA, CommChange::Clock(ClockChange::Set(at))).is_err(), "the GM's");
    t.ask(GM, CommChange::Clock(ClockChange::Set(at))).unwrap();
    assert_eq!(t.apps[ANNA].game_now(), Some(at));
    t.ask(ANNA, CommChange::say(PARTY, pc(ANNA), text("live"))).unwrap();
    assert_eq!(t.find("live").game_date.as_deref(), Some("18 Mar 2080, 19:04"));
    // A date of its own stays; what is written into the past takes that day.
    t.ask(GM, CommChange::Clock(ClockChange::Pass(5 * 3600))).unwrap();
    t.ask(BOB, CommChange::say(PARTY, pc(BOB), text("late"))).unwrap();
    assert_eq!(t.find("late").game_date.as_deref(), Some("19 Mar 2080, 00:04"));
    // It runs with the GM (real time), and stands still without; the file
    // keeps it.
    let now = chummer_core::campaign::now_ms();
    assert!(t.st.gm_here(true, now) && !t.st.gm_here(true, now + 1));
    assert_eq!(t.st.game_now(now + 90_000), Some(at + 5 * 3600 + 90));
    assert!(t.st.gm_here(false, now + 90_000));
    let st = CommStore::open(&t.dir.join("commlink.json"));
    assert_eq!(st.game_now(now + 9_000_000).map(stamp).as_deref(), Some("19 Mar 2080, 00:05"));
    t.ask(GM, CommChange::Clock(ClockChange::Run(false))).unwrap();
    assert!(!t.st.gm_here(true, now) && !t.apps[GM].clock().unwrap().running);
    assert!(t.ask(GM, CommChange::Clock(ClockChange::Set(i64::MAX))).is_err());
    t.ask(GM, CommChange::Clock(ClockChange::Off)).unwrap();
    assert!(t.apps[CAROL].clock().is_none() && t.apps[CAROL].game_now().is_none());
}
