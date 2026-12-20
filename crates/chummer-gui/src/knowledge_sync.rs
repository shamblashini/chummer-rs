//! The knowledge base between the GM and the campaign's players, through
//! the campaign's server. The GM's app sends its own knowledge base as a
//! pack (a blob, uploaded like a board's picture) and then each later
//! change as a small operation; players' apps download the pack, apply the
//! operations, and search it read-only. Only the campaign's members get
//! it: the server sends it to them, and lets only them download the pack.

use std::collections::HashMap;

use chummer_core::blob::{BlobId, Store};
use chummer_core::knowledge::pack;
use chummer_sync::knowledge::{KnowledgeRequest, KnowledgeState};
use eframe::egui;

use crate::canvas::remote::BlobSync;
use crate::online::JoinedCampaign;

/// So many changes waiting: send a new pack instead.
const OPS_PER_PACK: usize = 500;

#[derive(Default)]
struct Campaign {
    blobs: BlobSync,
    // ----- the GM's side -----
    /// The pack of the own knowledge base, once built: its blob, the
    /// changes it holds (`ops_seen`) and the bulk revision it is from.
    pack: Option<BlobId>,
    ops_seen: usize,
    bulk: u64,
    building: bool,
    /// The pack asked for on the server (once per pack).
    asked: Option<BlobId>,
    /// Operations sent since the server took our pack.
    sent_ops: usize,
    /// Who the server was told the base is for (`None` inside: every
    /// player), this run.
    audience: Option<Option<Vec<String>>>,
    // ----- a player's side -----
    /// The server revision loaded into the app.
    loaded: Option<u64>,
    loading: bool,
}

#[derive(Default)]
pub struct KnowledgeSync {
    campaigns: HashMap<String, Campaign>,
}

impl KnowledgeSync {
    /// Call every frame: share the GM's base, load the players' bases.
    pub fn tick(&mut self, ctx: &egui::Context, joined: &[JoinedCampaign], lang: &chummer_core::lang::Language) {
        for j in joined {
            let Some(state) = j.session.try_replica().and_then(|r| r.knowledge().cloned()) else { continue };
            let c = self.campaigns.entry(j.key.clone()).or_default();
            if j.gm {
                gm_tick(ctx, j, c, &state, lang);
            } else {
                player_tick(ctx, j, c, &state, lang);
            }
        }
        // Campaigns left: their bases go.
        let keys: Vec<String> = self.campaigns.keys().filter(|k| !joined.iter().any(|j| &j.key == *k)).cloned().collect();
        for k in keys {
            self.campaigns.remove(&k);
            let _ = crate::knowledge_ui::set_campaign(&k, &[]);
        }
    }
}

fn job(kind: &str, key: &str) -> String {
    format!("knowledge-{kind}:{key}")
}

/// The GM: build the pack, upload it, ask the server to take it; after
/// that, send each change as an operation.
fn gm_tick(ctx: &egui::Context, j: &JoinedCampaign, c: &mut Campaign, state: &KnowledgeState, lang: &chummer_core::lang::Language) {
    let session = &j.session;
    // Sharing was turned off: the server's copy goes (once).
    if crate::knowledge_ui::take_clear(&j.key) && state.pack.is_some() {
        session.share_knowledge(KnowledgeRequest::Clear);
        c.pack = None;
        c.asked = None;
        return;
    }
    // Nothing is sent unless the GM shares the base with this campaign.
    if !crate::knowledge_ui::is_shared(&j.key) {
        c.audience = None;
        return;
    }
    // Who gets it, before anything else goes (the server sends it to
    // them only).
    let want = match crate::knowledge_ui::share_of(&j.key).normal() {
        crate::workspace::widgets::Share::Chosen(k) => Some(k),
        _ => None,
    };
    if c.audience.as_ref() != Some(&want) {
        session.share_knowledge(KnowledgeRequest::Audience(want.clone()));
        c.audience = Some(want);
    }
    // The pack, once it is built.
    if let Some(built) = crate::bg::take::<Option<(BlobId, usize, u64)>>(&job("pack", &j.key)) {
        c.building = false;
        if let Some((id, seen, bulk)) = built {
            c.pack = Some(id);
            c.ops_seen = seen;
            c.bulk = bulk;
            c.asked = None;
        }
    }
    let (ops, total) = crate::knowledge_ui::ops_since(c.ops_seen);
    let stale = c.pack.is_some() && (crate::knowledge_ui::bulk() != c.bulk || ops.len() > OPS_PER_PACK);
    if (c.pack.is_none() || stale) && !c.building {
        // An empty base never replaces what the server has (this may be
        // another computer of the GM's, without their entries).
        if crate::knowledge_ui::counts().0 == 0 {
            return;
        }
        c.building = true;
        let bulk = crate::knowledge_ui::bulk();
        crate::bg::spawn(ctx, job("pack", &j.key), lang.tr("Sharing the knowledge base…"), move || {
            let (_, seen) = crate::knowledge_ui::ops_since(usize::MAX);
            let bytes = pack::encode(&crate::knowledge_ui::own_entries());
            let store = Store::user()?;
            store.put(&bytes).ok().map(|id| (id, seen, bulk))
        });
        return;
    }
    let Some(id) = c.pack.clone() else { return };
    let in_sync = state.pack.as_ref() == Some(&id) && state.ops.len() <= c.sent_ops;
    if !in_sync {
        // Not there, or ours with changes we do not know of (from an
        // earlier run): upload it, then ask the server to take it.
        c.blobs.tick(ctx, session, &[], std::slice::from_ref(&id));
        if c.blobs.on_server(&id) && c.asked.as_ref() != Some(&id) {
            session.share_knowledge(KnowledgeRequest::Pack(id.clone()));
            c.asked = Some(id);
            c.sent_ops = 0;
        }
        return;
    }
    // In step: the changes made since go as operations.
    if !ops.is_empty() {
        c.sent_ops += ops.len();
        c.ops_seen = total;
        session.share_knowledge(KnowledgeRequest::Ops(ops));
    }
}

/// A player: download the pack, apply the changes, search it here.
fn player_tick(ctx: &egui::Context, j: &JoinedCampaign, c: &mut Campaign, state: &KnowledgeState, lang: &chummer_core::lang::Language) {
    if let Some(r) = crate::bg::take::<Result<u64, String>>(&job("load", &j.key)) {
        c.loading = false;
        match r {
            Ok(rev) => c.loaded = Some(rev),
            Err(e) => eprintln!("chummer-rs: the campaign's knowledge base: {e}"),
        }
    }
    if c.loaded == Some(state.rev) || c.loading {
        return;
    }
    let Some(id) = state.pack.clone() else {
        let _ = crate::knowledge_ui::set_campaign(&j.key, &[]);
        c.loaded = Some(state.rev);
        return;
    };
    let Some(store) = Store::user() else { return };
    if !store.has(&id) {
        c.blobs.tick(ctx, &j.session, std::slice::from_ref(&id), &[]);
        return;
    }
    c.loading = true;
    let (key, state) = (j.key.clone(), state.clone());
    crate::bg::spawn(ctx, job("load", &j.key), lang.tr("Loading the campaign's knowledge base…"), move || -> Result<u64, String> {
        let bytes = store.get(&id).ok_or("the pack is gone")?;
        let mut views = pack::decode(&bytes)?;
        for op in &state.ops {
            pack::apply(&mut views, op);
        }
        crate::knowledge_ui::set_campaign(&key, &views)?;
        Ok(state.rev)
    });
}
