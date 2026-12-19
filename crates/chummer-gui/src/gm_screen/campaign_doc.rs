//! The GM's campaign document on the campaign's server
//! ([`chummer_sync::msg::AdminRequest::PutCampaignDoc`]): the campaign
//! without its characters (they are the server's), the server, or the
//! boards (the server's too). A change made here is sent a moment later;
//! one made from an older version (another device of the GM's wrote in
//! between) comes back with the current document: the change is made
//! again on it (a three-way merge of the JSON: what changed here wins
//! where both changed the same thing) and sent again. Nothing is dropped
//! silently: a write that keeps failing shows in the campaign's chip.
//!
//! A campaign file opened for the first time is imported: when the
//! server has no document yet, the file's goes up, with every member's
//! character the server lacks (and, for a campaign on the server in this
//! app, its rules). The file is left as it was; the import is noted in
//! the state root (`imported-campaigns.json`). The last document known
//! is kept in the state root too, so a campaign whose server cannot be
//! reached opens as it was.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chummer_core::campaign::{Campaign, MemberCharacter};
use chummer_sync::msg::{AdminReply, AdminRequest};
use serde_json::Value;

/// What starts the document (and its format).
const MAGIC: &[u8] = b"chummer-campaign-doc 1\n";
/// A change is sent this long after the last one.
const SETTLE: Duration = Duration::from_millis(600);
/// A refused write is made again on the current document this often
/// before it shows as a failure.
const TRIES: u32 = 5;

/// The document of `c`: everything but the characters' contents (the
/// linked files' paths stay on this computer), the server and the boards.
pub fn encode(c: &Campaign) -> Vec<u8> {
    let mut d = c.clone();
    d.server = None;
    d.scenes.clear();
    for m in &mut d.members {
        m.character = MemberCharacter::Embedded { xml: String::new() };
    }
    let mut out = MAGIC.to_vec();
    out.extend(serde_json::to_vec(&d).expect("campaigns serialise"));
    out
}

fn tree(doc: &[u8]) -> Result<Value, String> {
    let body = doc.strip_prefix(MAGIC).ok_or("not a campaign document")?;
    serde_json::from_slice(body).map_err(|e| format!("the campaign document is damaged: {e}"))
}

/// `c` takes document `doc`: what stays on this computer (the server,
/// the boards, the members' characters as they are here) is kept.
pub fn apply(c: &mut Campaign, doc: &[u8]) -> Result<(), String> {
    let mut d: Campaign = serde_json::from_value(tree(doc)?).map_err(|e| format!("the campaign document is damaged: {e}"))?;
    // (The campaign's own id: a copy restored beside it has another.)
    d.id = c.id;
    d.server = c.server.take();
    d.scenes = std::mem::take(&mut c.scenes);
    for m in &mut d.members {
        if let Some(here) = c.members.iter().find(|x| x.id == m.id) {
            m.character = here.character.clone();
        }
    }
    *c = d;
    Ok(())
}

/// The change from `base` to `mine`, made again on `theirs`.
pub fn merge(base: &[u8], mine: &[u8], theirs: &[u8]) -> Result<Vec<u8>, String> {
    let merged = merge3(&tree(base)?, &tree(mine)?, &tree(theirs)?);
    let mut out = MAGIC.to_vec();
    out.extend(serde_json::to_vec(&merged).map_err(|e| e.to_string())?);
    Ok(out)
}

/// A three-way merge: objects key by key, lists of things with an `id`
/// thing by thing, lists that only grew (logs) with both sides' new
/// entries; anything else changed on both sides is ours.
fn merge3(base: &Value, mine: &Value, theirs: &Value) -> Value {
    if mine == base {
        return theirs.clone();
    }
    if theirs == base || theirs == mine {
        return mine.clone();
    }
    match (base, mine, theirs) {
        (Value::Object(b), Value::Object(m), Value::Object(t)) => {
            let mut out = serde_json::Map::new();
            let keys: Vec<&String> = t.keys().chain(m.keys().filter(|k| !t.contains_key(*k))).collect();
            for k in keys {
                match (b.get(k), m.get(k), t.get(k)) {
                    (_, Some(mv), Some(tv)) => {
                        out.insert(k.clone(), merge3(b.get(k).unwrap_or(&Value::Null), mv, tv));
                    }
                    // Taken out here; kept unless they changed it.
                    (Some(bv), None, Some(tv)) if bv == tv => {}
                    (_, None, Some(tv)) => {
                        out.insert(k.clone(), tv.clone());
                    }
                    // Taken out there; kept when changed here.
                    (Some(bv), Some(mv), None) if bv == mv => {}
                    (_, Some(mv), None) => {
                        out.insert(k.clone(), mv.clone());
                    }
                    (_, None, None) => {}
                }
            }
            Value::Object(out)
        }
        (Value::Array(b), Value::Array(m), Value::Array(t)) if [b, m, t].iter().all(|a| unique_ids(a)) => {
            let find = |a: &Vec<Value>, id: &Value| a.iter().find(|x| id_of(x) == Some(id)).cloned();
            let mut out = Vec::new();
            for tv in t {
                let id = id_of(tv).expect("checked");
                match (find(b, id), find(m, id)) {
                    (Some(bv), Some(mv)) => out.push(merge3(&bv, &mv, tv)),
                    // Taken out here: gone, unless they changed it.
                    (Some(bv), None) if bv == *tv => {}
                    (_, None) => out.push(tv.clone()),
                    (None, Some(mv)) => out.push(merge3(&Value::Null, &mv, tv)),
                }
            }
            for mv in m {
                let id = id_of(mv).expect("checked");
                if t.iter().any(|x| id_of(x) == Some(id)) {
                    continue;
                }
                match find(b, id) {
                    // Taken out there and not changed here: gone.
                    Some(bv) if bv == *mv => {}
                    _ => out.push(mv.clone()),
                }
            }
            Value::Array(out)
        }
        // A list both sides only added to (the log): both additions.
        (Value::Array(b), Value::Array(m), Value::Array(t)) if m.starts_with(b) && t.starts_with(b) => {
            let mut out = t.clone();
            out.extend(m[b.len()..].iter().cloned());
            Value::Array(out)
        }
        _ => mine.clone(),
    }
}

fn id_of(v: &Value) -> Option<&Value> {
    v.as_object()?.get("id").filter(|id| !matches!(id, Value::Null) && id.as_str() != Some(""))
}

/// Every entry has an id of its own (a roll made offline has none).
fn unique_ids(a: &[Value]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    a.iter().all(|x| id_of(x).is_some_and(|id| seen.insert(id.to_string())))
}

/// An answer still on its way.
type Slot = Arc<Mutex<Option<Result<AdminReply, String>>>>;
/// An answer, with the document its request sent.
type Answer = (Result<AdminReply, String>, Option<Vec<u8>>);

/// The document's state for the GM's session.
#[derive(Default)]
pub struct DocSync {
    /// The server's version and document as last agreed (`None`: not
    /// known yet).
    pub base: Option<(u64, Vec<u8>)>,
    /// The request on its way, and the document it sent.
    asked: Option<(Slot, Option<Vec<u8>>)>,
    /// When the campaign last changed here, unsent.
    changed: Option<Instant>,
    /// Refused writes made again in a row.
    tries: u32,
    /// Why the last write failed (shown in the chip).
    pub error: Option<String>,
    /// The file was imported (or the server had a document already).
    pub imported: bool,
    /// Members the import left out (their files did not load).
    pub left_out: Vec<String>,
    /// The version and document the changes kept here were made on.
    pub kept: Option<(u64, Vec<u8>)>,
}

impl DocSync {
    /// Whether a change made here is not on the server yet.
    pub fn pending(&self) -> bool {
        self.changed.is_some() || self.asked.as_ref().is_some_and(|(_, d)| d.is_some())
    }

    /// The campaign changed here.
    pub fn touch(&mut self) {
        self.changed.get_or_insert_with(Instant::now);
    }

    fn ask(&mut self, session: &chummer_sync::PlayerSession, req: AdminRequest, sent: Option<Vec<u8>>) {
        let slot: Slot = Arc::default();
        let (s, me) = (slot.clone(), session.clone());
        session.run(async move {
            let r = me.admin(req).await;
            *s.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        });
        self.asked = Some((slot, sent));
    }

    fn answer(&mut self) -> Option<Answer> {
        let (slot, _) = self.asked.as_ref()?;
        let r = slot.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        let (_, sent) = self.asked.take().expect("asked");
        Some((r, sent))
    }
}

/// What a frame of the document's sync asks of the GM screen.
pub enum Step {
    Nothing,
    /// The campaign takes this document (the server's, or merged).
    Take(Vec<u8>),
    /// The server had no document: the file goes up (the import).
    Import,
}

/// One frame: answers taken, the server's document taken or a change
/// sent. `mine`: the campaign's document now (made only when needed).
pub fn tick(d: &mut DocSync, session: &chummer_sync::PlayerSession, mine: &mut dyn FnMut() -> Vec<u8>) -> Step {
    if let Some((r, sent)) = d.answer() {
        match r {
            Ok(AdminReply::CampaignDoc { version, doc: Some(doc) }) => {
                if version == 0 {
                    d.base = Some((0, Vec::new()));
                    return Step::Import;
                }
                d.imported = true;
                d.base = Some((version, doc.clone()));
                if d.changed.is_none() {
                    return Step::Take(doc);
                }
                // Changes made here while the server could not be reached
                // (kept from before): made on what it has now.
                return match d.kept.take() {
                    Some((v, kept_base)) if v < version && !kept_base.is_empty() => match merge(&kept_base, &mine(), &doc) {
                        Ok(m) => Step::Take(m),
                        Err(e) => {
                            d.error = Some(e);
                            Step::Nothing
                        }
                    },
                    _ => Step::Nothing,
                };
            }
            Ok(AdminReply::CampaignDoc { version, doc: None }) => {
                d.base = Some((version, sent.unwrap_or_default()));
                d.tries = 0;
                d.error = None;
            }
            Ok(AdminReply::CampaignDocStale { version, doc }) => {
                d.tries += 1;
                let base = d.base.take().map(|(_, b)| b).unwrap_or_default();
                // The campaign now: what was sent and what changed since.
                let now = mine();
                let merged = if base.is_empty() || doc.is_empty() { Ok(now) } else { merge(&base, &now, &doc) };
                let _ = sent;
                d.base = Some((version, doc));
                match merged {
                    Ok(m) if d.tries < TRIES => {
                        d.changed = Some(Instant::now() - SETTLE);
                        return Step::Take(m);
                    }
                    Ok(m) => {
                        d.error = Some("the campaign keeps changing on another device: your change is kept here and sent again".into());
                        d.changed = Some(Instant::now());
                        return Step::Take(m);
                    }
                    Err(e) => d.error = Some(e),
                }
            }
            Ok(_) => {}
            Err(e) => {
                d.error = Some(e);
                // Sent again in a while.
                d.changed = Some(Instant::now() + Duration::from_secs(5));
            }
        }
    }
    if d.asked.is_some() || !session.is_online() {
        return Step::Nothing;
    }
    let Some((base_v, base)) = d.base.clone() else {
        d.ask(session, AdminRequest::CampaignDoc, None);
        return Step::Nothing;
    };
    // Another device of the GM's wrote.
    if let Some((v, theirs)) = session.try_replica().and_then(|r| r.campaign_doc().map(|(v, d)| (v, d.to_vec()))) {
        if v > base_v {
            d.base = Some((v, theirs.clone()));
            if d.changed.is_none() {
                return Step::Take(theirs);
            }
            return match (base.is_empty(), merge(&base, &mine(), &theirs)) {
                (false, Ok(m)) => Step::Take(m),
                _ => Step::Nothing,
            };
        }
    }
    if d.changed.is_some_and(|t| t.elapsed() >= SETTLE) && d.imported {
        d.changed = None;
        let now = mine();
        if now != base {
            d.ask(session, AdminRequest::PutCampaignDoc { base: base_v, doc: now.clone() }, Some(now));
        }
    }
    Step::Nothing
}

/// Sends the import's document (the server had none).
pub fn put_first(d: &mut DocSync, session: &chummer_sync::PlayerSession, doc: Vec<u8>) {
    d.imported = true;
    d.changed = None;
    d.ask(session, AdminRequest::PutCampaignDoc { base: 0, doc: doc.clone() }, Some(doc));
}

/// Writes a change still unsent now and waits for it (a little): the
/// campaign closes.
pub fn flush(d: &mut DocSync, session: &chummer_sync::PlayerSession, rt: &tokio::runtime::Handle, mine: Vec<u8>) -> Result<(), String> {
    let Some((mut v, base)) = d.base.clone() else { return Ok(()) };
    if !d.imported || mine == base {
        return Ok(());
    }
    // A write still on its way is dropped here (this one has all of it).
    d.asked = None;
    // Made again on a newer one (a write of ours that went meanwhile, or
    // another device's): once.
    let mut base = base;
    let mut mine = mine;
    for _ in 0..2 {
        let s = session.clone();
        let doc = mine.clone();
        let r = rt.block_on(async move { tokio::time::timeout(Duration::from_secs(5), s.admin(AdminRequest::PutCampaignDoc { base: v, doc })).await });
        match r {
            Ok(Ok(AdminReply::CampaignDoc { version, .. })) => {
                d.base = Some((version, mine));
                d.changed = None;
                return Ok(());
            }
            Ok(Ok(AdminReply::CampaignDocStale { version, doc })) if doc == mine => {
                d.base = Some((version, doc));
                d.changed = None;
                return Ok(());
            }
            Ok(Ok(AdminReply::CampaignDocStale { version, doc })) => {
                let merged = if base.is_empty() { mine.clone() } else { merge(&base, &mine, &doc)? };
                if merged == doc {
                    d.base = Some((version, doc));
                    d.changed = None;
                    return Ok(());
                }
                v = version;
                base = doc;
                mine = merged;
            }
            Ok(Ok(_)) => return Err("the server answered something else".into()),
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err("the campaign's server did not answer".into()),
        }
    }
    Err("the campaign changed on another device meanwhile".into())
}

// ----- in the state root -----

/// The last document known of campaign `id`, with changes made here
/// that were not sent yet (`state root/campaign-docs/`).
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Kept {
    pub version: u64,
    pub base: Vec<u8>,
    pub mine: Vec<u8>,
}

/// The key of campaign `id` on `server` (the server in this app: "local").
pub fn kept_key(id: &str, server: Option<&str>) -> String {
    match server {
        None => format!("{id}-local"),
        Some(url) => format!("{id}-{:016x}", url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))),
    }
}

fn kept_path(key: &str) -> Option<PathBuf> {
    chummer_core::paths::state_root().map(|r| r.join("campaign-docs").join(format!("{key}.json")))
}

pub fn keep(id: &str, k: &Kept) {
    let Some(p) = kept_path(id) else { return };
    let _ = std::fs::create_dir_all(p.parent().expect("a folder"));
    if let Err(e) = chummer_core::container::atomic_write(&p, &serde_json::to_vec(k).expect("serialises")) {
        eprintln!("chummer-rs: could not keep the campaign's document: {e}");
    }
}

/// Forgets what was kept of `key` (the campaign was replaced).
pub fn forget_kept(key: &str) {
    if let Some(p) = kept_path(key) {
        let _ = std::fs::remove_file(p);
    }
}

pub fn kept(id: &str) -> Option<Kept> {
    serde_json::from_slice(&std::fs::read(kept_path(id)?).ok()?).ok()
}

/// Where a campaign runs, kept in the state root (`campaigns.json`): the
/// server in this app (`server: None`) or another; and the file it came
/// from (imported once, never written).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Record {
    pub campaign: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub server: Option<chummer_core::campaign::ServerLink>,
    #[serde(default)]
    pub at: i64,
}

fn records_path() -> Option<PathBuf> {
    chummer_core::paths::state_root().map(|r| r.join("campaigns.json"))
}

pub fn records() -> Vec<Record> {
    records_path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// Where campaign `id` runs, when known.
pub fn record(id: &str) -> Option<Record> {
    records().into_iter().find(|r| r.campaign == id)
}

/// Forgets where campaign `id` runs (tests: another device, a state
/// root lost).
#[cfg(test)]
pub fn forget_record(id: &str) {
    let Some(p) = records_path() else { return };
    let mut list = records();
    list.retain(|r| r.campaign != id);
    let _ = chummer_core::container::atomic_write(&p, &serde_json::to_vec_pretty(&list).expect("serialises"));
}

/// Notes where campaign `id` runs (and the file it came from).
pub fn note_runs(id: &str, file: Option<&Path>, server: Option<chummer_core::campaign::ServerLink>) {
    // (One writer at a time: read, change, write.)
    static LOCK: Mutex<()> = Mutex::new(());
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(p) = records_path() else { return };
    let mut list = records();
    let old = list.iter().position(|r| r.campaign == id).map(|i| list.remove(i));
    let file = file.map(|f| std::path::absolute(f).unwrap_or_else(|_| f.to_owned()).to_string_lossy().into_owned()).or(old.map(|o| o.file)).unwrap_or_default();
    list.push(Record { campaign: id.to_owned(), file, server, at: chummer_core::campaign::now_ms() });
    let _ = std::fs::create_dir_all(p.parent().expect("a folder"));
    if let Err(e) = chummer_core::container::atomic_write(&p, &serde_json::to_vec_pretty(&list).expect("serialises")) {
        eprintln!("chummer-rs: could not note where the campaign runs: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_core::campaign::{Encounter, Member, MemberKind};

    fn campaign() -> Campaign {
        let mut c = Campaign::new("Doc");
        c.encounters.push(Encounter::new("One"));
        c.add(Member { name: "Ganger".into(), character: MemberCharacter::Linked { path: "/somewhere/ganger.chum5".into() }, ..Default::default() });
        c.gm_notes = "notes".into();
        c
    }

    #[test]
    fn the_document_leaves_out_characters_and_the_server() {
        let mut c = campaign();
        c.server = Some(Default::default());
        let doc = encode(&c);
        let text = String::from_utf8_lossy(&doc);
        assert!(!text.contains("/somewhere"), "{text}");
        let mut back = campaign();
        back.members = c.members.clone();
        back.gm_notes.clear();
        apply(&mut back, &doc).unwrap();
        assert_eq!(back.gm_notes, "notes");
        assert!(matches!(&back.members[0].character, MemberCharacter::Linked { path } if path.ends_with("ganger.chum5")), "kept here");
    }

    #[test]
    fn a_change_is_made_again_on_a_newer_document() {
        let c = campaign();
        let base = encode(&c);
        // Here: notes changed, a member added. There: renamed, an encounter.
        let mut mine = c.clone();
        mine.gm_notes = "my notes".into();
        mine.add(Member { kind: MemberKind::Npc, name: "Troll".into(), ..Default::default() });
        let mut theirs = c.clone();
        theirs.name = "Renamed".into();
        theirs.encounters.push(Encounter::new("Two"));
        let merged = merge(&base, &encode(&mine), &encode(&theirs)).unwrap();
        let mut out = c.clone();
        apply(&mut out, &merged).unwrap();
        assert_eq!(out.gm_notes, "my notes");
        assert_eq!(out.name, "Renamed");
        assert_eq!(out.encounters.len(), 2);
        assert_eq!(out.members.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Ganger", "Troll"]);
        // Both changed the same thing: ours.
        let mut mine2 = c.clone();
        mine2.name = "Mine".into();
        let merged = merge(&base, &encode(&mine2), &encode(&theirs)).unwrap();
        apply(&mut out, &merged).unwrap();
        assert_eq!(out.name, "Mine");
    }

    /// Both sides edit the same member (different fields and one field
    /// both changed) and both add to the log.
    #[test]
    fn the_same_member_and_the_log_changed_on_both_sides() {
        use chummer_core::campaign::LogItem;
        let mut c = campaign();
        c.log = vec![LogItem { at: 1, description: "start".into(), ..Default::default() }];
        let base = encode(&c);
        let id = c.members[0].id;
        let mut mine = c.clone();
        {
            let m = mine.members.iter_mut().find(|m| m.id == id).unwrap();
            m.notes = "owes the GM".into();
            m.group = "Mine".into();
        }
        mine.log.push(LogItem { at: 2, description: "here".into(), ..Default::default() });
        let mut theirs = c.clone();
        {
            let m = theirs.members.iter_mut().find(|m| m.id == id).unwrap();
            m.player = "Anna".into();
            m.group = "Theirs".into();
        }
        theirs.log.push(LogItem { at: 3, description: "there".into(), ..Default::default() });
        let mut out = c.clone();
        apply(&mut out, &merge(&base, &encode(&mine), &encode(&theirs)).unwrap()).unwrap();
        let m = out.members.iter().find(|m| m.id == id).unwrap();
        assert_eq!((m.notes.as_str(), m.player.as_str(), m.group.as_str()), ("owes the GM", "Anna", "Mine"), "both fields; ours where both changed");
        assert_eq!(out.members.len(), 1);
        assert_eq!(out.log.iter().map(|l| l.description.as_str()).collect::<Vec<_>>(), ["start", "there", "here"]);
    }

    #[test]
    fn rolls_without_ids_are_not_mixed_up() {
        use chummer_core::campaign::LoggedRoll;
        let roll = |who: &str| LoggedRoll { who: who.into(), ..Default::default() };
        let mut c = campaign();
        c.rolls = vec![roll("A"), roll("B")];
        let base = encode(&c);
        let mut mine = c.clone();
        mine.rolls.push(roll("Mine"));
        let mut theirs = c.clone();
        theirs.rolls.push(roll("Theirs"));
        let mut out = c.clone();
        apply(&mut out, &merge(&base, &encode(&mine), &encode(&theirs)).unwrap()).unwrap();
        assert_eq!(out.rolls.iter().map(|r| r.who.as_str()).collect::<Vec<_>>(), ["A", "B", "Theirs", "Mine"]);
    }
}
