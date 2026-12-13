//! Authority servers (`chummer_sync::server`): a campaign hosted in the
//! GM's app moves to a server; the player's link keeps working, the GM's
//! app connects to it as a GM-role member and edits every character; the
//! campaign comes back.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::Result;
use chummer_core::campaign::{Campaign, Member, MemberKind};
use chummer_core::career::ManualExpense;
use chummer_core::character::Character;
use chummer_core::command::Command;
use chummer_core::engine::Engine;
use chummer_net::invite::InviteLink;
use chummer_net::node::bind;
use chummer_net::{Endpoint, SecretKey};
use chummer_relay::{CertMode, Config, ManualClock, RelayNode};
use chummer_sync::{hosted, server, Event, HostedCampaign, Node, PlayerConfig, PlayerSession, SyncMode};

const T0: u64 = 1_800_000_000;
const WAIT: Duration = Duration::from_secs(30);

fn engine() -> Arc<Engine> {
    static E: OnceLock<Arc<Engine>> = OnceLock::new();
    E.get_or_init(|| Arc::new(Engine::load().expect("game data"))).clone()
}

fn munin(karma: i32) -> Character {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests/fixtures/Munin_Career.chum5");
    let mut ch = Character::load(&p).unwrap();
    ch.karma = karma;
    ch
}

fn gain(amount: f64, reason: &str) -> Command {
    Command::ManualExpense { karma: true, gain: true, expense: ManualExpense { amount, reason: reason.into(), ..Default::default() } }
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-sync-it-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

async fn relay(name: &str, tweak: impl FnOnce(&mut Config)) -> Result<RelayNode> {
    let mut cfg = Config {
        hostname: "127.0.0.1".into(),
        data_dir: tmp(&format!("relay-{name}")),
        http_bind: "127.0.0.1:0".parse()?,
        https_bind: "127.0.0.1:0".parse()?,
        qad_bind: "127.0.0.1:0".parse()?,
        mailbox_port: 0,
        ..Config::default()
    };
    cfg.tls.cert_mode = CertMode::SelfSigned;
    tweak(&mut cfg);
    let node = RelayNode::spawn(cfg, Arc::new(ManualClock::new(T0))).await?;
    node.wait_online(WAIT).await?;
    Ok(node)
}

#[allow(dead_code)]
async fn endpoint(relay: &RelayNode, key: SecretKey, alpns: Vec<Vec<u8>>) -> Result<Endpoint> {
    let ep = bind(key, &relay.client_config(), alpns).await?;
    tokio::time::timeout(WAIT, ep.online()).await?;
    Ok(ep)
}

async fn until(what: impl Fn() -> bool) -> Result<()> {
    tokio::time::timeout(WAIT, async {
        while !what() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await?;
    Ok(())
}

async fn wait_for(s: &PlayerSession, what: impl Fn(&Event) -> bool) -> Result<Event> {
    tokio::time::timeout(WAIT, async {
        loop {
            match s.next_event().await {
                Some(e) if what(&e) => return Ok(e),
                Some(_) => {}
                None => anyhow::bail!("session ended"),
            }
        }
    })
    .await?
}


fn session(node: &Node, key: &SecretKey, name: &str, link: InviteLink, file: std::path::PathBuf) -> Result<PlayerSession> {
    let mut cfg = PlayerConfig::new(name, link);
    cfg.mailbox = node.mailbox_id();
    cfg.path = Some(file);
    cfg.connect_timeout = Duration::from_secs(5);
    Ok(PlayerSession::new(node.endpoint().clone(), key.clone(), engine(), cfg)?)
}

#[tokio::test(flavor = "multi_thread")]
async fn campaign_moves_to_a_server_and_back() -> Result<()> {
    let relay = relay("server", |_| {}).await?;
    let engine = engine();
    let dir = tmp("server-gm");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("Seattle.chummercampaign");
    let mut campaign = Campaign::new("Seattle");
    let pc = campaign.add(Member::embedded(MemberKind::Player, &munin(10)));
    let npc = campaign.add(Member::embedded(MemberKind::Npc, &munin(0)));
    campaign.save(&file)?;
    let (pc, npc) = (hosted::character_id(pc), hosted::character_id(npc));

    // The GM's app hosts it and invites Alice, who gets the player character.
    let gm_key = SecretKey::generate();
    let (h, _) = HostedCampaign::open(&campaign, &file, engine.clone(), gm_key.clone(), "GM", |_| None)?;
    let host_id = h.secret().public();
    let app = Node::start(h.secret().clone(), relay.client_config()).await?;
    app.serve(&h.host);
    let (_, link) = h.create_invite("Alice", Some(pc.clone()), None, Some(&app));
    let link: InviteLink = link.to_string().parse()?;
    assert_eq!(link.host, host_id);
    let p_key = SecretKey::generate();
    let p_node = Node::start(p_key.clone(), relay.client_config()).await?;
    let alice = session(&p_node, &p_key, "Alice", link, tmp("server-p").join("campaign.replica"))?;
    assert_eq!(alice.sync().await, SyncMode::Online);
    wait_for(&alice, |e| *e == Event::Updated(pc.clone())).await?;

    // Moving it while the app hosts would leave two authorities: the app
    // stops first. The server gets the authority and the host key only.
    app.stop_serving();
    h.host.save()?;
    drop(h);
    let server_dir = tmp("server-dir");
    let moved = server::export(&file, &campaign, &gm_key, "The GM", &engine, &server_dir, "table.example.org")?;
    assert_eq!(moved.host, host_id, "the address does not change");
    assert_eq!(hosted::moved_to(&file).as_deref(), Some("table.example.org"));
    assert!(matches!(HostedCampaign::open(&campaign, &file, engine.clone(), gm_key.clone(), "GM", |_| None), Err(hosted::HostedError::Moved(_))), "the app may not host it now");
    // A copy of what left, to take back by mistake later.
    let stale = tmp("server-stale").join("old.authority");
    std::fs::create_dir_all(stale.parent().unwrap())?;
    std::fs::copy(&moved.authority, &stale)?;
    let found: Vec<server::Found> = server::scan(&server_dir).into_iter().collect::<Result<_, _>>().map_err(|(p, e)| anyhow::anyhow!("{}: {e}", p.display()))?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].key.public(), host_id);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&moved.hostkey)?.permissions().mode() & 0o777, 0o600, "the host key is private");
    }
    drop(app);

    // The server serves it; Alice reconnects with the link she has.
    let srv = server::Served::start(&found[0], engine.clone(), relay.client_config()).await.map_err(anyhow::Error::msg)?;
    assert_eq!(srv.node.id(), host_id);
    // Her app tries again now and then; here, now.
    assert_eq!(alice.sync().await, SyncMode::Online, "the same link reaches the server");
    alice.edit_now(&pc, Command::SetField { key: "alias".into(), value: "Raven".into() })?;
    until(|| srv.host.authority().character(&pc).is_some_and(|c| c.field("alias") == "Raven")).await?;

    // The GM's app connects like a member and gets every character.
    let gm_node = Node::start(gm_key.clone(), relay.client_config()).await?;
    let gm = session(&gm_node, &gm_key, "The GM", moved.gm_link.clone(), tmp("server-gm-app").join("campaign.replica"))?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    until(|| gm.replica().characters().count() == 2).await?;
    assert!(gm.replica().character(&npc).is_some(), "the GM sees the NPC");
    // The GM edits Alice's character and the NPC through the server.
    gm.edit_now(&pc, gain(100.0, "Good run"))?;
    gm.edit_now(&npc, Command::SetField { key: "alias".into(), value: "Fixer".into() })?;
    until(|| alice.replica().character(&pc).is_some_and(|c| c.karma == 110)).await?;
    until(|| srv.host.authority().character(&npc).is_some_and(|c| c.field("alias") == "Fixer")).await?;
    assert!(alice.replica().character(&npc).is_none(), "the NPC stays the GM's");
    assert!(gm.is_online());

    // Back home: the server stops, the GM takes its copy back and hosts again.
    srv.host.save()?;
    srv.node.stop_serving();
    let server_copy = srv.path.clone();
    drop(srv);
    // The copy that left has nothing newer: refused unless anyway.
    assert!(matches!(server::take_back(&file, &campaign, &gm_key, &engine, &stale, false), Err(server::MoveError::Unchanged)));
    server::take_back(&file, &campaign, &gm_key, &engine, &server_copy, false)?;
    assert_eq!(hosted::moved_to(&file), None);
    let (h, _) = HostedCampaign::open(&campaign, &file, engine.clone(), gm_key.clone(), "GM", |_| None)?;
    assert_eq!(h.secret().public(), host_id);
    let a = h.host.authority();
    assert_eq!(a.character(&pc).unwrap().karma, 110);
    assert_eq!(a.character(&npc).unwrap().field("alias"), "Fixer");
    assert!(!a.members().contains_key(&gm_key.public()), "the GM's node is no member while the app hosts");
    Ok(())
}

/// A campaign whose address is the GM's own node key (made before host
/// keys) cannot move: that key must not leave the GM's machine.
#[tokio::test(flavor = "multi_thread")]
async fn a_campaign_on_the_gms_own_key_stays() -> Result<()> {
    let engine = engine();
    let dir = tmp("server-legacy");
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("Old.chummercampaign");
    let campaign = Campaign::new("Old");
    campaign.save(&file)?;
    let gm_key = SecretKey::generate();
    let mut a = chummer_sync::Authority::new(hosted::campaign_id(&campaign), gm_key.public(), "GM");
    a.save(&hosted::authority_path(&file))?;
    let (h, _) = HostedCampaign::open(&campaign, &file, engine.clone(), gm_key.clone(), "GM", |_| None)?;
    assert_eq!(h.secret().public(), gm_key.public(), "it keeps its address");
    drop(h);
    let r = server::export(&file, &campaign, &gm_key, "GM", &engine, &tmp("server-legacy-out"), "x");
    assert!(matches!(r, Err(server::MoveError::OwnAddress)), "{r:?}");
    assert_eq!(hosted::moved_to(&file), None);
    Ok(())
}
