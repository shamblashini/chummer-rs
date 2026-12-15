//! Boards on an authority server, end to end: the GM's board reaches a
//! player only once shared, without its hidden notes; a player edits a
//! board the GM lets them edit; the pictures route serves a player only
//! the pictures their boards show.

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
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::server::Server;
use chummer_sync::{PlayerConfig, PlayerSession, SyncMode};

const WAIT: Duration = Duration::from_secs(60);

fn engine(dir: &Path) -> Arc<Engine> {
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(Server::settings_dir(dir))).expect("settings"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-scenes-{name}-{}", std::process::id()));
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
async fn boards_reach_players_as_the_gm_shares_them() -> Result<()> {
    let dir = tmp("boards");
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
    assert_eq!(c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Seattle".into() }).await?, ServerReply::Done);
    drop(c);
    let session = |key: &SecretKey, name: &str, link: InviteLink| -> Result<PlayerSession> {
        let mut cfg = PlayerConfig::new(name, link);
        cfg.path = Some(dir.join(format!("{name}.replica")));
        Ok(PlayerSession::new(key.clone(), engine(&dir), cfg)?)
    };
    let gm = session(&gm_key, "GM", InviteLink { server: url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    let AdminReply::Invite { member, .. } = gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None }).await.map_err(anyhow::Error::msg)? else { bail!("an invite") };
    let anna = session(&SecretKey::generate(), "Anna", InviteLink { server: url.clone(), campaign, member: Some(member) })?;
    assert_eq!(anna.sync().await, SyncMode::Online);

    // The GM makes a board with an open note, a hidden one and a picture.
    let hub = server.campaign(&campaign).unwrap();
    let mut board = Scene::new("Leads", SceneKind::Board);
    let open = note("The fixer is lying");
    let mut secret = note("He works for Saeder-Krupp");
    secret.hidden = true;
    let (gm_token, _) = gm.blob_token().await.map_err(anyhow::Error::msg)?;
    let blob = hub.blob_put(&gm_token, b"not really a png, but bytes").map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let picture = Object::new(Layer::Objects, 300.0, 0.0, 100.0, 100.0, Kind::Image { image: BlobRef { id: blob.clone(), width: 10, height: 10 } });
    board.objects = vec![open.clone(), secret.clone(), picture.clone()];
    let id = board.id;
    gm.edit_scenes(|s| s.put(board));
    gm.sync().await;
    until("the GM's copy", || gm.replica().scenes().confirmed().contains_key(&id)).await?;
    assert_eq!(gm.replica().scenes().confirmed()[&id].objects.len(), 3);

    // Not shared yet: Anna has nothing, and may not fetch its picture.
    anna.sync().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(anna.replica().scenes().shown().is_empty());
    let (anna_token, _) = anna.blob_token().await.map_err(anyhow::Error::msg)?;
    assert_eq!(hub.blob_get(&anna_token, &blob), Err(BlobRefusal::NotFound));
    assert_eq!(hub.blob_get("made-up", &blob), Err(BlobRefusal::Unauthorized));

    // Shared: Anna sees it, without the hidden note, and gets its picture.
    gm.edit_scenes(|s| s.local(id, vec![SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Players), ..Default::default() })]));
    gm.sync().await;
    until("Anna's copy of the board", || anna.replica().scenes().shown().contains_key(&id)).await?;
    let seen: Vec<_> = anna.replica().scenes().shown()[&id].objects.iter().map(|o| o.id).collect();
    assert_eq!(seen, vec![open.id, picture.id]);
    assert_eq!(hub.blob_get(&anna_token, &blob).as_deref(), Ok(&b"not really a png, but bytes"[..]));

    // Read-only: Anna's change is refused and taken back.
    anna.edit_scenes(|s| s.local(id, vec![SceneCmd::Remove { ids: vec![open.id] }]));
    anna.sync().await;
    until("Anna's refused change to be taken back", || anna.replica().scenes().outbox().is_empty() && anna.replica().scenes().shown()[&id].objects.len() == 2).await?;

    // The GM lets players edit: Anna's note reaches the GM.
    gm.edit_scenes(|s| s.local(id, vec![SceneCmd::SetMeta(Meta { players_edit: Some(true), ..Default::default() })]));
    gm.sync().await;
    until("Anna to see she may edit", || anna.replica().scenes().shown().get(&id).is_some_and(|s| s.players_edit)).await?;
    let hers = note("Meet at the docks");
    anna.edit_scenes(|s| s.local(id, vec![SceneCmd::Add { object: hers.clone(), index: None }]));
    anna.sync().await;
    until("the GM to see Anna's note", || gm.replica().scenes().shown().get(&id).is_some_and(|s| s.get(hers.id).is_some())).await?;

    // Pings: Anna's reaches the GM; her pull is not taken; the GM's pull
    // reaches her.
    use chummer_sync::scenes::Ping;
    anna.ping(Ping { scene: id, at: [3.0, 4.0], pull: None, who: String::new() });
    until("the GM to see Anna's ping", || gm.replica().pings().iter().any(|(p, _)| p.at == [3.0, 4.0] && p.who == "Anna")).await?;
    anna.ping(Ping { scene: id, at: [9.0, 9.0], pull: Some(2.0), who: String::new() });
    gm.ping(Ping { scene: id, at: [7.0, 1.0], pull: Some(3.0), who: String::new() });
    until("Anna to be pulled", || anna.replica().pings().iter().any(|(p, _)| p.pull == Some(3.0))).await?;
    assert!(!gm.replica().pings().iter().any(|(p, _)| p.pull == Some(2.0)), "a player does not pull views");

    // Back to GM only: gone from Anna's app, and its picture too.
    gm.edit_scenes(|s| s.local(id, vec![SceneCmd::SetMeta(Meta { visibility: Some(Visibility::Gm), ..Default::default() })]));
    gm.sync().await;
    until("the board to leave Anna's app", || !anna.replica().scenes().shown().contains_key(&id)).await?;
    // A ping on a board she no longer sees is not sent on.
    let before = gm.replica().pings().len();
    anna.ping(Ping { scene: id, at: [1.0, 1.0], pull: None, who: String::new() });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(gm.replica().pings().len(), before);
    assert_eq!(hub.blob_get(&anna_token, &blob), Err(BlobRefusal::NotFound));

    gm.close();
    anna.close();
    let _ = stop.send(());
    let _ = task.await;
    let _ = std::fs::remove_dir_all(dir);
    Ok(())
}
