//! Online sync in one process: the authority's cost per change, a
//! replica catching up, and the wire messages' encode and decode. No
//! network (as in chummer-sync/tests/sync.rs).

use std::time::Instant;

use anyhow::{ensure, Context, Result};
use chummer_bench::{ms, Record, Runner};
use chummer_core::career::ManualExpense;
use chummer_core::command::{self, Command};
use chummer_core::engine::Engine;
use chummer_net::invite::{CampaignId, Role};
use chummer_net::{EndpointId, SecretKey};
use chummer_sync::msg::{self, ClientMessage, ServerMessage};
use chummer_sync::{Authority, CharacterId, Replica};

use crate::{engine, load, slug, BIG, HEAVY};

fn gain(i: usize) -> Command {
    Command::ManualExpense { karma: true, gain: true, expense: ManualExpense { amount: 1.0, reason: format!("Run {i}"), ..Default::default() } }
}

fn note(i: usize) -> Command {
    Command::SetField { key: "background".into(), value: format!("{i} {}", "x".repeat(300)) }
}

/// A GM, one player and the heavy character, owned by the player.
struct Table {
    auth: Authority,
    p1: EndpointId,
    c1: CharacterId,
}

fn table(engine: &Engine) -> Result<Table> {
    let (gm, player) = (SecretKey::generate(), SecretKey::generate());
    let p1 = player.public();
    let mut auth = Authority::new(CampaignId::random(), gm.public(), "GM");
    auth.add_member(p1, Role::Player, "Alice");
    let c1 = CharacterId::new("heavy");
    auth.add_character(engine, c1.clone(), Some(p1), load(HEAVY)?).map_err(|e| anyhow::anyhow!("{e:?}"))?;
    Ok(Table { auth, p1, c1 })
}

/// A replica that joined `t` (it has the character's current version).
fn joined(engine: &Engine, t: &mut Table) -> Replica {
    let mut r = Replica::new();
    let ClientMessage::Join { have, .. } = r.join_message(engine, "Alice", None) else { unreachable!() };
    let (membership, pushes) = t.auth.join(t.p1, "Alice", &have).expect("join");
    r.handle(engine, ServerMessage::Joined { membership, pushes });
    r
}

pub fn run(r: &mut Runner) -> Result<()> {
    if !r.wants("sync.") {
        return Ok(());
    }
    let engine = engine()?;
    for name in [HEAVY, BIG] {
        let s = slug(name);
        if !(r.wants("sync.state_hash.") || r.wants("sync.snapshot.") || r.wants("sync.restore.")) {
            break;
        }
        let ch = load(name)?;
        r.bench(&format!("sync.state_hash.{s}"), 15, || {
            let _ = command::state_hash(&ch);
        });
        r.bench(&format!("sync.snapshot.{s}"), 10, || {
            let _ = command::snapshot(&ch);
        });
        let snap = command::snapshot(&ch);
        r.bench(&format!("sync.restore.{s}"), 10, || {
            let _ = command::restore(&snap).expect("restore");
        });
    }
    let s = slug(HEAVY);
    round_trips(r, &engine, &s)?;
    catch_up(r, &engine, &s)?;
    wire_path(r, &engine, &s)?;
    Ok(())
}

/// A player's edit: made on the replica, submitted, acknowledged.
fn round_trips(r: &mut Runner, engine: &Engine, s: &str) -> Result<()> {
    if !(r.wants("sync.replica.") || r.wants("sync.authority.submit")) {
        return Ok(());
    }
    round_trip(r, engine, s, false)?;
    // With a piece of ware its player doesn't know of.
    round_trip(r, engine, &format!("{s}.hidden"), true)
}

fn round_trip(r: &mut Runner, engine: &Engine, s: &str, hide: bool) -> Result<()> {
    let mut t = table(engine)?;
    if hide {
        let ch = t.auth.character(&t.c1).context("the character")?;
        let of = chummer_core::hidden::KINDS.iter().flat_map(|(l, k)| ch.items(l, k).into_iter().map(move |e| (*l, e.get("guid")))).find(|(l, g)| chummer_core::hidden::can_hide(ch, l, g).is_ok());
        let (container, guid) = of.context("something to hide")?;
        t.auth.apply_local(engine, &t.c1, Command::SetHidden { container: container.into(), guid, hidden: Some(String::new()) }).map_err(|e| anyhow::anyhow!(e.reason))?;
    }
    let mut rep = joined(engine, &mut t);
    let n = r.samples(20);
    let (mut edit, mut submit, mut ack) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..=n {
        let t0 = Instant::now();
        rep.edit(engine, &t.c1, note(i)).map_err(|e| anyhow::anyhow!(e.reason))?;
        let e = ms(t0);
        let batch = rep.batch(&t.c1).context("a batch")?;
        let t0 = Instant::now();
        let sub = t.auth.submit(engine, t.p1, batch).map_err(anyhow::Error::msg)?;
        let a = ms(t0);
        let t0 = Instant::now();
        rep.handle(engine, ServerMessage::Ack(sub.ack));
        let k = ms(t0);
        // The first round is the warm-up.
        if i > 0 {
            edit.push(e);
            submit.push(a);
            ack.push(k);
        }
    }
    ensure!(hide || rep.confirmed_hash(&t.c1) == t.auth.hash(&t.c1), "the replica follows the authority");
    r.push(Record::from_samples(&format!("sync.replica.edit.{s}"), "ms", edit).with_note("a player's edit on its replica (applied, queued)"));
    r.push(Record::from_samples(&format!("sync.authority.submit.{s}"), "ms", submit).with_note("the authority runs a one-command batch: apply, state hash, log"));
    r.push(Record::from_samples(&format!("sync.replica.ack.{s}"), "ms", ack).with_note("the replica takes the authority's answer"));
    Ok(())
}

/// A replica that was away while the GM made changes reconnects.
fn catch_up(r: &mut Runner, engine: &Engine, s: &str) -> Result<()> {
    if !(r.wants("sync.catchup.") || r.wants("sync.authority.apply_local")) {
        return Ok(());
    }
    // Below the authority's log window, the backlog comes as entries the
    // replica replays; above it, as a snapshot.
    let window = chummer_sync::authority::LOG_WINDOW;
    let (entries, beyond) = if r.quick { (30, window + 40) } else { (200, 500) };
    let mut t = table(engine)?;
    let away = joined(engine, &mut t).to_bytes();
    let mut apply = Vec::new();
    let mut i = 0;
    for (label, backlog) in [("entries", entries), ("snapshot", beyond)] {
        while i < backlog {
            let t0 = Instant::now();
            t.auth.apply_local(engine, &t.c1, gain(i)).map_err(|e| anyhow::anyhow!(e.reason))?;
            apply.push(ms(t0));
            i += 1;
        }
        let name = format!("sync.catchup.{label}.{s}");
        let mut ok = true;
        r.bench_manual(&name, 7, || {
            let mut rep = Replica::from_bytes(engine, &away).expect("replica");
            let ClientMessage::Join { have, .. } = rep.join_message(engine, "Alice", None) else { unreachable!() };
            let t0 = Instant::now();
            let (membership, pushes) = t.auth.join(t.p1, "Alice", &have).expect("join");
            rep.handle(engine, ServerMessage::Joined { membership, pushes });
            let took = ms(t0);
            ok &= rep.confirmed_hash(&t.c1) == t.auth.hash(&t.c1);
            // Entries are replayed one by one: per change, so that quick
            // runs (a shorter backlog) have the same budget.
            if label == "entries" { took / backlog as f64 } else { took }
        });
        ensure!(ok, "{name}: the replica caught up");
        if let Some(b) = r.report.benches.last_mut().filter(|b| b.name == name) {
            b.note = Some(if label == "entries" {
                format!("per change, {backlog} changes behind (below the log window of {window}): the authority's push and the replica replaying it")
            } else {
                format!("{backlog} changes behind (beyond the log window of {window}, so a snapshot): the authority's push and the replica restoring it")
            });
        }
    }
    r.push(Record::from_samples(&format!("sync.authority.apply_local.{s}"), "ms", apply).with_note("a GM edit at the authority: apply, state hash, log (every change of the catch-up backlogs)"));
    Ok(())
}

/// A batch of offline edits on the wire to the server and back, and a
/// snapshot push to a player: encoding and decoding.
fn wire_path(r: &mut Runner, engine: &Engine, s: &str) -> Result<()> {
    if !r.wants("sync.wire.") {
        return Ok(());
    }
    let mut t = table(engine)?;
    let mut rep = joined(engine, &mut t);
    for i in 0..20 {
        rep.edit(engine, &t.c1, note(i)).map_err(|e| anyhow::anyhow!(e.reason))?;
    }
    let batch = rep.batch(&t.c1).context("a batch")?;
    let encode_batch = || chummer_net::wire::encode(&chummer_net::wire::Request { id: 1, body: chummer_net::wire::RequestBody::Campaign { campaign: t.auth.campaign(), payload: msg::encode(&ClientMessage::Submit(batch.clone())) } });
    let bytes = encode_batch();
    r.bench(&format!("sync.wire.encode_batch20.{s}"), 15, || {
        let _ = encode_batch();
    });
    let mut ok = false;
    r.bench(&format!("sync.wire.decode_batch20.{s}"), 15, || {
        let req: chummer_net::wire::Request = chummer_net::wire::decode(&bytes).expect("a request");
        if let chummer_net::wire::RequestBody::Campaign { payload, .. } = req.body {
            ok = matches!(msg::decode::<ClientMessage>(&payload), Ok(ClientMessage::Submit(_)));
        }
    });
    ensure!(ok, "the batch decodes");
    let n = bytes.len();
    for b in r.report.benches.iter_mut().filter(|b| b.name.starts_with("sync.wire.") && b.name.contains("batch20")) {
        b.note = Some(format!("20 offline edits in one request ({n} bytes)"));
    }
    // A new member's first push is the character's snapshot.
    let newcomer = SecretKey::generate();
    t.auth.add_member(newcomer.public(), Role::Player, "Bob");
    t.auth.set_owner(&t.c1, Some(newcomer.public()));
    let push = t.auth.outgoing_for(&newcomer.public()).into_iter().find(|m| matches!(m, ServerMessage::Push(p) if p.is_snapshot())).context("a snapshot push")?;
    let encode_snapshot = || chummer_net::wire::encode(&chummer_net::wire::Frame::Push { campaign: t.auth.campaign(), payload: msg::encode(&push) });
    let bytes = encode_snapshot();
    r.bench(&format!("sync.wire.encode_snapshot.{s}"), 10, || {
        let _ = encode_snapshot();
    });
    r.bench(&format!("sync.wire.decode_snapshot.{s}"), 10, || {
        let f: chummer_net::wire::Frame = chummer_net::wire::decode(&bytes).expect("a frame");
        if let chummer_net::wire::Frame::Push { payload, .. } = f {
            ok = matches!(msg::decode::<ServerMessage>(&payload), Ok(ServerMessage::Push(_)));
        }
    });
    ensure!(ok, "the snapshot decodes");
    let n = bytes.len();
    for b in r.report.benches.iter_mut().filter(|b| b.name.starts_with("sync.wire.") && b.name.contains("snapshot")) {
        b.note = Some(format!("a snapshot push ({n} bytes)"));
    }
    Ok(())
}
