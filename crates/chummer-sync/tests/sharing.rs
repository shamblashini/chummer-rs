//! Sharing with chosen players, end to end: a board and the knowledge base
//! shared with one player reach that player and no other. The other is
//! sent nothing of them, may not change or ping the board, and may not
//! fetch their pictures or the pack.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chummer_core::blob::BlobRef;
use chummer_core::campaign::scene::{Kind, Layer, Meta, Object, Rgba, Scene, SceneCmd, SceneKind, Visibility};
use chummer_core::engine::Engine;
use chummer_net::client::Connection;
use chummer_net::invite::{CampaignId, InviteLink, ServerUrl};
use chummer_net::wire::{ServerReply, ServerRequest};
use chummer_net::SecretKey;
use chummer_sync::hub::BlobRefusal;
use chummer_sync::knowledge::KnowledgeRequest;
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::scenes::Ping;
use chummer_sync::server::Server;
use chummer_sync::{PlayerConfig, PlayerSession, SyncMode};

const WAIT: Duration = Duration::from_secs(60);

fn engine(dir: &Path) -> Arc<Engine> {
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(Server::settings_dir(dir))).expect("settings"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-sharing-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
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

fn note(t: &str) -> Object {
    Object::new(Layer::Objects, 0.0, 0.0, 200.0, 200.0, Kind::Note { text: t.into(), color: Rgba::NOTES[0] })
}

#[tokio::test(flavor = "multi_thread")]
async fn boards_and_knowledge_reach_only_the_chosen_players() -> Result<()> {
    let dir = tmp("chosen");
    let srv_dir = dir.join("server");
    let server = Server::open(&srv_dir, engine(&srv_dir), Some("let-me-in".into()))?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url: ServerUrl = format!("http://{}", listener.local_addr()?).parse()?;
    let (stop, rx) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::spawn(server.clone().serve(listener, async move {
        let _ = rx.await;
    }));
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;
    let gm_key = SecretKey::generate();
    let (c, _) = Connection::connect(&url, &gm_key, tls.clone()).await?;
    c.server_request(ServerRequest::Claim { setup_key: "let-me-in".into(), name: "GM".into() }).await?;
    let campaign = CampaignId::random();
    assert_eq!(c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Test".into() }).await?, ServerReply::Done);
    drop(c);
    let session = |key: &SecretKey, name: &str, link: InviteLink| -> Result<PlayerSession> {
        let mut cfg = PlayerConfig::new(name, link);
        cfg.path = Some(dir.join(format!("{name}.replica")));
        Ok(PlayerSession::new(key.clone(), engine(&dir), cfg)?)
    };
    let gm = session(&gm_key, "GM", InviteLink { server: url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    let mut players = Vec::new();
    for name in ["Anna", "Bob"] {
        let AdminReply::Invite { member, .. } = gm.admin(AdminRequest::CreateInvite { label: name.into(), assign: None, expires: None }).await.map_err(anyhow::Error::msg)? else { bail!("an invite") };
        let key = SecretKey::generate();
        let s = session(&key, name, InviteLink { server: url.clone(), campaign, member: Some(member) })?;
        assert_eq!(s.sync().await, SyncMode::Online);
        players.push((s, chummer_sync::notes::member_key(&key.public())));
    }
    let [(anna, anna_key), (bob, _)] = &players[..] else { unreachable!() };
    let hub = server.campaign(&campaign).unwrap();
    let (anna_token, _) = anna.blob_token().await.map_err(anyhow::Error::msg)?;
    let (bob_token, _) = bob.blob_token().await.map_err(anyhow::Error::msg)?;

    // A board with a picture, shared with every player first.
    let (gm_token, _) = gm.blob_token().await.map_err(anyhow::Error::msg)?;
    let blob = hub.blob_put(&gm_token, b"picture bytes").map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut board = Scene::new("Docks", SceneKind::Board);
    board.visibility = Visibility::Players;
    board.players_edit = true;
    let open = note("Meet at the pier");
    board.objects = vec![open.clone(), Object::new(Layer::Objects, 300.0, 0.0, 100.0, 100.0, Kind::Image { image: BlobRef { id: blob.clone(), width: 10, height: 10 } })];
    let id = board.id;
    gm.edit_scenes(|s| s.put(board));
    gm.sync().await;
    until("Bob's copy", || bob.replica().scenes().shown().contains_key(&id)).await?;

    // Narrowed to Anna: gone from Bob's app, kept in Anna's.
    gm.edit_scenes(|s| s.local(id, vec![SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Members(vec![anna_key.clone()])), ..Default::default() })]));
    gm.sync().await;
    until("the board to leave Bob's app", || !bob.replica().scenes().shown().contains_key(&id)).await?;
    until("Anna to keep it", || anna.replica().scenes().shown().get(&id).is_some_and(|s| matches!(&s.visibility, Visibility::Members(m) if m == &vec![anna_key.clone()]))).await?;
    assert_eq!(hub.blob_get(&bob_token, &blob), Err(BlobRefusal::NotFound), "not Bob's picture");
    assert!(hub.blob_get(&anna_token, &blob).is_ok());

    // Bob's change and ping are refused; Anna's are taken.
    let pings = gm.replica().pings().len();
    bob.ping(Ping { scene: id, at: [5.0, 5.0], pull: None, who: String::new() });
    let mut sneaky = note("Bob was here");
    sneaky.x = 9.0;
    bob.edit_scenes(|s| s.local(id, vec![SceneCmd::Add { object: sneaky.clone(), index: None }]));
    bob.sync().await;
    until("Bob's change refused", || bob.replica().scenes().outbox().is_empty()).await?;
    anna.ping(Ping { scene: id, at: [3.0, 4.0], pull: None, who: String::new() });
    until("the GM to see Anna's ping", || gm.replica().pings().iter().any(|(p, _)| p.at == [3.0, 4.0])).await?;
    assert_eq!(gm.replica().pings().len(), pings + 1, "Bob's ping was not passed on");
    gm.sync().await;
    assert!(gm.replica().scenes().confirmed()[&id].get(sneaky.id).is_none(), "Bob's note refused");

    // The knowledge base: a pack, for Anna alone.
    let pack = hub.blob_put(&gm_token, b"a knowledge pack").map_err(|e| anyhow::anyhow!("{e:?}"))?;
    gm.share_knowledge(KnowledgeRequest::Audience(Some(vec![anna_key.clone()])));
    gm.share_knowledge(KnowledgeRequest::Pack(pack.clone()));
    gm.sync().await;
    until("Anna's pack", || anna.replica().knowledge().is_some_and(|k| k.pack.as_ref() == Some(&pack))).await?;
    bob.sync().await;
    until("Bob's state", || bob.replica().knowledge().is_some_and(|k| k.rev >= 2)).await?;
    assert!(bob.replica().knowledge().unwrap().pack.is_none(), "no pack id for Bob");
    assert_eq!(hub.blob_get(&bob_token, &pack), Err(BlobRefusal::NotFound), "not Bob's pack");
    assert!(hub.blob_get(&anna_token, &pack).is_ok());
    // Every player: Bob gets it too.
    gm.share_knowledge(KnowledgeRequest::Audience(None));
    gm.sync().await;
    until("Bob's pack", || bob.replica().knowledge().is_some_and(|k| k.pack.as_ref() == Some(&pack))).await?;

    gm.close();
    for (p, _) in &players {
        p.close();
    }
    let _ = stop.send(());
    let _ = task.await;
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}
