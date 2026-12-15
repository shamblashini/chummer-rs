//! The GM's knowledge base on an authority server, end to end: the pack
//! and later changes reach the campaign's player; a player may not share
//! one; only members may download the pack. The entries are invented.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chummer_core::engine::Engine;
use chummer_core::knowledge::pack::{self, Op};
use chummer_core::knowledge::{Edit, Entry, View};
use chummer_core::sources::SourceRef;
use chummer_net::client::Connection;
use chummer_net::invite::{CampaignId, InviteLink, ServerUrl};
use chummer_net::wire::{ServerReply, ServerRequest};
use chummer_net::SecretKey;
use chummer_sync::hub::BlobRefusal;
use chummer_sync::knowledge::KnowledgeRequest;
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::server::Server;
use chummer_sync::{PlayerConfig, PlayerSession, SyncMode};

const WAIT: Duration = Duration::from_secs(60);

fn engine(dir: &Path) -> Arc<Engine> {
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(Server::settings_dir(dir))).expect("settings"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-knowledge-{name}-{}", std::process::id()));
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

#[tokio::test(flavor = "multi_thread")]
async fn the_gms_knowledge_base_reaches_members_only() -> Result<()> {
    let dir = tmp("kb");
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
    let AdminReply::Invite { member, .. } = gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None }).await.map_err(anyhow::Error::msg)? else { bail!("an invite") };
    let anna = session(&SecretKey::generate(), "Anna", InviteLink { server: url.clone(), campaign, member: Some(member) })?;
    assert_eq!(anna.sync().await, SyncMode::Online);
    until("Anna to learn there is no knowledge base yet", || anna.replica().knowledge().is_some_and(|k| k.pack.is_none())).await?;

    // The GM uploads a pack and shares it.
    let hub = server.campaign(&campaign).unwrap();
    let widget = View { entry: Entry::item("gear.xml", "w1", "Widget", &SourceRef { book: "XB".into(), page: 3 }, "An invented widget.".into()), edit: None };
    let bytes = pack::encode(std::slice::from_ref(&widget));
    let (gm_token, _) = gm.blob_token().await.map_err(anyhow::Error::msg)?;
    let (anna_token, _) = anna.blob_token().await.map_err(anyhow::Error::msg)?;
    let id = hub.blob_put(&gm_token, &bytes).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    assert_eq!(hub.blob_get(&anna_token, &id), Err(BlobRefusal::NotFound), "not shared yet");
    gm.share_knowledge(KnowledgeRequest::Pack(id.clone()));
    gm.sync().await;
    until("Anna to get the pack", || anna.replica().knowledge().is_some_and(|k| k.pack.as_ref() == Some(&id))).await?;
    let got = hub.blob_get(&anna_token, &id).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    assert_eq!(pack::decode(&got).map_err(anyhow::Error::msg)?, vec![widget.clone()]);
    assert_eq!(hub.blob_get("made-up", &id), Err(BlobRefusal::Unauthorized), "a stranger gets nothing");

    // A change goes as an operation.
    let op = Op::Edit { key: widget.entry.key.clone(), edit: Edit { title: "Widget".into(), tags: vec!["house rule".into()], text: "A blue invented widget.".into() } };
    gm.share_knowledge(KnowledgeRequest::Ops(vec![op.clone()]));
    gm.sync().await;
    until("Anna to get the change", || anna.replica().knowledge().is_some_and(|k| k.ops == vec![op.clone()])).await?;
    let mut views = pack::decode(&got).map_err(anyhow::Error::msg)?;
    for o in &anna.replica().knowledge().unwrap().ops {
        pack::apply(&mut views, o);
    }
    assert_eq!(views[0].text(), "A blue invented widget.");

    // A player cannot share one.
    let before = anna.replica().knowledge().cloned();
    anna.share_knowledge(KnowledgeRequest::Clear);
    anna.sync().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    gm.sync().await;
    assert_eq!(gm.replica().knowledge().map(|k| k.rev), before.map(|k| k.rev), "unchanged");

    // Kept on the server across a restart.
    assert_eq!(chummer_sync::knowledge::KnowledgeStore::open(&srv_dir.join("campaigns").join(campaign.to_string()).join("knowledge.json")).state().pack, Some(id.clone()));

    let _ = stop.send(());
    let _ = task.await;
    Ok(())
}
