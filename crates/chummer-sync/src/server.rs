//! Authority servers: campaigns hosted on a machine that is always on
//! (`chummer-authority serve <dir>`) instead of in the GM's app. See
//! `docs/online-design.md`, "Authority servers".
//!
//! A server directory holds, per campaign, `<campaign id>.authority` (the
//! authority, as the GM's sidecar) and `<campaign id>.hostkey` (the
//! campaign's host key, mode 0600). Invite changes for it go into
//! `<campaign id>.invites`, as for a campaign file.
//!
//! The GM's machine keeps the `.chummercampaign` file. [`export`] makes the
//! two server files from the GM's sidecar, adds the GM's own node as a
//! GM-role member (so the GM's app can connect to the server like a
//! player, and sees every character), and marks the campaign as moved
//! ([`crate::hosted::mark_moved`]). [`take_back`] reverses it.

use std::path::{Path, PathBuf};

use chummer_core::campaign::Campaign;
use chummer_core::engine::Engine;
use chummer_net::invite::{CampaignId, InviteLink, Role};
use chummer_net::{EndpointId, SecretKey};

use crate::authority::Authority;
use crate::hosted::{self, HostedError};
use crate::journal::Journal;

pub const AUTHORITY_EXT: &str = "authority";
pub const HOSTKEY_EXT: &str = "hostkey";

/// The two files of campaign `id` in server directory `dir`: the
/// authority and the host key.
pub fn files(dir: &Path, id: CampaignId) -> (PathBuf, PathBuf) {
    let base = dir.join(id.to_string());
    (base.with_extension(AUTHORITY_EXT), base.with_extension(HOSTKEY_EXT))
}

/// A campaign found in a server directory.
#[derive(Debug, Clone)]
pub struct Found {
    /// Its authority file.
    pub authority: PathBuf,
    /// Its host key (from the `.hostkey` file next to it).
    pub key: SecretKey,
}

/// The campaigns in server directory `dir`: every `<id>.authority` with a
/// readable `<id>.hostkey` next to it. A file without its key, or with a
/// key that does not read, is listed as an error (path, why).
pub fn scan(dir: &Path) -> Vec<Result<Found, (PathBuf, String)>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return out };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == AUTHORITY_EXT)).collect();
    paths.sort();
    for p in paths {
        let key_path = p.with_extension(HOSTKEY_EXT);
        let key = std::fs::read_to_string(&key_path).ok().and_then(|t| chummer_net::identity::parse_key(&t));
        out.push(match key {
            Some(key) => Ok(Found { authority: p, key }),
            None => Err((p, format!("no readable host key at {}", key_path.display()))),
        });
    }
    out
}

/// The authority saved at `side`, with the changes its journal holds
/// that came after the last save (as [`crate::AuthorityHost::new`] takes
/// them in), so a copy made from it misses nothing.
pub fn load_with_journal(side: &Path, engine: &Engine) -> Result<Authority, HostedError> {
    let mut a = Authority::load(side)?;
    let (entries, rolls) = Journal::read(side);
    for (id, entry) in entries {
        if let Err(e) = a.replay(engine, &id, &entry) {
            tracing::warn!("campaign journal: {e}");
        }
    }
    for r in &rolls {
        a.replay_roll(r);
    }
    a.take_applied();
    a.take_rolled();
    Ok(a)
}

/// Why a campaign cannot be moved to a server.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    #[error("{0}")]
    Hosted(#[from] HostedError),
    #[error("host the campaign once (go online in the GM screen) before moving it: it has no online state yet")]
    NotHosted,
    #[error("this campaign was made before campaigns had their own address: its address is your own node key, which must not leave this machine. It can only be hosted here")]
    OwnAddress,
    #[error("the server's copy is for another campaign")]
    WrongCampaign,
    #[error("the server's copy is hosted with another key")]
    OtherHost,
    #[error("this copy is older than the one that moved to the server (it would lose what happened there); pick the server's current <id>.authority, after stopping the server")]
    Older,
    #[error("this copy has nothing newer than when the campaign moved: if players played on the server since, this is not the server's current copy. Take it back anyway only if nothing happened there")]
    Unchanged,
    #[error("could not write {0}: {1}")]
    Io(PathBuf, std::io::Error),
}

/// What [`export`] made.
#[derive(Debug, Clone)]
pub struct Exported {
    pub authority: PathBuf,
    pub hostkey: PathBuf,
    /// The campaign's address (the host key's public half).
    pub host: EndpointId,
    /// A link for the GM's own app to connect with (no member key: the
    /// GM is a member by node id).
    pub gm_link: InviteLink,
}

/// Moves the campaign saved at `campaign_path` to an authority server:
/// writes its server files into `out` and marks it as moved to `to` (the
/// server, as the GM names it). `gm` is the GM's node key; the GM's node
/// becomes a GM-role member named `gm_name`. The GM's app must not be
/// hosting the campaign meanwhile (the sidecar is read as saved, with its
/// journal).
pub fn export(campaign_path: &Path, campaign: &Campaign, gm: &SecretKey, gm_name: &str, engine: &Engine, out: &Path, to: &str) -> Result<Exported, MoveError> {
    let side = hosted::authority_path(campaign_path);
    if !side.exists() {
        return Err(MoveError::NotHosted);
    }
    let mut a = load_with_journal(&side, engine)?;
    if a.campaign() != hosted::campaign_id(campaign) {
        return Err(MoveError::WrongCampaign);
    }
    let host = hosted::host_secret_for(gm, a.campaign(), Some(a.gm()))?;
    if host.public() == gm.public() {
        return Err(MoveError::OwnAddress);
    }
    // Invite changes still waiting go with it.
    hosted::merge_invites(&mut a, &hosted::invites_path(campaign_path));
    if a.role(&gm.public()) != Some(Role::Gm) {
        a.add_member(gm.public(), Role::Gm, gm_name);
    }
    a.set_name(&campaign.name);
    std::fs::create_dir_all(out).map_err(|e| MoveError::Io(out.to_owned(), e))?;
    let (auth_path, key_path) = files(out, a.campaign());
    a.save(&auth_path).map_err(|e| MoveError::Io(auth_path.clone(), e))?;
    chummer_net::identity::write_key(&key_path, &host).map_err(|e| MoveError::Io(key_path.clone(), e))?;
    hosted::invite_ops_done(&hosted::invites_path(campaign_path));
    hosted::mark_moved_at(campaign_path, to, Some(hosted::progress(&a))).map_err(|e| MoveError::Io(hosted::moved_path(campaign_path), e))?;
    let gm_link = InviteLink { host: host.public(), campaign: a.campaign(), member: None, gm_key: a.gm_keys().first().copied().or_else(|| Some(chummer_net::invite::derive_campaign_key(&host, a.campaign(), a.key_generation()).public())), relay: None };
    Ok(Exported { authority: auth_path, hostkey: key_path, host: host.public(), gm_link })
}

/// Takes the campaign saved at `campaign_path` back from a server:
/// `server_copy` is the server's `<id>.authority` (stop the server first,
/// or copy it after it saved). The GM's node stops being a member (the
/// GM's app hosts again), the local sidecar is replaced (the old one is
/// kept as `.authority.before-take-back`) and the moved marker goes.
/// A copy with nothing newer than the one that moved is refused
/// ([`MoveError::Unchanged`]: it is often the exported file rather than
/// the server's) unless `anyway`.
pub fn take_back(campaign_path: &Path, campaign: &Campaign, gm: &SecretKey, engine: &Engine, server_copy: &Path, anyway: bool) -> Result<(), MoveError> {
    let mut a = load_with_journal(server_copy, engine)?;
    if a.campaign() != hosted::campaign_id(campaign) {
        return Err(MoveError::WrongCampaign);
    }
    if a.gm() != chummer_net::invite::derive_host_key(gm, a.campaign()).public() {
        return Err(MoveError::OtherHost);
    }
    if let Some(moved) = hosted::moved_progress(campaign_path) {
        let now = hosted::progress(&a);
        if now < moved {
            return Err(MoveError::Older);
        }
        if now == moved && !anyway {
            return Err(MoveError::Unchanged);
        }
    }
    if a.gm() != gm.public() && a.members().contains_key(&gm.public()) {
        a.remove_member(&gm.public());
        // Not retired: the GM's node may be added again on the next move.
        a.forget_retired(&gm.public());
    }
    let side = hosted::authority_path(campaign_path);
    if side.exists() {
        let keep = side.with_extension("authority.before-take-back");
        std::fs::rename(&side, &keep).map_err(|e| MoveError::Io(keep, e))?;
    }
    for j in [side.with_extension("authority.journal"), side.with_extension("authority.journal.saving")] {
        let _ = std::fs::remove_file(j);
    }
    a.save(&side).map_err(|e| MoveError::Io(side.clone(), e))?;
    hosted::clear_moved(campaign_path).map_err(|e| MoveError::Io(hosted::moved_path(campaign_path), e))?;
    Ok(())
}

/// One campaign served from a server directory: its authority and the
/// node with its host key, serving it.
#[derive(Debug)]
pub struct Served {
    pub host: crate::AuthorityHost,
    pub node: crate::Node,
    /// The authority file (saved there; invite changes come from the
    /// `.invites` file next to it).
    pub path: PathBuf,
}

impl Served {
    /// Serves the campaign `found`: loads its authority (the journal is
    /// taken in by [`crate::AuthorityHost::new`]), applies waiting invite
    /// changes and starts its node. Must be called inside a tokio runtime.
    pub async fn start(found: &Found, engine: std::sync::Arc<Engine>, cfg: chummer_net::config::NetConfig) -> Result<Served, String> {
        let mut a = Authority::load(&found.authority).map_err(|e| format!("{}: {e}", found.authority.display()))?;
        if a.gm() != found.key.public() {
            return Err(format!("{}: its host key is not the one in {}", found.authority.display(), found.authority.with_extension(HOSTKEY_EXT).display()));
        }
        let invites = hosted::invites_path(&found.authority);
        hosted::merge_invites(&mut a, &invites);
        let host = crate::AuthorityHost::new(a, engine, found.key.clone(), Some(found.authority.clone()));
        host.save().map_err(|e| format!("{}: {e}", found.authority.display()))?;
        hosted::invite_ops_done(&invites);
        let node = crate::Node::start(found.key.clone(), cfg).await.map_err(|e| e.to_string())?;
        node.serve(&host);
        Ok(Served { host, node, path: found.authority.clone() })
    }

    /// Takes in invite changes written to the `.invites` file since (by
    /// `chummer-authority invite ...` on the server). Returns how many.
    pub fn merge_invites(&self) -> usize {
        let file = hosted::invites_path(&self.path);
        let ops = hosted::take_invite_ops(&file);
        if ops.is_empty() {
            return 0;
        }
        let n = self.host.apply_invite_ops(ops);
        if self.host.save().is_ok() {
            hosted::invite_ops_done(&file);
        }
        n
    }
}
