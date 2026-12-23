//! Bugs found by the randomised sync tests (`chaos.rs`), each reduced to
//! the smallest exchange that shows it.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use chummer_core::career::ManualExpense;
use chummer_core::character::Character;
use chummer_core::command::{self, Command};
use chummer_core::engine::Engine;
use chummer_net::invite::{CampaignId, Role};
use chummer_net::{EndpointId, SecretKey};
use chummer_sync::msg::{ClientMessage, ServerMessage};
use chummer_sync::{Authority, CharacterId, Event, Replica};

fn engine() -> &'static Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| Arc::new(Engine::load().expect("game data")))
}

fn munin() -> Character {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
    let mut ch = Character::load(&p).unwrap();
    ch.karma = 20;
    ch
}

fn gain(amount: f64) -> Command {
    Command::ManualExpense { karma: true, gain: true, expense: ManualExpense { amount, reason: "test".into(), ..Default::default() } }
}

fn id(n: u8) -> EndpointId {
    SecretKey::from_bytes(&[n; 32]).public()
}

fn setup() -> (Authority, EndpointId, CharacterId, Replica) {
    let p = id(2);
    let mut auth = Authority::new(CampaignId([1; 16]), id(1), "GM");
    auth.add_member(p, Role::Player, "Alice");
    let c = CharacterId::new("c");
    auth.add_character(engine(), c.clone(), Some(p), munin()).unwrap();
    let mut r = Replica::new();
    rejoin(&mut auth, p, &mut r);
    (auth, p, c, r)
}

fn rejoin(auth: &mut Authority, p: EndpointId, r: &mut Replica) -> Vec<Event> {
    let ClientMessage::Join { have, .. } = r.join_message(engine(), "Alice", None) else { unreachable!() };
    let (membership, pushes) = auth.join(p, "Alice", &have).unwrap();
    r.handle(engine(), ServerMessage::Joined { membership, pushes })
}

fn resyncs(ev: &[Event]) -> usize {
    ev.iter().filter(|e| matches!(e, Event::NeedResync(_))).count()
}

/// A copy that drifted asks for a snapshot. When that request or its
/// answer is lost (the connection dropped), every later push, ack or
/// join answer used to be ignored without asking again, so a live session
/// stayed stuck (and its outbox never drained) until it fell back to the
/// mailbox.
#[test]
fn a_lost_resync_is_asked_for_again() {
    let (mut auth, p, c, mut r) = setup();
    // The GM changes the character; the push arrives damaged.
    let gm = auth.apply_local(engine(), &c, gain(3.0)).unwrap();
    assert_eq!(gm.notify, [p]);
    let mut push = auth.push_for(&p, &c).unwrap();
    push.hash = [0; 32];
    let ev = r.handle(engine(), ServerMessage::Push(push));
    assert_eq!(resyncs(&ev), 1);
    assert!(r.needs_resync(&c));
    // The resync answer is lost. The player edits and sends; the ack ...
    r.edit(engine(), &c, gain(1.0)).unwrap();
    let s = auth.submit(engine(), p, r.batch(&c).unwrap()).unwrap();
    let ev = r.handle(engine(), ServerMessage::Ack(s.ack));
    assert_eq!(resyncs(&ev), 1, "the ack asks for the snapshot again: {ev:?}");
    // ... and a rejoin both ask again.
    let ev = rejoin(&mut auth, p, &mut r);
    assert_eq!(resyncs(&ev), 1, "the join answer asks again: {ev:?}");
    let Some(Event::NeedResync(req)) = ev.into_iter().find(|e| matches!(e, Event::NeedResync(_))) else { unreachable!() };
    let snap = auth.resync(p, &req).unwrap();
    r.handle(engine(), ServerMessage::Push(snap));
    assert!(!r.needs_resync(&c));
    assert_eq!(r.version(&c), auth.version(&c));
    assert_eq!(r.confirmed_hash(&c), auth.hash(&c));
    assert!(r.outbox(&c).is_empty(), "the accepted edit is confirmed");
    assert_eq!(command::state_hash(r.character(&c).unwrap()), auth.hash(&c).unwrap());
}

/// The authority saves every couple of seconds, so a crash can take it
/// back to before changes it already acknowledged. Its copies then claim
/// versions it no longer has, and they used to ignore its snapshot (an
/// older version) and stay wrong until the authority happened to reach
/// their version again; edits made meanwhile vanished from the player's
/// view.
#[test]
fn copies_follow_an_authority_that_went_back_to_its_last_save() {
    let (mut auth, p, c, mut r) = setup();
    let saved = auth.to_bytes();
    for _ in 0..3 {
        r.edit(engine(), &c, gain(5.0)).unwrap();
    }
    let s = auth.submit(engine(), p, r.batch(&c).unwrap()).unwrap();
    r.handle(engine(), ServerMessage::Ack(s.ack));
    assert_eq!(r.version(&c), Some(3));
    // Crash: back to the save, without the three gains.
    let mut auth = Authority::from_bytes(&saved).unwrap();
    assert_eq!(auth.version(&c), Some(0));
    let karma = auth.character(&c).unwrap().karma;

    // On reconnecting, the copy follows the authority.
    rejoin(&mut auth, p, &mut r);
    assert!(r.version(&c).unwrap() > 3, "the authority moved past the versions it lost");
    assert_eq!(r.version(&c), auth.version(&c));
    assert_eq!(r.confirmed_hash(&c), auth.hash(&c));
    assert_eq!(r.character(&c).unwrap().karma, karma);

    // An edit made on the old copy before rejoining (a submit with a
    // base the authority does not have) lands and shows too.
    let (mut auth2, p2, c2, mut r2) = setup();
    let saved = auth2.to_bytes();
    r2.edit(engine(), &c2, gain(5.0)).unwrap();
    let s = auth2.submit(engine(), p2, r2.batch(&c2).unwrap()).unwrap();
    r2.handle(engine(), ServerMessage::Ack(s.ack));
    let mut auth2 = Authority::from_bytes(&saved).unwrap();
    r2.edit(engine(), &c2, gain(2.0)).unwrap();
    let s = auth2.submit(engine(), p2, r2.batch(&c2).unwrap()).unwrap();
    assert_eq!(s.ack.accepted.len(), 1);
    r2.handle(engine(), ServerMessage::Ack(s.ack));
    assert_eq!(r2.version(&c2), auth2.version(&c2));
    assert_eq!(r2.confirmed_hash(&c2), auth2.hash(&c2));
    assert!(r2.outbox(&c2).is_empty());
    assert_eq!(r2.character(&c2).unwrap().karma, 22);
}

#[test]
fn acknowledged_changes_survive_a_server_crash() {
    use chummer_sync::hub::{Caller, CampaignHub, AUTHORITY_FILE};
    use chummer_sync::msg;
    let dir = std::env::temp_dir().join(format!("chummer-sync-journal-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let crash = dir.join("crash");
    std::fs::create_dir_all(&crash).unwrap();
    let live = dir.join("live");
    std::fs::create_dir_all(&live).unwrap();
    let (mut auth, p, c, mut r) = setup();
    auth.save(&live.join(AUTHORITY_FILE)).unwrap();
    let hub = CampaignHub::open(&live, engine().clone()).unwrap();
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let caller = Caller { device: p, admin: false, admin_name: String::new(), conn: 1, outbox: tx };
    for round in 0..4 {
        r.edit(engine(), &c, gain(1.0 + round as f64)).unwrap();
        let bytes = hub.request(&caller, &msg::encode(&ClientMessage::Submit(r.batch(&c).unwrap())));
        r.handle(engine(), msg::decode(&bytes).unwrap());
    }
    let want = {
        let a = hub.authority();
        (a.version(&c), a.hash(&c))
    };
    assert_eq!(want.0, Some(4));
    // "kill -9": copy the files as they are now, without saving.
    for f in std::fs::read_dir(&live).unwrap().flatten() {
        if f.path().is_file() {
            std::fs::copy(f.path(), crash.join(f.file_name())).unwrap();
        }
    }
    let back = CampaignHub::open(&crash, engine().clone()).unwrap();
    {
        let a = back.authority();
        assert_eq!((a.version(&c), a.hash(&c)), want, "every acknowledged change is back");
    }
    // The history has every change, too.
    assert_eq!(hub.history().entries(&c).iter().map(|e| e.version).collect::<Vec<_>>(), [1, 2, 3, 4]);
    // After a save the journal is empty, and loading needs nothing from it.
    back.save_now().unwrap();
    let side = crash.join(AUTHORITY_FILE);
    assert!(chummer_sync::journal::Journal::read(&side).0.is_empty());
    assert_eq!(Authority::load(&side).unwrap().version(&c), Some(4));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two saves of the same file at once (a player's edit and an incoming
/// push are saved from different tasks) shared one temporary file: one
/// rename failed with "No such file or directory", and a file could end
/// up with another save's half-written bytes (found by the Docker
/// disk-full scenario's logs).
#[test]
fn concurrent_saves_of_one_file_do_not_clash() {
    let dir = std::env::temp_dir().join(format!("chummer-sync-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("campaign.replica");
    let threads: Vec<_> = (0..8u8)
        .map(|t| {
            let path = path.clone();
            std::thread::spawn(move || {
                for _ in 0..20 {
                    chummer_sync::persist::write_atomic(&path, &vec![t; 256 * 1024])?;
                }
                Ok::<(), std::io::Error>(())
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap().expect("every save succeeds");
    }
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(bytes.len(), 256 * 1024);
    assert!(bytes.iter().all(|b| *b == bytes[0]), "the file is one whole save");
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path() != path).collect();
    assert!(leftovers.is_empty(), "temporary files left: {leftovers:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Journal records are written after the authority's lock is released,
/// so two answers can land in either order; replay reads them in version
/// order.
#[test]
fn journal_records_written_out_of_order_replay_in_order() {
    let dir = std::env::temp_dir().join(format!("chummer-sync-journal-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let side = dir.join("c.authority");
    let (mut auth, p, c, mut r) = setup();
    let saved = auth.to_bytes();
    for amount in [1.0, 2.0] {
        r.edit(engine(), &c, gain(amount)).unwrap();
        let s = auth.submit(engine(), p, r.batch(&c).unwrap()).unwrap();
        r.handle(engine(), ServerMessage::Ack(s.ack));
    }
    let mut applied = auth.take_applied();
    assert_eq!(applied.len(), 2);
    applied.reverse();
    let mut j = chummer_sync::journal::Journal::new(&side);
    for rec in applied {
        j.append(&[rec], &[]).unwrap();
    }
    let mut back = Authority::from_bytes(&saved).unwrap();
    for (id, e) in chummer_sync::journal::Journal::read(&side).0 {
        assert_eq!(back.replay(engine(), &id, &e), Ok(true));
    }
    assert_eq!(back.hash(&c), auth.hash(&c));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Two members editing one character at once on a server: every change
/// is in the history, in version order (a change journaled late used to
/// be appended after a newer one and dropped).
#[test]
fn concurrent_changes_reach_the_history_in_order() {
    use chummer_sync::hub::{Caller, CampaignHub, AUTHORITY_FILE};
    use chummer_sync::msg;
    let dir = std::env::temp_dir().join(format!("chummer-sync-history-order-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (mut auth, p, c, r) = setup();
    let g = id(3);
    auth.add_member(g, Role::Gm, "GM device");
    let mut rg = Replica::new();
    let ClientMessage::Join { have, .. } = rg.join_message(engine(), "GM", None) else { unreachable!() };
    let (membership, pushes) = auth.join(g, "GM", &have).unwrap();
    rg.handle(engine(), ServerMessage::Joined { membership, pushes });
    auth.save(&dir.join(AUTHORITY_FILE)).unwrap();
    let hub = std::sync::Arc::new(CampaignHub::open(&dir, engine().clone()).unwrap());
    let run = |who: EndpointId, mut rep: Replica| {
        let (hub, c) = (hub.clone(), c.clone());
        std::thread::spawn(move || {
            let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
            let caller = Caller { device: who, admin: false, admin_name: String::new(), conn: who.as_bytes()[0] as u64, outbox: tx };
            for i in 0..15 {
                rep.edit(engine(), &c, gain(1.0 + i as f64)).unwrap();
                let bytes = hub.request(&caller, &msg::encode(&ClientMessage::Submit(rep.batch(&c).unwrap())));
                rep.handle(engine(), msg::decode(&bytes).unwrap());
            }
        })
    };
    let (a, b) = (run(p, r), run(g, rg));
    a.join().unwrap();
    b.join().unwrap();
    let v = hub.authority().version(&c).unwrap();
    assert_eq!(v, 30);
    assert_eq!(hub.history().entries(&c).iter().map(|e| e.version).collect::<Vec<_>>(), (1..=v).collect::<Vec<_>>());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The GM's "Learning the rules" suggestion reaches the player with the
/// membership, survives a save, and goes with the member.
#[test]
fn learning_suggestion_reaches_the_player() {
    let p = id(2);
    let mut auth = Authority::new(CampaignId([1; 16]), id(1), "GM");
    auth.add_member(p, Role::Player, "Alice");
    let mine = |a: &Authority| a.membership(&p).and_then(|m| m.members.iter().find(|x| x.id == p).and_then(|x| x.learning));
    assert_eq!(mine(&auth), None);
    assert!(auth.set_learning(&p, Some(true)));
    assert_eq!(mine(&auth), Some(true));
    let mut back = Authority::from_bytes(&auth.to_bytes()).unwrap();
    assert_eq!(mine(&back), Some(true), "kept in the file");
    assert!(!back.set_learning(&id(9), Some(false)), "not a member");
    back.remove_member(&p);
    back.add_member(p, Role::Player, "Alice");
    assert_eq!(mine(&back), None, "a removed member's suggestion goes");
}
