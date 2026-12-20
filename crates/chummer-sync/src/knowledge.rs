//! A campaign's knowledge base on its authority server: the GM's pack (a
//! blob, see `chummer_core::knowledge::pack`) and the GM's changes since,
//! sent to the players the GM shares it with (every player, or the ones
//! chosen) and no one else. The server never reads the entries: it keeps
//! the pack's hash and the operations.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

use chummer_core::blob::BlobId;
use chummer_core::knowledge::pack::Op;
use chummer_net::EndpointId;
use serde::{Deserialize, Serialize};

/// The most operations kept after a pack (then the GM sends a new pack).
pub const MAX_OPS: usize = 20_000;

/// What a member is sent: the pack and the changes since, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeState {
    /// Goes up with every change.
    pub rev: u64,
    pub pack: Option<BlobId>,
    pub ops: Vec<Op>,
}

/// The GM's changes to the campaign's knowledge base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KnowledgeRequest {
    /// A new pack (uploaded as a blob first); the changes so far are in it.
    Pack(BlobId),
    /// Changes on top of the current pack.
    Ops(Vec<Op>),
    /// No knowledge base for this campaign any more.
    Clear,
    /// Who of the players gets it: `None` every player, or these (member
    /// keys, hex). The GM always has it.
    Audience(Option<Vec<String>>),
}

/// What `knowledge.json` holds.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(flatten)]
    state: KnowledgeState,
    /// The players it is shared with (`None`: every player; old files).
    #[serde(default)]
    to: Option<Vec<String>>,
}

/// The server's copy (`knowledge.json`) and what each device was sent.
#[derive(Debug, Default)]
pub struct KnowledgeStore {
    path: PathBuf,
    state: KnowledgeState,
    to: Option<Vec<String>>,
    /// The revision each device was sent, and whether it was let have it.
    sent: HashMap<EndpointId, (u64, bool)>,
    /// Ids of the requests taken lately (a resent request is taken once).
    taken: VecDeque<u64>,
}

impl KnowledgeStore {
    pub fn open(path: &Path) -> KnowledgeStore {
        let saved: Saved = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        KnowledgeStore { path: path.to_owned(), state: saved.state, to: saved.to, sent: HashMap::new(), taken: VecDeque::new() }
    }

    pub fn state(&self) -> &KnowledgeState {
        &self.state
    }

    /// Apply the GM's request `id` (once: a request sent again is not
    /// applied again). `has_blob` says whether the server holds a pack.
    /// Returns whether anything changed.
    pub fn apply(&mut self, id: u64, req: KnowledgeRequest, has_blob: impl Fn(&BlobId) -> bool) -> Result<bool, String> {
        if self.taken.contains(&id) {
            return Ok(false);
        }
        let changed = self.apply_new(req, has_blob)?;
        self.taken.push_back(id);
        if self.taken.len() > 256 {
            self.taken.pop_front();
        }
        Ok(changed)
    }

    fn apply_new(&mut self, req: KnowledgeRequest, has_blob: impl Fn(&BlobId) -> bool) -> Result<bool, String> {
        match req {
            KnowledgeRequest::Pack(id) => {
                if !has_blob(&id) {
                    return Err("upload the knowledge pack first".into());
                }
                if self.state.pack.as_ref() == Some(&id) && self.state.ops.is_empty() {
                    return Ok(false);
                }
                self.state.pack = Some(id);
                self.state.ops.clear();
            }
            KnowledgeRequest::Ops(ops) => {
                if ops.is_empty() {
                    return Ok(false);
                }
                if self.state.pack.is_none() {
                    return Err("send the knowledge pack first".into());
                }
                if self.state.ops.len() + ops.len() > MAX_OPS {
                    return Err("too many changes: send a new knowledge pack".into());
                }
                self.state.ops.extend(ops);
            }
            KnowledgeRequest::Audience(to) => {
                if to.as_ref().is_some_and(|k| k.len() > 500 || k.iter().any(|x| x.len() != 64 || !x.bytes().all(|b| b.is_ascii_hexdigit()))) {
                    return Err("not a list of members".into());
                }
                if to == self.to {
                    return Ok(false);
                }
                self.to = to;
            }
            KnowledgeRequest::Clear => {
                if self.state.pack.is_none() && self.state.ops.is_empty() {
                    return Ok(false);
                }
                self.state.pack = None;
                self.state.ops.clear();
            }
        }
        self.state.rev += 1;
        self.save().map_err(|e| e.to_string())?;
        Ok(true)
    }

    fn save(&self) -> std::io::Result<()> {
        let saved = Saved { state: self.state.clone(), to: self.to.clone() };
        crate::persist::write_atomic(&self.path, &serde_json::to_vec(&saved).expect("knowledge state serialises"))
    }

    /// Whether the player `peer` is let have the base.
    fn allows(&self, peer: &EndpointId) -> bool {
        let key = crate::notes::member_key(peer);
        self.to.as_ref().is_none_or(|t| t.contains(&key))
    }

    /// The state for `peer` (the GM when `gm`) when it was not sent this
    /// revision yet: a player it is not shared with gets an empty one (and
    /// drops what they had).
    pub fn outgoing(&mut self, peer: EndpointId, gm: bool) -> Option<KnowledgeState> {
        // Sent once after joining even when empty: the GM's app learns
        // the server has none.
        let allowed = gm || self.allows(&peer);
        if self.sent.get(&peer) == Some(&(self.state.rev, allowed)) {
            return None;
        }
        self.sent.insert(peer, (self.state.rev, allowed));
        Some(if allowed { self.state.clone() } else { KnowledgeState { rev: self.state.rev, ..Default::default() } })
    }

    /// `peer` joined again: it gets the state anew.
    pub fn forget(&mut self, peer: &EndpointId) {
        self.sent.remove(peer);
    }

    /// Whether the player `peer` may download `blob`: it is the current
    /// pack, and shared with them.
    pub fn may_fetch(&self, peer: &EndpointId, blob: &BlobId) -> bool {
        self.state.pack.as_ref() == Some(blob) && self.allows(peer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_core::knowledge::Edit;

    #[test]
    fn packs_ops_and_what_is_sent() {
        let dir = std::env::temp_dir().join(format!("chummer-kbsync-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("knowledge.json");
        let mut k = KnowledgeStore::open(&path);
        let peer = chummer_net::SecretKey::from_bytes(&[7; 32]).public();
        assert_eq!(k.outgoing(peer, false), Some(KnowledgeState::default()), "the empty state, once");
        assert_eq!(k.outgoing(peer, false), None);
        let op = Op::Revert { key: "item/x/y".into() };
        assert!(k.apply(1, KnowledgeRequest::Ops(vec![op.clone()]), |_| true).is_err(), "ops need a pack");
        let id = BlobId::of(b"invented pack");
        assert!(k.apply(2, KnowledgeRequest::Pack(id.clone()), |_| false).is_err(), "the blob must be there");
        assert!(k.apply(3, KnowledgeRequest::Pack(id.clone()), |_| true).unwrap());
        assert!(k.may_fetch(&peer, &id) && !k.may_fetch(&peer, &BlobId::of(b"other")));
        let s = k.outgoing(peer, false).unwrap();
        assert_eq!((s.rev, s.pack.clone(), s.ops.len()), (1, Some(id.clone()), 0));
        assert_eq!(k.outgoing(peer, false), None, "sent once");
        let edit = Op::Edit { key: "item/x/y".into(), edit: Edit { title: "T".into(), tags: vec![], text: "Invented.".into() } };
        assert!(k.apply(4, KnowledgeRequest::Ops(vec![edit.clone()]), |_| true).unwrap());
        assert_eq!(k.outgoing(peer, false).unwrap().ops, vec![edit]);
        assert!(!k.apply(5, KnowledgeRequest::Ops(vec![]), |_| true).unwrap());
        assert!(!k.apply(4, KnowledgeRequest::Ops(vec![Op::Revert { key: "x".into() }]), |_| true).unwrap(), "a request sent again is taken once");
        // Kept on disk; a device that joins again gets it again.
        let mut again = KnowledgeStore::open(&path);
        assert_eq!(again.state().rev, 2);
        assert!(again.outgoing(peer, false).is_some());
        k.forget(&peer);
        assert!(k.outgoing(peer, false).is_some());
        assert!(k.apply(6, KnowledgeRequest::Clear, |_| true).unwrap());
        assert!(!k.may_fetch(&peer, &id));
        std::fs::remove_dir_all(&dir).ok();
    }
}
