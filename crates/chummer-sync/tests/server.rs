//! The authority server end to end, in-process over real WebSockets:
//! claiming the server, making a campaign, adding characters, invites,
//! live edits both ways, the chat (private lines, roll requests), the
//! history and going back to an older version, revoking, refusing another
//! protocol version, and coming back after a restart; the GM's campaign
//! document (only GM devices get it; a stale write is refused).

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chummer_core::career::ManualExpense;
use chummer_core::character::Character;
use chummer_core::command::{self, Command};
use chummer_core::dice::RollRecord;
use chummer_core::engine::Engine;
use chummer_net::client::Connection;
use chummer_net::invite::{CampaignId, InviteLink, Role, ServerUrl};
use chummer_net::wire::{DenyReason, ServerReply, ServerRequest};
use chummer_net::{NetError, SecretKey};
use chummer_sync::msg::{AdminReply, AdminRequest, CampaignRules, ChatBody, RollAsk, SharedPreset};
use chummer_sync::server::Server;
use chummer_sync::{CharacterId, Event, PlayerConfig, PlayerSession, SyncMode};

const WAIT: Duration = Duration::from_secs(90);

fn engine(dir: &Path) -> Arc<Engine> {
    static BASE: OnceLock<()> = OnceLock::new();
    BASE.get_or_init(|| ());
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(Server::settings_dir(dir))).expect("settings"))
}

fn munin() -> Character {
    Character::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5")).unwrap()
}

fn gain(amount: f64, reason: &str) -> Command {
    Command::ManualExpense { karma: true, gain: true, expense: ManualExpense { amount, reason: reason.into(), ..Default::default() } }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-server-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Running {
    url: ServerUrl,
    stop: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
    server: Server,
}

async fn start(dir: &Path) -> Result<Running> {
    let server = Server::open(dir, engine(dir), Some("let-me-in".into()))?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url: ServerUrl = format!("http://{}", listener.local_addr()?).parse()?;
    let (stop, rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(server.clone().serve(listener, async move {
        let _ = rx.await;
    }));
    Ok(Running { url, stop, task, server })
}

fn session(key: &SecretKey, dir: &Path, name: &str, link: InviteLink) -> Result<PlayerSession> {
    let mut cfg = PlayerConfig::new(name, link);
    cfg.path = Some(dir.join(format!("{name}.replica")));
    Ok(PlayerSession::new(key.clone(), engine(dir), cfg)?)
}

async fn until(what: &str, mut f: impl FnMut() -> bool) -> Result<()> {
    let end = Instant::now() + WAIT;
    while !f() {
        if Instant::now() > end {
            bail!("timed out waiting for {what}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(())
}

async fn admin(s: &PlayerSession, req: AdminRequest) -> Result<AdminReply> {
    s.admin(req).await.map_err(anyhow::Error::msg)
}

fn karma(s: &PlayerSession, c: &CharacterId) -> Option<i32> {
    s.replica().character(c).map(|ch| ch.karma)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_campaign_on_a_server_end_to_end() -> Result<()> {
    // RUST_LOG=chummer_sync=debug shows the server and the sessions.
    let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_test_writer().try_init();
    let dir = tmp("e2e");
    let srv_dir = dir.join("server");
    let run = start(&srv_dir).await?;
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;

    // ----- the GM claims the server -----
    let gm_key = SecretKey::generate();
    let (c, _) = Connection::connect(&run.url, &gm_key, tls.clone()).await?;
    assert!(!c.is_admin());
    assert!(matches!(c.server_request(ServerRequest::Campaigns).await, Err(NetError::Remote(_))), "not an admin yet");
    assert!(c.server_request(ServerRequest::Claim { setup_key: "wrong".into(), name: "GM".into() }).await.is_err());
    assert_eq!(c.server_request(ServerRequest::Claim { setup_key: " let-me-in ".into(), name: "Gamemaster".into() }).await?, ServerReply::Done);
    let campaign = CampaignId::random();
    c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Seattle 2080".into() }).await?;
    let ServerReply::Campaigns(list) = c.server_request(ServerRequest::Campaigns).await? else { bail!("a list") };
    assert_eq!((list.len(), list[0].name.as_str()), (1, "Seattle 2080"));
    drop(c);
    let (c, _) = Connection::connect(&run.url, &gm_key, tls.clone()).await?;
    assert!(c.is_admin(), "remembered");
    drop(c);

    // ----- the GM joins as GM and adds characters -----
    let gm = session(&gm_key, &dir, "GM", InviteLink { server: run.url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    assert_eq!(gm.role(), Some(Role::Gm));
    let (pc, npc) = (CharacterId::new("pc-munin"), CharacterId::new("npc-ganger"));
    for id in [&pc, &npc] {
        admin(&gm, AdminRequest::AddCharacter { id: id.clone(), owner: None, snapshot: command::snapshot(&munin()) }).await?;
    }
    until("the GM's copies", || gm.replica().characters().count() == 2).await?;
    let base_karma = karma(&gm, &pc).unwrap();

    // ----- invites -----
    let AdminReply::Invite { member, .. } = admin(&gm, AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(pc.clone()), expires: None }).await? else { bail!("an invite") };
    let anna_link = InviteLink { server: run.url.clone(), campaign, member: Some(member) };
    let AdminReply::Invite { id: bob_invite, member } = admin(&gm, AdminRequest::CreateInvite { label: "Bob".into(), assign: None, expires: None }).await? else { bail!("an invite") };
    let bob_link = InviteLink { server: run.url.clone(), campaign, member: Some(member) };
    // The link a player pastes round-trips.
    assert_eq!(anna_link.to_string().parse::<InviteLink>()?, anna_link);

    let anna_key = SecretKey::generate();
    let anna = session(&anna_key, &dir, "Anna", anna_link.clone())?;
    assert_eq!(anna.sync().await, SyncMode::Online);
    assert_eq!(anna.role(), Some(Role::Player));
    until("Anna's character", || anna.replica().character(&pc).is_some()).await?;
    assert!(anna.replica().character(&npc).is_none(), "players never see the GM's NPCs");
    let bob_key = SecretKey::generate();
    let bob = session(&bob_key, &dir, "Bob", bob_link.clone())?;
    assert_eq!(bob.sync().await, SyncMode::Online);
    // The link on another device is refused.
    let thief = session(&SecretKey::generate(), &dir, "Thief", anna_link.clone())?;
    assert_eq!(thief.sync().await, SyncMode::Offline);
    assert_eq!(thief.denied(), Some(DenyReason::Claimed));
    thief.close();

    // ----- live edits both ways -----
    anna.edit_now(&pc, gain(5.0, "run"))?;
    until("the GM to see Anna's karma", || karma(&gm, &pc) == Some(base_karma + 5)).await?;
    gm.edit_now(&pc, gain(10.0, "bonus"))?;
    until("Anna to see the GM's karma", || karma(&anna, &pc) == Some(base_karma + 15)).await?;
    assert_eq!(gm.replica().version(&pc), anna.replica().version(&pc));

    // ----- the chat -----
    anna.post(Some(pc.clone()), false, ChatBody::Text("hoi chummers".into()));
    anna.post(None, true, ChatBody::Text("psst, GM".into()));
    let roll = chummer_core::dice_expr::roll("3d6 + 34")?;
    bob.post(None, false, ChatBody::Dice(roll.clone()));
    until("the GM to see three lines", || gm.replica().chat().len() >= 3).await?;
    until("Bob to see the open lines", || bob.replica().chat().iter().any(|l| l.body == ChatBody::Text("hoi chummers".into()))).await?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!bob.replica().chat().iter().any(|l| l.body == ChatBody::Text("psst, GM".into())), "a private line reaches only the GM");
    let line = gm.replica().chat().iter().find(|l| l.body == ChatBody::Text("hoi chummers".into())).cloned().unwrap();
    assert_eq!(line.who, munin().display_name(), "spoken as her character");
    assert!(gm.replica().chat().iter().any(|l| matches!(&l.body, ChatBody::Dice(r) if r.total() == roll.total())));

    // ----- a roll request, answered -----
    gm.post(None, false, ChatBody::Request(RollAsk { characters: vec![pc.clone()], key: "attr:AGI".into(), label: "Agility".into(), modifier: 0, note: String::new(), threshold: Some(2), limit: None, damage: None }));
    until("Anna to get the request", || anna.replica().chat().iter().any(|l| matches!(l.body, ChatBody::Request(_)))).await?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!bob.replica().chat().iter().any(|l| matches!(l.body, ChatBody::Request(_))), "a request goes only to the players asked");
    let req = anna.replica().chat().iter().find(|l| matches!(l.body, ChatBody::Request(_))).unwrap().seq;
    anna.roll_as(Some(pc.clone()), None, RollRecord { label: "Agility".into(), pool: 3, dice: vec![5, 6, 1], ..Default::default() }, false, Some(req));
    until("the GM to see the answer", || gm.replica().table_rolls().iter().any(|r| r.request == Some(req))).await?;

    // ----- history, and back to an older version -----
    gm.history_now(pc.clone(), None, 50);
    let page = loop {
        match tokio::time::timeout(WAIT, gm.next_event()).await? {
            Some(Event::History(p)) => break p,
            Some(_) => continue,
            None => bail!("no history"),
        }
    };
    assert_eq!(page.entries.iter().map(|e| e.version).collect::<Vec<_>>(), [2, 1]);
    assert!(page.entries[1].text.contains("run"), "{:?}", page.entries[1]);
    // Anna takes her own character back to version 1 (only the +5).
    admin(&anna, AdminRequest::Restore { id: pc.clone(), version: 1 }).await?;
    until("the restore to reach the GM", || karma(&gm, &pc) == Some(base_karma + 5)).await?;
    assert_eq!(gm.replica().version(&pc), Some(3), "a new version; nothing lost");
    // Bob may not touch it.
    assert!(admin(&bob, AdminRequest::Restore { id: pc.clone(), version: 0 }).await.is_err());
    assert!(admin(&bob, AdminRequest::CreateInvite { label: "x".into(), assign: None, expires: None }).await.is_err(), "players do not administer");

    // ----- a player brings a character of their own -----
    let own = CharacterId::new("bob-own");
    admin(&bob, AdminRequest::AddCharacter { id: own.clone(), owner: Some(bob_key.public()), snapshot: command::snapshot(&munin()) }).await?;
    until("Bob to have it", || bob.replica().character(&own).is_some()).await?;
    until("the GM to see it, Bob's", || gm.replica().membership().is_some_and(|m| m.characters.iter().any(|c| c.id == own && c.owner == Some(bob_key.public())))).await?;
    assert!(admin(&bob, AdminRequest::AddCharacter { id: CharacterId::new("for-anna"), owner: Some(anna_key.public()), snapshot: command::snapshot(&munin()) }).await.is_err(), "only their own");
    assert!(admin(&bob, AdminRequest::AddCharacter { id: CharacterId::new("an-npc"), owner: None, snapshot: command::snapshot(&munin()) }).await.is_err(), "no NPCs");
    // Its house rules come along: added, never replacing others.
    let preset = |xml: &str| SharedPreset { key: "bob-rules.xml".into(), name: "Bob's rules".into(), hash: [0; 32], xml: Some(xml.into()) };
    admin(&bob, AdminRequest::SetPresets(vec![preset("<settings><name>Bob's rules</name></settings>")])).await?;
    admin(&bob, AdminRequest::SetPresets(vec![preset("<settings><name>Bob's rules</name></settings>")])).await?;
    assert!(admin(&bob, AdminRequest::SetPresets(vec![preset("<settings><name>Other</name></settings>")])).await.is_err(), "the same name with other rules");
    admin(&gm, AdminRequest::SetPresets(vec![preset("<settings><name>GM's</name></settings>")])).await?;
    // Required campaign rules: characters switch to them, and players
    // cannot switch away.
    admin(&gm, AdminRequest::SetRules(Some(CampaignRules { preset: "bob-rules.xml".into(), required: true }))).await?;
    until("Bob to see the rules", || bob.replica().membership().is_some_and(|m| m.rules.as_ref().is_some_and(|r| r.required))).await?;
    // The GM suggests the learning aids to Bob; only the GM may.
    admin(&gm, AdminRequest::SetLearning { member: bob_key.public(), on: Some(true) }).await?;
    let learning = |s: &PlayerSession| s.replica().membership().and_then(|m| m.members.iter().find(|x| x.id == m.you).and_then(|x| x.learning));
    until("Bob to get the suggestion", || learning(&bob) == Some(true)).await?;
    assert!(admin(&bob, AdminRequest::SetLearning { member: anna_key.public(), on: Some(false) }).await.is_err(), "players do not suggest");
    // The notes vault: a shared GM page reaches Bob without its secret;
    // Bob's own page reaches the GM and not Anna.
    let mut page = chummer_core::campaign::notes::NotePage::new("Mama Z", None);
    page.body = "Sells guns.\n::: gm\nWorks for Lone Star.\n:::\n".into();
    page.share = chummer_core::campaign::notes::NoteShare::Everyone;
    gm.edit_notes(|n| n.put(page.clone()));
    gm.sync_soon();
    until("Bob to see the page", || bob.replica().notes().shown().get(&page.id).is_some_and(|p| p.body == "Sells guns.\n")).await?;
    let diary = chummer_core::campaign::notes::NotePage::new("Bob's diary", None);
    bob.edit_notes(|n| n.put(diary.clone()));
    bob.sync_soon();
    until("the GM to read Bob's page", || gm.replica().notes().shown().contains_key(&diary.id)).await?;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!anna.replica().notes().shown().contains_key(&diary.id), "a private page");
    until("his character on them", || bob.replica().character(&own).is_some_and(|c| c.field("settings") == "bob-rules.xml")).await?;
    assert!(bob.edit_now(&own, Command::SwitchSettings { key: "Standard.xml".into() }).is_err() || {
        tokio::time::sleep(Duration::from_millis(500)).await;
        bob.replica().character(&own).is_some_and(|c| c.field("settings") == "bob-rules.xml")
    }, "the server refuses switching away");
    admin(&gm, AdminRequest::SetRules(None)).await?;
    // ... and takes it out again (but nobody else's).
    assert!(admin(&bob, AdminRequest::RemoveCharacter(pc.clone())).await.is_err(), "not Anna's");
    admin(&bob, AdminRequest::RemoveCharacter(own.clone())).await?;
    until("the GM to see it gone", || gm.replica().membership().is_some_and(|m| !m.characters.iter().any(|c| c.id == own))).await?;

    // ----- revoking -----
    admin(&gm, AdminRequest::RevokeInvite(bob_invite)).await?;
    until("Bob to be told", || bob.denied() == Some(DenyReason::Revoked)).await?;
    until("the GM's view of it", || gm.replica().gm_state().is_some_and(|g| g.invites.iter().any(|i| i.id == bob_invite && i.revoked.is_some()))).await?;
    assert_eq!(bob.sync().await, SyncMode::Offline);

    // ----- a restart keeps everything -----
    for s in [&gm, &anna, &bob] {
        s.close();
    }
    let _ = run.stop.send(());
    run.task.await??;
    drop(run.server);
    let run = start(&srv_dir).await?;
    let back = run.server.campaign(&campaign).expect("the campaign is back");
    assert_eq!(back.authority().character(&pc).map(|c| c.karma), Some(base_karma + 5));
    let anna = session(&anna_key, &dir, "Anna", InviteLink { server: run.url.clone(), campaign, member: anna_link.member.clone() })?;
    assert_eq!(anna.sync().await, SyncMode::Online, "the same device gets back in");
    let _ = run.stop.send(());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn another_protocol_version_is_refused_with_a_message() -> Result<()> {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    let dir = tmp("version");
    let run = start(&dir).await?;
    let (mut ws, _) = tokio_tungstenite::connect_async(run.url.ws_url()).await?;
    let Some(Ok(Message::Text(_challenge))) = ws.next().await else { bail!("a challenge") };
    let key = SecretKey::generate();
    let hello = serde_json::json!({ "protocol": 6, "app_version": "0.7.0", "device": key.public(), "signature": "00" });
    ws.send(Message::text(hello.to_string())).await?;
    let Some(Ok(Message::Text(t))) = ws.next().await else { bail!("a welcome") };
    let w: chummer_net::wire::Welcome = serde_json::from_str(&t)?;
    let chummer_net::wire::Welcome::Denied(d) = w else { bail!("refused") };
    assert!(d.is_version());
    assert!(d.to_string().starts_with("Your chummer-rs is older than the campaign's server"), "{d}");
    let _ = run.stop.send(());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// A local copy saved in a form this program can no longer read does not
/// stop the session: it is set aside and a fresh copy is used.
#[tokio::test]
async fn an_unreadable_local_copy_is_set_aside() -> Result<()> {
    let dir = tmp("unreadable");
    let link = InviteLink { server: "http://127.0.0.1:9".parse()?, campaign: chummer_net::invite::CampaignId::random(), member: None };
    // An old postcard copy (format 5) whose types no longer match.
    std::fs::write(dir.join("Anna.replica"), b"CRSR\x00\x05\xef\xa5\x02")?;
    let s = session(&SecretKey::generate(), &dir, "Anna", link)?;
    assert!(s.try_replica().is_some_and(|r| r.membership().is_none()), "a fresh copy");
    assert!(dir.join("Anna.replica.unreadable").exists(), "the old one kept, renamed");
    std::fs::remove_dir_all(&dir)?;
    Ok(())
}

/// The GM's campaign document: only GM devices are sent it (never a
/// player, by push or by asking); a write made from an older version is
/// refused with the current one, made again on it and taken; it is kept
/// across a restart.
#[tokio::test(flavor = "multi_thread")]
async fn the_campaign_document_is_the_gms_only() -> Result<()> {
    let dir = tmp("doc");
    let srv_dir = dir.join("server");
    let run = start(&srv_dir).await?;
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;
    let gm_key = SecretKey::generate();
    let (c, _) = Connection::connect(&run.url, &gm_key, tls).await?;
    c.server_request(ServerRequest::Claim { setup_key: "let-me-in".into(), name: "GM".into() }).await?;
    let campaign = CampaignId::random();
    c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Doc".into() }).await?;
    drop(c);
    let gm = session(&gm_key, &dir, "GM", InviteLink { server: run.url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    assert_eq!(admin(&gm, AdminRequest::CampaignDoc).await?, AdminReply::CampaignDoc { version: 0, doc: Some(Vec::new()) }, "none yet");
    let (pc, npc) = (CharacterId::new("pc"), CharacterId::new("npc"));
    for id in [&pc, &npc] {
        admin(&gm, AdminRequest::AddCharacter { id: id.clone(), owner: None, snapshot: command::snapshot(&munin()) }).await?;
    }
    let first = b"roster, encounters, notes".to_vec();
    assert_eq!(admin(&gm, AdminRequest::PutCampaignDoc { base: 0, doc: first.clone() }).await?, AdminReply::CampaignDoc { version: 1, doc: None });

    // A player: never sent it, cannot ask for it or write it.
    let AdminReply::Invite { member, .. } = admin(&gm, AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(pc.clone()), expires: None }).await? else { bail!("an invite") };
    let anna = session(&SecretKey::generate(), &dir, "Anna", InviteLink { server: run.url.clone(), campaign, member: Some(member) })?;
    assert_eq!(anna.sync().await, SyncMode::Online);
    until("Anna's character", || anna.replica().character(&pc).is_some()).await?;
    assert!(anna.replica().campaign_doc().is_none(), "not in the join");
    assert!(anna.replica().character(&npc).is_none(), "nor the GM's NPC");
    assert!(anna.admin(AdminRequest::CampaignDoc).await.is_err(), "a player may not ask for it");
    assert!(anna.admin(AdminRequest::PutCampaignDoc { base: 1, doc: b"mine".to_vec() }).await.is_err(), "nor write it");

    // A stale write: refused with the current one; made again on it.
    let AdminReply::CampaignDocStale { version, doc } = admin(&gm, AdminRequest::PutCampaignDoc { base: 0, doc: b"old".to_vec() }).await? else { bail!("refused") };
    assert_eq!((version, doc.as_slice()), (1, first.as_slice()));
    let second = [doc, b" + the change".to_vec()].concat();
    assert_eq!(admin(&gm, AdminRequest::PutCampaignDoc { base: version, doc: second.clone() }).await?, AdminReply::CampaignDoc { version: 2, doc: None });
    // Later pushes to the player (a change to her character) carry none.
    gm.edit_now(&pc, gain(1.0, "doc test"))?;
    let k = karma(&gm, &pc);
    until("Anna's karma", || karma(&anna, &pc) == k).await?;
    anna.sync().await;
    assert!(anna.replica().campaign_doc().is_none(), "never pushed to a player");

    // Another session of the GM's (a new copy) is sent it; so after a restart.
    gm.close();
    let gm2 = session(&gm_key, &dir.join("again"), "GM", InviteLink { server: run.url.clone(), campaign, member: None })?;
    assert_eq!(gm2.sync().await, SyncMode::Online);
    until("the GM's document", || gm2.replica().campaign_doc().is_some()).await?;
    assert_eq!(gm2.replica().campaign_doc(), Some((2, second.as_slice())));
    for s in [&gm2, &anna] {
        s.close();
    }
    let _ = run.stop.send(());
    run.task.await??;
    drop(run.server);
    let run = start(&srv_dir).await?;
    assert_eq!(run.server.campaign(&campaign).unwrap().authority().campaign_doc(), (2, second.as_slice()), "kept");
    let _ = run.stop.send(());
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// A whole campaign moves to another server in parts (export, import):
/// its characters with their history, its document and chat; the new
/// server keeps it as its own; one it has already is refused; a file
/// that would leave the campaign's folder is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_campaign_moves_to_another_server() -> Result<()> {
    let dir = tmp("move");
    let (a_dir, b_dir) = (dir.join("a"), dir.join("b"));
    let (a, b) = (start(&a_dir).await?, start(&b_dir).await?);
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;
    let gm_key = SecretKey::generate();
    let campaign = CampaignId::random();
    for run in [&a, &b] {
        let (c, _) = Connection::connect(&run.url, &gm_key, tls.clone()).await?;
        c.server_request(ServerRequest::Claim { setup_key: "let-me-in".into(), name: "GM".into() }).await?;
    }
    let (ca, _) = Connection::connect(&a.url, &gm_key, tls.clone()).await?;
    ca.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Moving".into() }).await?;
    let gm = session(&gm_key, &dir, "GM", InviteLink { server: a.url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    let pc = CharacterId::new("pc");
    admin(&gm, AdminRequest::AddCharacter { id: pc.clone(), owner: None, snapshot: command::snapshot(&munin()) }).await?;
    until("the character", || gm.replica().character(&pc).is_some()).await?;
    gm.edit_now(&pc, gain(3.0, "moving day"))?;
    let k = karma(&gm, &pc);
    admin(&gm, AdminRequest::PutCampaignDoc { base: 0, doc: b"the GM's notes".to_vec() }).await?;
    // Pictures in the campaign's media: one for a notes page, one sent as a
    // commlink photo.
    let hub_a = a.server.campaign(&campaign).unwrap();
    let (token, _) = gm.blob_token().await.map_err(anyhow::Error::msg)?;
    let page_pic = hub_a.blob_put(&token, b"an invented picture for a page").map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let photo = hub_a.blob_put(&token, b"an invented photo for the commlink").map_err(|e| anyhow::anyhow!("{e:?}"))?;
    // A notes page with a secret block, shared, with its picture.
    let mut page = chummer_core::campaign::notes::NotePage::new("Mama Z", None);
    page.body = format!("Sells guns.\n::: gm\nWorks for Lone Star.\n:::\n![](blob:{})\n", page_pic.0);
    page.share = chummer_core::campaign::notes::NoteShare::Everyone;
    gm.edit_notes(|n| n.put(page.clone()));
    // A commlink photo between two NPCs (the GM writes as them).
    use chummer_sync::commlink::{Body, CommChange, Ident};
    gm.edit_commlink(|c| {
        c.queue(CommChange::Npc { name: "Mr. Johnson".into() });
        c.queue(CommChange::Npc { name: "Ms. Smith".into() })
    });
    gm.sync_soon();
    until("the NPCs", || gm.replica().commlink().npcs.len() >= 2).await?;
    let npc = |name: &str| gm.replica().commlink().npcs.values().find(|n| n.name == name).map(|n| n.id).unwrap();
    let (johnson, smith) = (npc("Mr. Johnson"), npc("Ms. Smith"));
    gm.edit_commlink(|c| c.queue(CommChange::Send { thread: None, to: Some(Ident::Npc(smith)), from: Ident::Npc(johnson), body: Body::Photo { picture: chummer_core::blob::BlobRef { id: photo.clone(), width: 1, height: 1 }, caption: "The van".into() } }));
    gm.sync_soon();
    until("the page on the server", || a.server.campaign(&campaign).is_some_and(|h| h.notes().pages().any(|p| p.id == page.id))).await?;
    until("the photo on the server", || hub_a.commlink().messages().any(|m| matches!(&m.body, Body::Photo { picture, .. } if picture.id == photo))).await?;
    drop(hub_a);
    gm.post(None, false, ChatBody::Text("before the move".into()));
    until("the edit and the line on the server", || {
        a.server.campaign(&campaign).is_some_and(|h| {
            let auth = h.authority();
            auth.character(&pc).map(|c| c.karma) == k && !auth.chat_for(&auth.gm()).is_empty()
        })
    })
    .await?;
    gm.close();
    // A big picture: the export comes in more than one part.
    let folder = a_dir.join("campaigns").join(campaign.to_string());
    std::fs::create_dir_all(folder.join("blobs"))?;
    let picture = vec![7u8; chummer_sync::archive::PART_BYTES + 1000];
    std::fs::write(folder.join("blobs").join("picture"), &picture)?;
    // Out of the first, in parts; a file new after part 0 is not in it,
    // and none goes missing.
    let mut files = Vec::new();
    for part in 0.. {
        let ServerReply::CampaignFiles { files: f, more } = ca.server_request(ServerRequest::ExportCampaign { id: campaign, part }).await? else { bail!("files") };
        files.extend(f);
        if part == 0 {
            std::fs::write(folder.join("blobs").join("aaa-new"), b"later")?;
        }
        if !more {
            assert!(part >= 1, "more than one part");
            break;
        }
    }
    assert!(files.iter().any(|(p, b)| p == "blobs/picture" && *b == picture), "the picture");
    assert!(!files.iter().any(|(p, _)| p == "blobs/aaa-new"), "as it was at part 0");
    assert!(files.iter().any(|(p, _)| p == chummer_sync::hub::AUTHORITY_FILE), "{:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
    // Into the second, in two parts.
    let (cb, _) = Connection::connect(&b.url, &gm_key, tls.clone()).await?;
    let half = files.len() / 2;
    let bad = vec![("../outside".to_owned(), vec![1])];
    assert!(cb.server_request(ServerRequest::ImportCampaign { id: campaign, part: 0, files: bad, done: false, replace: false }).await.is_err(), "a path leaving the folder");
    cb.server_request(ServerRequest::ImportCampaign { id: campaign, part: 0, files: files[..half].to_vec(), done: false, replace: false }).await?;
    cb.server_request(ServerRequest::ImportCampaign { id: campaign, part: 1, files: files[half..].to_vec(), done: true, replace: false }).await?;
    let hub = b.server.campaign(&campaign).expect("moved");
    {
        let auth = hub.authority();
        assert_eq!(auth.character(&pc).map(|c| c.karma), k);
        assert_eq!(auth.campaign_doc(), (1, &b"the GM's notes"[..]));
        assert!(auth.chat_for(&auth.gm()).iter().any(|l| l.body == ChatBody::Text("before the move".into())));
    }
    assert!(!hub.history().entries(&pc).is_empty(), "the history came along");
    assert!(hub.notes().pages().any(|p| p.id == page.id && p.body == page.body && p.share == page.share), "the page came along, its secret and share too");
    assert!(hub.commlink().messages().any(|m| matches!(&m.body, Body::Photo { picture, .. } if picture.id == photo)), "the commlink came along");
    // The pictures are there under the same ids: the links stay good.
    assert_eq!(hub.blob_bytes(&page_pic)?.as_deref(), Some(&b"an invented picture for a page"[..]));
    assert_eq!(hub.blob_bytes(&photo)?.as_deref(), Some(&b"an invented photo for the commlink"[..]));
    assert_eq!(std::fs::read(b_dir.join("campaigns").join(campaign.to_string()).join("blobs").join("picture"))?, picture, "the picture came along");
    assert!(cb.server_request(ServerRequest::ImportCampaign { id: campaign, part: 0, files: files.clone(), done: true, replace: false }).await.is_err(), "here already");
    // In its place (a backup put back): checked, then swapped.
    cb.server_request(ServerRequest::ImportCampaign { id: campaign, part: 0, files: files.clone(), done: true, replace: true }).await?;
    assert!(b.server.campaign(&campaign).is_some_and(|h| h.authority().character(&pc).map(|c| c.karma) == k), "replaced");
    assert!(b.server.campaign(&campaign).is_some());
    // The GM goes on there.
    let gm = session(&gm_key, &dir.join("b-gm"), "GM", InviteLink { server: b.url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    until("the character there", || gm.replica().character(&pc).is_some()).await?;
    gm.edit_now(&pc, gain(1.0, "after the move"))?;
    until("the edit there", || b.server.campaign(&campaign).and_then(|h| h.authority().character(&pc).map(|c| c.karma)) == k.map(|k| k + 1)).await?;
    gm.close();
    let _ = (a.stop.send(()), b.stop.send(()));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// A store kept in memory: the server with its blobs outside its folders
/// (as in an S3 bucket).
#[derive(Debug, Default)]
struct MemMedia(std::sync::Mutex<std::collections::BTreeMap<(String, String), Vec<u8>>>);

impl chummer_sync::media::MediaStore for MemMedia {
    fn get(&self, c: &CampaignId, id: &chummer_core::blob::BlobId) -> std::io::Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().get(&(c.to_string(), id.0.clone())).cloned())
    }
    fn put(&self, c: &CampaignId, id: &chummer_core::blob::BlobId, bytes: &[u8]) -> std::io::Result<()> {
        assert_eq!(chummer_core::blob::BlobId::of(bytes), *id);
        self.0.lock().unwrap().insert((c.to_string(), id.0.clone()), bytes.to_vec());
        Ok(())
    }
    fn list(&self, c: &CampaignId) -> std::io::Result<Vec<(chummer_core::blob::BlobId, u64)>> {
        Ok(self.0.lock().unwrap().iter().filter(|((k, _), _)| *k == c.to_string()).map(|((_, h), b)| (chummer_core::blob::BlobId(h.clone()), b.len() as u64)).collect())
    }
    fn adopt(&self, c: &CampaignId, dir: &Path) -> std::io::Result<()> {
        for (id, _) in chummer_sync::media::files_in(dir) {
            let bytes = chummer_core::blob::Store::new(dir).get(&id).unwrap();
            self.put(c, &id, &bytes)?;
        }
        Ok(())
    }
}

/// With the blobs outside the server's folders (a bucket): an export
/// takes them from the store, an import puts them there (a copy under its
/// new id too), and a server keeping them in its folders takes them as
/// files.
#[test]
fn blobs_in_a_store_go_with_the_campaign() -> Result<()> {
    let dir = tmp("media");
    let (a_dir, b_dir, c_dir) = (dir.join("a"), dir.join("b"), dir.join("c"));
    let (ma, mb) = (Arc::new(MemMedia::default()), Arc::new(MemMedia::default()));
    let a = Server::open_with_media(&a_dir, engine(&a_dir), None, ma.clone())?;
    let campaign = CampaignId::random();
    a.create_campaign(campaign, "Pictures").map_err(anyhow::Error::msg)?;
    let picture = b"a map".to_vec();
    let id = chummer_core::blob::BlobId::of(&picture);
    use chummer_sync::media::MediaStore;
    ma.put(&campaign, &id, &picture)?;
    drop(a);
    let a = Server::open_with_media(&a_dir, engine(&a_dir), None, ma.clone())?;
    assert!(a.campaign(&campaign).unwrap().has_blob(&id), "the index read at open");
    let files = a.export_campaign(&campaign).map_err(anyhow::Error::msg)?;
    let path = chummer_sync::media::archive_path(&id);
    assert!(files.iter().any(|(p, b)| *p == path && *b == picture), "from the store");
    assert!(!a_dir.join("campaigns").join(campaign.to_string()).join("blobs").exists(), "not in the folder");
    // Into another server with a store: there, not in its folder.
    let b = Server::open_with_media(&b_dir, engine(&b_dir), None, mb.clone())?;
    b.import_campaign(&campaign, &files).map_err(anyhow::Error::msg)?;
    assert_eq!(mb.get(&campaign, &id)?, Some(picture.clone()));
    assert!(b.campaign(&campaign).unwrap().has_blob(&id));
    assert!(!b_dir.join("campaigns").join(campaign.to_string()).join("blobs").exists());
    // A copy beside it (a new id): its own.
    let copy = CampaignId::random();
    b.import_campaign_as(&copy, "Pictures (restored)", &files).map_err(anyhow::Error::msg)?;
    assert_eq!(mb.get(&copy, &id)?, Some(picture.clone()));
    // A server keeping them in its folders: as files.
    let c = Server::open(&c_dir, engine(&c_dir), None)?;
    c.import_campaign(&campaign, &files).map_err(anyhow::Error::msg)?;
    assert!(c.campaign(&campaign).unwrap().has_blob(&id));
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}
