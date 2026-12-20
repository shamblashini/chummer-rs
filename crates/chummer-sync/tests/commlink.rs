//! Commlinks: who reads which thread, held messages and signal, the
//! wallet, read state, attachments; then end to end on a server (a
//! transfer in both ledgers, a player never sent another's thread).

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
use chummer_sync::commlink::{Body, Campaign, CommChange, CommOp, CommStore, Device, Ident, Network, Viewer, PARTY};
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::server::Server;
use chummer_sync::{CharacterId, PlayerConfig, PlayerSession, SyncMode};

/// A campaign of characters with nuyen and devices, by hand.
#[derive(Default)]
struct Fake {
    pcs: Vec<CharacterId>,
    nuyen: BTreeMap<CharacterId, f64>,
    bricked: BTreeSet<CharacterId>,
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
    fn has_character(&self, c: &CharacterId) -> bool {
        self.pcs.contains(c) || self.held.contains(c)
    }
    fn device(&self, c: &CharacterId) -> Device {
        let b = self.bricked.contains(c);
        Device { signal: !b, why: if b { "bricked".into() } else { String::new() }, name: "Hermes Ikon".into(), rating: 5, ..Default::default() }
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

fn op(n: u64, change: CommChange) -> Vec<CommOp> {
    vec![CommOp { op: n, change }]
}

fn text(s: &str) -> Body {
    Body::Text(s.into())
}

#[test]
fn threads_signal_wallet_and_read_state() {
    let dir = tmp("store");
    let mut st = CommStore::open(&dir.join("commlink.json"));
    let (anna, bob, carol, gm) = (id(), id(), id(), id());
    let (a, b, c) = (CharacterId::new("anna"), CharacterId::new("bob"), CharacterId::new("carol"));
    let mut camp = Fake { pcs: vec![a.clone(), b.clone(), c.clone()], ..Default::default() };
    camp.nuyen.insert(a.clone(), 1000.0);
    camp.nuyen.insert(b.clone(), 0.0);
    let va = Viewer { gm: false, mine: [a.clone()].into() };
    let vb = Viewer { gm: false, mine: [b.clone()].into() };
    let vc = Viewer { gm: false, mine: [c.clone()].into() };
    let vg = Viewer { gm: true, mine: BTreeSet::new() };
    let pc = |x: &CharacterId| Ident::Pc(x.clone());
    // Anna to Bob, directly: Carol never sees it; the GM does.
    let (r, changed) = st.apply(anna, &va, op(1, CommChange::Send { thread: None, to: Some(pc(&b)), from: pc(&a), body: text("Meet me at the docks") }), &mut camp, 10);
    assert!(changed && r.refused.is_empty(), "{r:?}");
    let sees = |st: &mut CommStore, peer, v: &Viewer, camp: &Fake| st.outgoing(peer, v, camp).messages.iter().any(|m| m.body == text("Meet me at the docks"));
    assert!(sees(&mut st, bob, &vb, &camp));
    assert!(sees(&mut st, gm, &vg, &camp), "the GM reads every thread");
    assert!(!sees(&mut st, carol, &vc, &camp), "nobody else");
    // Not as someone else's character; the GM only as an NPC.
    let (r, _) = st.apply(carol, &vc, op(2, CommChange::Send { thread: Some(PARTY), to: None, from: pc(&a), body: text("I am Anna") }), &mut camp, 11);
    assert_eq!(r.refused.len(), 1);
    let (r, _) = st.apply(gm, &vg, op(3, CommChange::Send { thread: Some(PARTY), to: None, from: pc(&a), body: text("as Anna") }), &mut camp, 11);
    assert_eq!(r.refused.len(), 1, "the GM writes as an NPC");
    st.apply(gm, &vg, op(4, CommChange::Npc { name: "Mr. Johnson".into() }), &mut camp, 12);
    let johnson = st.outgoing(gm, &vg, &camp).npcs.into_iter().find(|n| n.name == "Mr. Johnson").expect("made").id;
    let (r, _) = st.apply(gm, &vg, op(5, CommChange::Send { thread: None, to: Some(pc(&c)), from: Ident::Npc(johnson), body: text("A job") }), &mut camp, 13);
    assert!(r.refused.is_empty(), "{r:?}");
    assert!(st.outgoing(carol, &vc, &camp).messages.iter().any(|m| m.body == text("A job") && m.game_date.is_none()), "an NPC's: none");
    // The in-game date is the sender's calendar's (a character's).
    camp.dates.insert(a.clone(), "2080-W11".into());
    st.apply(anna, &va, op(30, CommChange::Send { thread: Some(PARTY), to: None, from: pc(&a), body: text("Dated") }), &mut camp, 13);
    assert!(st.messages().any(|m| m.body == text("Dated") && m.game_date.as_deref() == Some("2080-W11")));
    // A character the GM holds (no player's): a message may go to it.
    let held = CharacterId::new("held");
    camp.held.insert(held.clone());
    let (r, _) = st.apply(anna, &va, op(31, CommChange::Send { thread: None, to: Some(Ident::Pc(held.clone())), from: pc(&a), body: text("To the GM's runner") }), &mut camp, 13);
    assert!(r.refused.is_empty(), "{r:?}");
    assert!(st.outgoing(gm, &vg, &camp).messages.iter().any(|m| m.body == text("To the GM's runner")), "the GM reads it");
    // The Party thread: everyone.
    st.apply(bob, &vb, op(6, CommChange::Send { thread: Some(PARTY), to: None, from: pc(&b), body: text("Party line") }), &mut camp, 14);
    for (p, v) in [(anna, &va), (carol, &vc)] {
        assert!(st.outgoing(p, v, &camp).messages.iter().any(|m| m.body == text("Party line")));
    }
    // No signal: Carol's device bricked; a message to her waits, hers is
    // held (she sees it queued), then both go once it is fixed.
    camp.bricked.insert(c.clone());
    st.apply(gm, &vg, op(7, CommChange::Send { thread: None, to: Some(pc(&c)), from: Ident::Npc(johnson), body: text("Still there?") }), &mut camp, 15);
    assert!(!st.outgoing(carol, &vc, &camp).messages.iter().any(|m| m.body == text("Still there?")), "waits for her signal");
    st.apply(carol, &vc, op(8, CommChange::Send { thread: Some(PARTY), to: None, from: pc(&c), body: text("Help") }), &mut camp, 16);
    let mine = st.outgoing(carol, &vc, &camp).messages;
    assert!(mine.iter().any(|m| m.body == text("Help") && m.queued), "queued, on her device");
    assert!(!st.outgoing(anna, &va, &camp).messages.iter().any(|m| m.body == text("Help")), "held");
    camp.bricked.remove(&c);
    assert!(st.release(&camp, 20));
    assert!(st.outgoing(anna, &va, &camp).messages.iter().any(|m| m.body == text("Help") && !m.queued), "sent once the signal is back");
    assert!(st.outgoing(carol, &vc, &camp).messages.iter().any(|m| m.body == text("Still there?")), "and reached her");
    // The GM's network state wins: jammed.
    st.apply(gm, &vg, op(9, CommChange::SetNetwork { character: b.clone(), state: Some(Network::Jammed) }), &mut camp, 21);
    let d = st.device(&b, &camp);
    assert!(!d.signal && d.why == "jammed");
    let (r, _) = st.apply(bob, &vb, op(10, CommChange::SetNetwork { character: b.clone(), state: None }), &mut camp, 22);
    assert_eq!(r.refused.len(), 1, "only the GM");
    st.apply(gm, &vg, op(11, CommChange::SetNetwork { character: b.clone(), state: None }), &mut camp, 23);
    // The wallet: Anna pays Bob; too much is refused; without signal too.
    let direct = st.threads().find(|t| t.members.contains(&pc(&a)) && t.members.contains(&pc(&b))).unwrap().id;
    let (r, _) = st.apply(anna, &va, op(12, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Transfer { amount: 400, to: pc(&b), note: "for the van".into() } }), &mut camp, 24);
    assert!(r.refused.is_empty(), "{r:?}");
    assert_eq!((camp.nuyen[&a], camp.nuyen[&b]), (600.0, 400.0));
    let (r, _) = st.apply(anna, &va, op(13, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Transfer { amount: 5000, to: pc(&b), note: String::new() } }), &mut camp, 25);
    assert!(r.refused.iter().any(|x| x.1.contains("not enough")), "{r:?}");
    st.apply(anna, &va, op(14, CommChange::SetSwitch { character: a.clone(), on: false }), &mut camp, 26);
    let (r, _) = st.apply(anna, &va, op(15, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Transfer { amount: 1, to: pc(&b), note: String::new() } }), &mut camp, 27);
    assert!(r.refused.iter().any(|x| x.1.contains("no signal")), "{r:?}");
    assert_eq!(camp.nuyen[&a], 600.0);
    // All or nothing: a receiver whose ledger cannot take it now, or
    // refuses the entry: nothing is written on either side.
    st.apply(anna, &va, op(23, CommChange::SetSwitch { character: a.clone(), on: true }), &mut camp, 25);
    camp.closed.insert(b.clone());
    let (r, _) = st.apply(anna, &va, op(21, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Transfer { amount: 10, to: pc(&b), note: String::new() } }), &mut camp, 25);
    assert_eq!(r.refused.len(), 1);
    camp.closed.clear();
    camp.refuses_gain.insert(b.clone());
    let (r, _) = st.apply(anna, &va, op(22, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Transfer { amount: 10, to: pc(&b), note: String::new() } }), &mut camp, 25);
    assert!(r.refused.iter().any(|x| x.1.contains("receiving side")), "{r:?}");
    assert_eq!((camp.nuyen[&a], camp.nuyen[&b]), (600.0, 400.0), "the expense taken back");
    camp.refuses_gain.clear();
    // A resent op is taken once.
    let (r, changed) = st.apply(anna, &va, op(12, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Transfer { amount: 400, to: pc(&b), note: "for the van".into() } }), &mut camp, 28);
    assert!(!changed && r.acked == vec![12]);
    assert_eq!(camp.nuyen[&a], 600.0);
    // Read state, per device.
    st.apply(bob, &vb, op(16, CommChange::Read { thread: direct, seq: 99 }), &mut camp, 29);
    assert!(st.outgoing(bob, &vb, &camp).read.contains(&(direct, 99)));
    // A picture: fetched only by who sees its message.
    let pic = BlobId::of(b"photo");
    st.apply(anna, &va, op(17, CommChange::SetSwitch { character: a.clone(), on: true }), &mut camp, 30);
    st.apply(anna, &va, op(18, CommChange::Send { thread: Some(direct), to: None, from: pc(&a), body: Body::Photo { picture: BlobRef { id: pic.clone(), width: 4, height: 3 }, caption: String::new() } }), &mut camp, 31);
    assert!(st.may_fetch(&vb, &pic, &camp) && st.may_fetch(&vg, &pic, &camp));
    assert!(!st.may_fetch(&vc, &pic, &camp));
    // Groups: a player's among the party's characters; not with NPCs.
    let (r, _) = st.apply(anna, &va, op(19, CommChange::NewGroup { title: "Split".into(), members: vec![pc(&a), pc(&c)] }), &mut camp, 32);
    assert!(r.refused.is_empty());
    let (r, _) = st.apply(anna, &va, op(20, CommChange::NewGroup { title: "Bad".into(), members: vec![pc(&a), Ident::Npc(johnson)] }), &mut camp, 33);
    assert_eq!(r.refused.len(), 1);
    // Kept across a restart.
    drop(st);
    let st = CommStore::open(&dir.join("commlink.json"));
    assert!(st.messages().any(|m| m.body == text("Meet me at the docks")));
    assert!(st.threads().any(|t| t.title == "Split"));
    let _ = std::fs::remove_dir_all(&dir);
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
    anna.edit_commlink(|c| c.queue(CommChange::Send { thread: None, to: Some(Ident::Pc(b.clone())), from: Ident::Pc(a.clone()), body: Body::Text("Here".into()) }));
    anna.sync().await;
    until("Bob's thread", || bob.replica().commlink().messages.values().any(|m| m.body == Body::Text("Here".into()))).await?;
    let thread = bob.replica().commlink().messages.values().find(|m| m.body == Body::Text("Here".into())).unwrap().thread;
    anna.edit_commlink(|c| c.queue(CommChange::Send { thread: Some(thread), to: None, from: Ident::Pc(a.clone()), body: Body::Transfer { amount: 250, to: Ident::Pc(b.clone()), note: "the van".into() } }));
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
