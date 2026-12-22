//! AI assistants and the notes vault (`POST /mcp`), raw JSON-RPC over
//! HTTP against a server in-process: the handshake, the tools, a stale
//! rev kept as a conflict copy, a player's page refused, the GM undoing
//! the AI's changes from the app, players never sent before copies or
//! secret blocks, a revoked key refused, before copies kept by an export,
//! and the server inside the app refusing it all.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use chummer_core::campaign::notes::{NotePage, NoteShare};
use chummer_core::engine::Engine;
use chummer_net::client::Connection;
use chummer_net::invite::{CampaignId, InviteLink, ServerUrl};
use chummer_net::wire::{ServerReply, ServerRequest};
use chummer_net::SecretKey;
use chummer_sync::msg::{AdminReply, AdminRequest};
use chummer_sync::server::Server;
use chummer_sync::{PlayerConfig, PlayerSession, SyncMode};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const WAIT: Duration = Duration::from_secs(90);

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("chummer-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn engine(dir: &Path) -> Arc<Engine> {
    Arc::new(Engine::load().expect("game data").with_settings_dir(Some(Server::settings_dir(dir))).expect("settings"))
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

/// A server (serving AI assistants or not), a campaign on it, and the GM
/// in it.
async fn start(dir: &Path, ai: bool) -> Result<(Server, ServerUrl, CampaignId, PlayerSession, SecretKey)> {
    let srv = dir.join("server");
    let server = Server::open(&srv, engine(&srv), Some("let-me-in".into()))?;
    if ai {
        server.enable_ai();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url: ServerUrl = format!("http://{}", listener.local_addr()?).parse()?;
    tokio::spawn(server.clone().serve(listener, std::future::pending()));
    let tls = chummer_net::config::tls_config(&[]).map_err(anyhow::Error::msg)?;
    let gm_key = SecretKey::generate();
    let (c, _) = Connection::connect(&url, &gm_key, tls).await?;
    assert_eq!(c.server_request(ServerRequest::Claim { setup_key: "let-me-in".into(), name: "GM".into() }).await?, ServerReply::Done);
    let campaign = CampaignId::random();
    c.server_request(ServerRequest::CreateCampaign { id: campaign, name: "Test".into() }).await?;
    drop(c);
    let gm = session(&gm_key, dir, "GM", InviteLink { server: url.clone(), campaign, member: None })?;
    assert_eq!(gm.sync().await, SyncMode::Online);
    Ok((server, url, campaign, gm, gm_key))
}

fn session(key: &SecretKey, dir: &Path, name: &str, link: InviteLink) -> Result<PlayerSession> {
    let mut cfg = PlayerConfig::new(name, link);
    cfg.path = Some(dir.join(format!("{name}.replica")));
    Ok(PlayerSession::new(key.clone(), engine(&dir.join("server")), cfg)?)
}

/// One raw HTTP POST to `/mcp`: the status, the headers (lower case) and
/// the body.
async fn post(url: &ServerUrl, key: Option<&str>, body: &Value) -> Result<(u16, String, String)> {
    let addr = url.to_string().trim_start_matches("http://").trim_end_matches('/').to_owned();
    let mut s = tokio::net::TcpStream::connect(&addr).await?;
    let body = body.to_string();
    let auth = key.map(|k| format!("Authorization: Bearer {k}\r\n")).unwrap_or_default();
    let req = format!("POST /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    s.write_all(req.as_bytes()).await?;
    let mut out = Vec::new();
    s.read_to_end(&mut out).await?;
    let text = String::from_utf8(out)?;
    let (head, rest) = text.split_once("\r\n\r\n").context("an HTTP answer")?;
    let status: u16 = head.split(' ').nth(1).context("a status")?.parse()?;
    // (Chunked or not: the JSON is the part between the braces.)
    let body = match (rest.find(['{', '[']), rest.rfind(['}', ']'])) {
        (Some(a), Some(b)) if head.to_lowercase().contains("application/json") => rest[a..=b].to_owned(),
        _ => rest.to_owned(),
    };
    Ok((status, head.to_lowercase(), body))
}

struct Ai {
    url: ServerUrl,
    key: String,
    next: u64,
}

impl Ai {
    async fn rpc(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next += 1;
        let (status, _, body) = post(&self.url, Some(&self.key), &json!({"jsonrpc": "2.0", "id": self.next, "method": method, "params": params})).await?;
        anyhow::ensure!(status == 200, "{method}: HTTP {status}: {body}");
        let v: Value = serde_json::from_str(&body)?;
        anyhow::ensure!(v["id"] == json!(self.next), "{v}");
        Ok(v)
    }

    /// A tool's text, and whether it is an error.
    async fn tool(&mut self, name: &str, args: Value) -> Result<(String, bool)> {
        let v = self.rpc("tools/call", json!({"name": name, "arguments": args})).await?;
        let r = &v["result"];
        Ok((r["content"][0]["text"].as_str().context("text")?.to_owned(), r["isError"].as_bool().unwrap_or(false)))
    }

    async fn ok(&mut self, name: &str, args: Value) -> Result<String> {
        let (t, err) = self.tool(name, args).await?;
        anyhow::ensure!(!err, "{name}: {t}");
        Ok(t)
    }
}

fn page_by(s: &PlayerSession, title: &str) -> Option<NotePage> {
    let r = s.replica();
    let p = r.notes().shown().values().find(|p| p.title == title).cloned();
    p
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ai_assistant_works_on_the_vault() -> Result<()> {
    let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).with_test_writer().try_init();
    let dir = tmp("e2e");
    let (server, url, campaign, gm, _) = start(&dir, true).await?;

    // A player, Anna, with a diary of her own.
    let AdminReply::Invite { member, .. } = gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None }).await.map_err(anyhow::Error::msg)? else { bail!("an invite") };
    let anna = session(&SecretKey::generate(), &dir, "Anna", InviteLink { server: url.clone(), campaign, member: Some(member) })?;
    assert_eq!(anna.sync().await, SyncMode::Online);
    let diary = NotePage::new("Anna's diary", None);
    anna.edit_notes(|n| n.put(diary.clone()));
    anna.sync_soon();
    // The GM's own page, made in the app.
    let mut docks = NotePage::new("Docks", None);
    docks.folder = "Places".into();
    docks.body = "Rainy. #run-1\n".into();
    gm.edit_notes(|n| n.put(docks.clone()));
    gm.sync_soon();
    until("both pages on the server", || server.campaign(&campaign).is_some_and(|h| h.notes().pages().count() == 2)).await?;

    // ----- a key -----
    let AdminReply::AiKey { id: key_id, secret } = gm.admin(AdminRequest::CreateAiKey { label: "Claude".into() }).await.map_err(anyhow::Error::msg)? else { bail!("a key") };
    assert!(!format!("{secret:?}").contains(&secret.0[20..]), "not in logs");
    until("the GM's list of keys", || gm.replica().gm_state().is_some_and(|s| s.ai_keys.iter().any(|k| k.id == key_id && k.label == "Claude"))).await?;
    let mut ai = Ai { url: url.clone(), key: secret.0.clone(), next: 0 };

    // ----- no key, a wrong key -----
    let (status, head, _) = post(&url, None, &json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).await?;
    assert_eq!(status, 401);
    assert!(head.contains("www-authenticate: bearer"), "{head}");
    // (Its last digit changed: never the same digit again.)
    let wrong = format!("{}{}", &secret.0[..secret.0.len() - 1], if secret.0.ends_with('0') { '1' } else { '0' });
    assert_eq!(post(&url, Some(&wrong), &json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).await?.0, 401);

    // ----- the handshake -----
    let init = ai.rpc("initialize", json!({"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}})).await?;
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26", "echoed");
    let init = ai.rpc("initialize", json!({"protocolVersion": "2099-01-01"})).await?;
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18", "else the newest");
    let (status, _, _) = post(&url, Some(&ai.key), &json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).await?;
    assert_eq!(status, 202);
    let tools = ai.rpc("tools/list", json!({})).await?;
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 13, "{names:?}");
    assert!(ai.rpc("nope", json!({})).await?["error"]["code"] == -32601);

    // ----- create, read, edit -----
    let t = ai.ok("create_page", json!({"folder": "NPCs", "title": "Mama Z", "body": "Sells guns at the [[Docks]].\n::: gm\nWorks for Lone Star.\n:::\n", "share": ["anna"]})).await?;
    assert!(t.contains("rev 1"), "{t}");
    let list = ai.ok("list_pages", json!({})).await?;
    assert!(list.contains("NPCs/Mama Z") && list.contains("Anna's diary"), "{list}");
    let read = ai.ok("read_page", json!({"page": "Places/Docks"})).await?;
    assert!(read.contains("NPCs/Mama Z") && read.contains("Rainy."), "a backlink: {read}");
    let read = ai.ok("read_page", json!({"page": "Anna's diary"})).await?;
    assert!(read.contains("written by the player Anna"), "{read}");
    assert!(ai.ok("search_notes", json!({"query": "LONE STAR"})).await?.contains("Mama Z"));
    assert!(ai.ok("list_members", json!({})).await?.contains("Anna"));
    ai.ok("edit_page", json!({"page": "Places/Docks", "rev": 1, "edits": [{"old_text": "Rainy.", "new_text": "Rainy and dark."}]})).await?;
    until("the GM to see the AI's edit", || page_by(&gm, "Docks").is_some_and(|p| p.body.starts_with("Rainy and dark.") && p.updated_by == format!("ai:{key_id}"))).await?;
    until("Anna to see Mama Z without the secret", || page_by(&anna, "Mama Z").is_some_and(|p| p.body == "Sells guns at the [[Docks]].\n")).await?;
    let (t, err) = ai.tool("edit_page", json!({"page": "Places/Docks", "rev": 2, "edits": [{"old_text": "a", "new_text": "b"}]})).await?;
    assert!(err && t.contains("exactly once"), "{t}");

    // ----- a stale rev: a conflict copy -----
    let (t, err) = ai.tool("edit_page", json!({"page": "Places/Docks", "rev": 1, "edits": [{"old_text": "dark", "new_text": "darker"}]})).await?;
    assert!(err && t.contains("conflict"), "{t}");
    until("the copy", || gm.replica().notes().shown().values().any(|p| p.title.starts_with("Docks (conflict, Claude, "))).await?;
    assert!(page_by(&gm, "Docks").is_some_and(|p| p.body.starts_with("Rainy and dark.") && p.rev == 2), "the page itself unchanged");

    // ----- a player's page: read, never written -----
    let (t, err) = ai.tool("write_page", json!({"page": "Anna's diary", "rev": 1, "body": "hacked"})).await?;
    assert!(err && t.contains("only they can change it"), "{t}");
    let (_, err) = ai.tool("delete_page", json!({"page": "Anna's diary", "rev": 1})).await?;
    assert!(err);

    // ----- share, then delete -----
    ai.ok("set_share", json!({"page": "Places/Docks", "rev": 2, "share": "everyone"})).await?;
    until("Anna to see the Docks", || page_by(&anna, "Docks").is_some()).await?;
    let (t, err) = ai.tool("delete_page", json!({"page": "Places/Docks", "rev": 2})).await?;
    assert!(err && t.contains("rev 3"), "a stale delete is refused: {t}");
    ai.ok("delete_page", json!({"page": "Places/Docks", "rev": 3})).await?;
    until("the GM to see it gone", || page_by(&gm, "Docks").is_none()).await?;

    // ----- the GM's devices have the before copies; players never -----
    until("the before copies on the GM's device", || gm.replica().notes().ai().count() == 3).await?;
    let before = gm.replica().notes().ai_change(&docks.id).cloned().context("the Docks' before copy")?;
    assert_eq!((before.label.as_str(), before.before.as_ref().map(|p| p.body.as_str())), ("Claude", Some("Rainy. #run-1\n")), "the first before copy kept");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(anna.replica().notes().ai().count(), 0, "players are never sent before copies");
    assert!(anna.replica().notes().shown().values().all(|p| !p.body.contains("Lone Star")), "nor secret blocks");

    // ----- the GM undoes: the Docks back as they were; Mama Z out -----
    gm.edit_notes(|n| n.undo(docks.id));
    let mama = page_by(&gm, "Mama Z").context("Mama Z")?;
    gm.edit_notes(|n| n.undo(mama.id));
    gm.sync_soon();
    until("the Docks back", || server.campaign(&campaign).is_some_and(|h| h.notes().page(&docks.id).is_some_and(|p| p.body == "Rainy. #run-1\n" && p.share == NoteShare::Private))).await?;
    until("Mama Z out", || server.campaign(&campaign).is_some_and(|h| h.notes().page(&mama.id).is_none())).await?;
    until("Anna to lose both", || page_by(&anna, "Docks").is_none() && page_by(&anna, "Mama Z").is_none()).await?;
    until("one before copy left (the conflict copy)", || gm.replica().notes().ai().count() == 1).await?;

    // ----- before copies travel with an export -----
    let files = server.export_campaign(&campaign).map_err(anyhow::Error::msg)?;
    assert!(files.iter().any(|(p, _)| p.starts_with("notes/before/")), "in the export");
    assert!(!files.iter().any(|(p, _)| p.contains("ai-keys")), "keys never travel");
    let copy = CampaignId::random();
    server.import_campaign_as(&copy, "Copy", &files).map_err(anyhow::Error::msg)?;
    assert_eq!(server.campaign(&copy).unwrap().notes().befores().count(), 1, "kept by the copy");

    // ----- folders and order, as the GM's; links by title, kept by id -----
    ai.ok("create_page", json!({"folder": "Runs", "title": "Run 4", "body": "Meet at the [[Docks]]."})).await?;
    ai.ok("create_folder", json!({"path": "Runs/Done"})).await?;
    ai.ok("move", json!({"page": "Run 4", "into": "Runs/Done"})).await?;
    ai.ok("move", json!({"folder": "Runs", "into": "", "before_page": "Docks"})).await?;
    ai.ok("rename_folder", json!({"folder": "Runs/Done", "name": "Old runs"})).await?;
    let list = ai.ok("list_pages", json!({})).await?;
    let (runs, old, docks_at) = (list.find("\"folder\": \"Runs\"").context("Runs")?, list.find("Runs/Old runs/Run 4").context("Run 4 moved")?, list.find("\"path\": \"Places/Docks\"").unwrap_or(usize::MAX));
    assert!(runs < old, "{list}");
    let _ = docks_at;
    let read = ai.ok("read_page", json!({"page": "Runs/Old runs/Run 4"})).await?;
    assert!(read.contains("Meet at the [[Docks]]."), "read by title: {read}");
    assert!(server.campaign(&campaign).unwrap().notes().pages().any(|p| p.title == "Run 4" && p.body.contains("[[id:")), "kept by id");
    let t = ai.ok("delete_folder", json!({"folder": "Runs"})).await?;
    assert!(t.contains("1 page"), "{t}");
    until("Run 4 gone (the AI made it: nothing to bring back)", || page_by(&gm, "Run 4").is_none() && server.campaign(&campaign).unwrap().notes().befores().all(|b| b.before.as_ref().is_none_or(|p| p.title != "Run 4"))).await?;

    // ----- revoked: refused at once -----
    gm.admin(AdminRequest::RevokeAiKey(key_id.clone())).await.map_err(anyhow::Error::msg)?;
    assert_eq!(post(&url, Some(&ai.key), &json!({"jsonrpc": "2.0", "id": 9, "method": "ping"})).await?.0, 401);
    until("the GM's list without it", || gm.replica().gm_state().is_some_and(|s| s.ai_keys.is_empty())).await?;
    gm.close();
    anna.close();

    // ----- the server inside the app: no /mcp, no keys -----
    let dir2 = tmp("in-app");
    let (_s2, url2, _, gm2, _) = start(&dir2, false).await?;
    assert_eq!(post(&url2, Some(&ai.key), &json!({"jsonrpc": "2.0", "id": 1, "method": "ping"})).await?.0, 404);
    assert!(gm2.admin(AdminRequest::CreateAiKey { label: "Claude".into() }).await.is_err());
    gm2.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
    Ok(())
}
