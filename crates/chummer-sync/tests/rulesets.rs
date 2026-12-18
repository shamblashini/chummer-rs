//! A campaign's rulesets (settings presets) on an authority server: the
//! GM's edits reach every member at once, each campaign keeps its own,
//! and required rules hold whatever a player does.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use chummer_core::character::Character;
use chummer_core::command;
use chummer_core::engine::Engine;
use chummer_net::client::Connection;
use chummer_net::invite::{CampaignId, InviteLink, ServerUrl};
use chummer_net::wire::{ServerReply, ServerRequest};
use chummer_net::SecretKey;
use chummer_sync::msg::{AdminReply, AdminRequest, CampaignRules, SharedPreset};
use chummer_sync::server::Server;
use chummer_sync::{CharacterId, PlayerConfig, PlayerSession, SyncMode};

const WAIT: Duration = Duration::from_secs(60);

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-rulesets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// An engine with its own (empty) settings folder.
fn engine(dir: &Path) -> Arc<Engine> {
    std::fs::create_dir_all(dir).unwrap();
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(dir.to_path_buf())).expect("settings"))
}

fn munin() -> Character {
    Character::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5")).unwrap()
}

/// Real rules: the built-in Standard preset under another name, with
/// `karma` nuyen per karma.
fn rules(name: &str, nuyen_per_karma: u32) -> String {
    let lib = Engine::load().unwrap().settings();
    let std = lib.presets.iter().find(|p| p.is_builtin() && p.name() == "Standard").expect("Standard");
    let mut raw = std.raw.clone();
    raw.name = "settings".into();
    raw.set_child_text("name", name);
    raw.set_child_text("id", format!("00000000-0000-0000-0000-{:012}", nuyen_per_karma));
    raw.set_child_text("nuyenperbpwftm", nuyen_per_karma.to_string());
    raw.to_xml_string()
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

/// The rules XML `s`'s membership carries for `key`.
fn shared(s: &PlayerSession, key: &str) -> Option<String> {
    s.replica().membership()?.presets.iter().find(|p| p.key == key).and_then(|p| p.xml.clone())
}

struct Table {
    url: ServerUrl,
    gm: PlayerSession,
    player: PlayerSession,
    player_key: SecretKey,
    campaign: CampaignId,
    _stop: tokio::sync::oneshot::Sender<()>,
}

async fn table(dir: &Path, gm_key: &SecretKey, url: Option<ServerUrl>, srv: Option<&Server>) -> Result<(Table, Option<Server>)> {
    let (url, stop, server) = match url {
        Some(u) => (u, tokio::sync::oneshot::channel().0, None),
        None => {
            let server = Server::open(&dir.join("server"), engine(&Server::settings_dir(&dir.join("server"))), Some("key".into()))?;
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            let url: ServerUrl = format!("http://{}", listener.local_addr()?).parse()?;
            let (stop, rx) = tokio::sync::oneshot::channel::<()>();
            tokio::spawn(server.clone().serve(listener, async move {
                let _ = rx.await;
            }));
            (url, stop, Some(server))
        }
    };
    let _ = srv;
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;
    let (c, _) = Connection::connect(&url, gm_key, tls).await?;
    if !c.is_admin() {
        c.server_request(ServerRequest::Claim { setup_key: "key".into(), name: "GM".into() }).await?;
    }
    let campaign = CampaignId::random();
    assert_eq!(c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Test".into() }).await?, ServerReply::Done);
    drop(c);
    let tag = campaign.to_string();
    let session = |key: &SecretKey, name: &str, link: InviteLink| -> Result<PlayerSession> {
        let mut cfg = PlayerConfig::new(name, link);
        cfg.path = Some(dir.join(format!("{name}-{tag}.replica")));
        Ok(PlayerSession::new(key.clone(), engine(&dir.join(format!("{name}-{tag}-settings"))), cfg)?)
    };
    let gm = session(gm_key, "GM", InviteLink { server: url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    let AdminReply::Invite { member, .. } = admin(&gm, AdminRequest::CreateInvite { label: "P".into(), assign: None, expires: None }).await? else { bail!("an invite") };
    let player_key = SecretKey::generate();
    let player = session(&player_key, "Player", InviteLink { server: url.clone(), campaign, member: Some(member) })?;
    assert_eq!(player.sync().await, SyncMode::Online);
    Ok((Table { url, gm, player, player_key, campaign, _stop: stop }, server))
}

fn preset(key: &str, xml: &str) -> SharedPreset {
    SharedPreset { key: key.into(), name: String::new(), hash: *blake3::hash(xml.as_bytes()).as_bytes(), xml: Some(xml.into()) }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gm_edit_reaches_players_at_once() -> Result<()> {
    let dir = tmp("edit");
    let gm_key = SecretKey::generate();
    let (t, server) = table(&dir, &gm_key, None, None).await?;
    let v1 = rules("House", 2000);
    admin(&t.gm, AdminRequest::SetPresets(vec![preset("house.xml", &v1)])).await?;
    admin(&t.gm, AdminRequest::SetRules(Some(CampaignRules { preset: "house.xml".into(), required: false }))).await?;
    until("the player to have the rules", || shared(&t.player, "house.xml").is_some()).await?;
    // The GM edits them; nobody does anything else.
    let base = t.player.replica().membership().unwrap().presets.iter().find(|p| p.key == "house.xml").unwrap().hash;
    let v2 = rules("House", 2500);
    admin(&t.gm, AdminRequest::PutRuleset { key: "house.xml".into(), xml: v2.clone(), base: Some(base) }).await?;
    until("the edit to reach the player", || shared(&t.player, "house.xml").is_some_and(|x| x.contains("<nuyenperbpwftm>2500<"))).await?;
    // On disk before it was answered: a crash keeps it.
    let file = chummer_sync::hub::campaign_dir(&dir.join("server").join("campaigns"), &t.campaign).join(chummer_sync::hub::AUTHORITY_FILE);
    let saved = chummer_sync::Authority::load(&file)?;
    assert!(saved.rulesets().any(|r| r.key == "house.xml" && r.xml.contains("<nuyenperbpwftm>2500<")), "saved with the campaign");
    // An edit made on the old copy (another device) is refused...
    assert!(admin(&t.gm, AdminRequest::PutRuleset { key: "house.xml".into(), xml: rules("House", 3000), base: Some(base) }).await.is_err(), "a stale edit");
    // ... and so is the same file of the GM's brought in again.
    admin(&t.gm, AdminRequest::SetPresets(vec![preset("house.xml", &v1)])).await?;
    assert!(admin(&t.player, AdminRequest::SetPresets(vec![preset("house.xml", &v1)])).await.is_err(), "a player's with other rules");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(shared(&t.player, "house.xml").is_some_and(|x| x.contains("<nuyenperbpwftm>2500<")), "the campaign's copy stays");
    // The GM's own copy is the campaign's too.
    until("the GM's copy", || shared(&t.gm, "house.xml").is_some_and(|x| x.contains("<nuyenperbpwftm>2500<"))).await?;

    // Another campaign on the same server with rules of the same name
    // keeps its own.
    let (other, _) = table(&dir.join("b"), &gm_key, Some(t.url.clone()), server.as_ref()).await?;
    admin(&other.gm, AdminRequest::SetPresets(vec![preset("house.xml", &rules("House", 9000))])).await?;
    admin(&other.gm, AdminRequest::SetRules(Some(CampaignRules { preset: "house.xml".into(), required: false }))).await?;
    until("the other player to have theirs", || shared(&other.player, "house.xml").is_some_and(|x| x.contains("<nuyenperbpwftm>9000<"))).await?;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let _ = admin(&t.player, AdminRequest::State).await;
    assert!(shared(&t.player, "house.xml").is_some_and(|x| x.contains("<nuyenperbpwftm>2500<")), "the first campaign keeps its rules");
    let _ = (t.campaign, other.campaign);
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn required_rules_hold_through_a_revert() -> Result<()> {
    let dir = tmp("revert");
    let gm_key = SecretKey::generate();
    let (t, _server) = table(&dir, &gm_key, None, None).await?;
    let own = CharacterId::new("own");
    admin(&t.player, AdminRequest::AddCharacter { id: own.clone(), owner: Some(t.player_key.public()), snapshot: command::snapshot(&munin()) }).await?;
    until("the player's character", || t.player.replica().character(&own).is_some()).await?;
    let before = t.player.replica().version(&own).unwrap();
    admin(&t.gm, AdminRequest::SetPresets(vec![preset("house.xml", &rules("House", 2000))])).await?;
    admin(&t.gm, AdminRequest::SetRules(Some(CampaignRules { preset: "house.xml".into(), required: true }))).await?;
    until("the character on the rules", || t.player.replica().character(&own).is_some_and(|c| c.field("settings") == "house.xml")).await?;
    // Back to the version before the switch: the rules stay.
    let _ = admin(&t.player, AdminRequest::Restore { id: own.clone(), version: before }).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let _ = admin(&t.player, AdminRequest::State).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(t.player.replica().character(&own).map(|c| c.field("settings")).as_deref(), Some("house.xml"));
    Ok(())
}
