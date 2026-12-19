//! The notes vault on the authority server, and its copies in the
//! members' apps (the page model: `chummer_core::campaign::notes`).
//!
//! The server keeps every page whole ([`NoteStore`], `notes/<id>.json`)
//! and sends each member their view of it ([`view_for`]): nothing of a
//! page they may not read, and the GM's pages without their `::: gm`
//! blocks to the players. It remembers the view each device was last sent,
//! so a change inside a secret block sends a player nothing at all.
//!
//! A put names the revision it was made on: a put on an older one is kept
//! as a conflict copy beside the page, so an edit made offline is never
//! lost. An app shows its own changes at once ([`NoteCopies`]), on top of
//! the server's copies until they are answered.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use chummer_core::blob::BlobId;
use chummer_core::campaign::notes::{self, put, view_for, NotePage, NotePut, PutBy, Reader};
use chummer_core::campaign::PageId;
use chummer_net::invite::Role;
use chummer_net::EndpointId;
use serde::{Deserialize, Serialize};

/// The most pages one campaign holds, and the longest a page may be.
pub const MAX_PAGES: usize = 5000;
pub const MAX_PAGE_BYTES: usize = 512 << 10;
/// Op ids remembered so a resent op is taken once.
const SEEN_OPS: usize = 4096;

/// A change a member sends: `op` is unique per device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteOp {
    pub op: u64,
    pub change: NoteChange,
}

/// What a [`NoteOp`] does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteChange {
    /// A page, new or changed (moved: its folder changed), made on
    /// revision `base` (0: a new page).
    Put { page: Box<NotePage>, base: u64 },
    /// A page taken out (its owner's).
    Delete(PageId),
}

/// The server's answer, or a push.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesReply {
    /// Pages new or changed for this member (their view).
    pub pages: Vec<NotePage>,
    /// Pages they no longer see.
    pub gone: Vec<PageId>,
    /// Ops taken (applied, or seen before).
    pub acked: Vec<u64>,
    /// Ops refused, with why.
    pub refused: Vec<(u64, String)>,
    /// Ops made on an old revision: kept as this new page.
    pub conflicts: Vec<(u64, PageId)>,
}

impl NotesReply {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.gone.is_empty() && self.acked.is_empty() && self.refused.is_empty() && self.conflicts.is_empty()
    }
}

/// A member's key as pages name it (64 hex digits).
pub fn member_key(peer: &EndpointId) -> String {
    peer.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn reader(role: Role, key: &str) -> Reader<'_> {
    if role == Role::Gm {
        Reader::Gm
    } else {
        Reader::Player(key)
    }
}

/// A campaign's pages on the server.
#[derive(Debug)]
pub struct NoteStore {
    dir: PathBuf,
    pages: BTreeMap<PageId, NotePage>,
    /// The view each device was last sent of each page it sees.
    sent: BTreeMap<(EndpointId, PageId), NotePage>,
    seen: VecDeque<(EndpointId, u64)>,
    seen_set: HashSet<(EndpointId, u64)>,
}

impl NoteStore {
    /// The pages saved in `dir` (unreadable files are skipped, and said).
    pub fn open(dir: &Path) -> NoteStore {
        let mut pages = BTreeMap::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("json") {
                continue;
            }
            match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<NotePage>(&b).map_err(|e| e.to_string())) {
                Ok(n) => {
                    pages.insert(n.id, n);
                }
                Err(e) => tracing::warn!("{}: {e}", p.display()),
            }
        }
        NoteStore { dir: dir.to_owned(), pages, sent: BTreeMap::new(), seen: VecDeque::new(), seen_set: HashSet::new() }
    }

    pub fn pages(&self) -> impl Iterator<Item = &NotePage> {
        self.pages.values()
    }

    fn save(&self, id: &PageId) -> std::io::Result<()> {
        let path = self.dir.join(format!("{id}.json"));
        match self.pages.get(id) {
            Some(p) => {
                std::fs::create_dir_all(&self.dir)?;
                crate::persist::write_atomic(&path, &serde_json::to_vec_pretty(p).expect("pages serialise"))
            }
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }

    /// Apply a member's ops in order (`name`: theirs, for conflict
    /// copies). Returns the answer (without pages: see
    /// [`NoteStore::outgoing`]) and whether anything changed.
    pub fn apply(&mut self, peer: EndpointId, role: Role, name: &str, ops: Vec<NoteOp>) -> (NotesReply, bool) {
        let mut reply = NotesReply::default();
        let mut changed = false;
        let key = member_key(&peer);
        for op in ops {
            if self.seen_set.contains(&(peer, op.op)) {
                reply.acked.push(op.op);
                continue;
            }
            match self.apply_one(role, &key, name, op.change) {
                Ok((id, conflict)) => {
                    if let Err(e) = self.save(&id) {
                        tracing::warn!("could not save page {id}: {e}");
                    }
                    if conflict {
                        reply.conflicts.push((op.op, id));
                    }
                    reply.acked.push(op.op);
                    changed = true;
                }
                Err(e) => reply.refused.push((op.op, e)),
            }
            self.seen.push_back((peer, op.op));
            self.seen_set.insert((peer, op.op));
            while self.seen.len() > SEEN_OPS {
                if let Some(old) = self.seen.pop_front() {
                    self.seen_set.remove(&old);
                }
            }
        }
        (reply, changed)
    }

    fn apply_one(&mut self, role: Role, key: &str, name: &str, change: NoteChange) -> Result<(PageId, bool), String> {
        let r = reader(role, key);
        match change {
            NoteChange::Put { page, base } => {
                if page.body.len() > MAX_PAGE_BYTES {
                    return Err("the page is too long".into());
                }
                let stored = self.pages.get(&page.id);
                if stored.is_none() && self.pages.len() >= MAX_PAGES {
                    return Err("too many pages".into());
                }
                // A player's view of a GM page is not theirs to write
                // (and would lose its secret blocks).
                let now = crate::hub::now_ms();
                let date = date_of(now);
                let by = PutBy { reader: r, key, name, now, date: &date };
                match put(stored, *page, base, by).map_err(|e| e.to_string())? {
                    NotePut::Taken(p) => {
                        let id = p.id;
                        self.pages.insert(id, p);
                        Ok((id, false))
                    }
                    NotePut::Conflict(p) => {
                        let id = p.id;
                        self.pages.insert(id, p);
                        Ok((id, true))
                    }
                }
            }
            NoteChange::Delete(id) => {
                let p = self.pages.get(&id).ok_or("the page is no longer there")?;
                if !p.writable_by(r) {
                    return Err("only the page's owner can delete it".into());
                }
                self.pages.remove(&id);
                Ok((id, false))
            }
        }
    }

    /// Forget what `peer` was sent (it joined again: it gets every page).
    pub fn forget(&mut self, peer: &EndpointId) {
        self.sent.retain(|(p, _), _| p != peer);
    }

    /// What `peer` (a `role`) has not been sent yet; marks it sent.
    pub fn outgoing(&mut self, peer: EndpointId, role: Role) -> NotesReply {
        let key = member_key(&peer);
        let r = reader(role, &key);
        let mut out = NotesReply::default();
        let mut visible = BTreeSet::new();
        for (id, p) in &self.pages {
            let Some(view) = view_for(p, r) else { continue };
            visible.insert(*id);
            if self.sent.get(&(peer, *id)) != Some(&view) {
                out.pages.push(view.clone());
                self.sent.insert((peer, *id), view);
            }
        }
        let gone: Vec<PageId> = self.sent.keys().filter(|(p, id)| *p == peer && !visible.contains(id)).map(|(_, id)| *id).collect();
        for id in gone {
            self.sent.remove(&(peer, id));
            out.gone.push(id);
        }
        out
    }

    /// Whether `peer` may fetch `blob`: it is a picture of a page they see
    /// (not in a secret block).
    pub fn may_fetch(&self, peer: &EndpointId, role: Role, blob: &BlobId) -> bool {
        let key = member_key(peer);
        let r = reader(role, &key);
        self.pages.values().any(|p| notes::pictures_for(p, r).iter().any(|h| h.eq_ignore_ascii_case(&blob.0)))
    }
}

/// "2026-12-19" for a conflict copy's title.
fn date_of(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// An app's copies of the pages it sees: the server's, and what it shows
/// with its own changes not yet answered on top.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteCopies {
    confirmed: BTreeMap<PageId, NotePage>,
    shown: BTreeMap<PageId, NotePage>,
    /// Ops not answered yet, oldest first.
    pending: Vec<NoteOp>,
    next_op: u64,
    /// Counts changes to what is shown.
    rev: u64,
}

impl NoteCopies {
    /// The pages as shown.
    pub fn shown(&self) -> &BTreeMap<PageId, NotePage> {
        &self.shown
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Ops to send (all not answered: a resent one is taken once).
    pub fn outbox(&self) -> &[NoteOp] {
        &self.pending
    }

    fn queue(&mut self, change: NoteChange) {
        if self.next_op == 0 {
            self.next_op = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_micros()).unwrap_or(1) as u64) << 8;
        }
        self.next_op += 1;
        // A newer put of the same page replaces one not sent yet... but
        // one may be in flight: keep both (the server takes them in turn).
        self.pending.push(NoteOp { op: self.next_op, change });
        self.rev += 1;
    }

    /// Save a page (new, changed or moved): shown at once, sent.
    pub fn put(&mut self, page: NotePage) {
        // Made on the revision this app has of it.
        let base = self.confirmed.get(&page.id).map_or(0, |p| p.rev);
        self.shown.insert(page.id, page.clone());
        // Several saves of a page before the answer: the base is the same
        // for all, so they would conflict with each other; the last wins.
        self.pending.retain(|o| !matches!(&o.change, NoteChange::Put { page: p, .. } if p.id == page.id));
        self.queue(NoteChange::Put { page: Box::new(page), base });
    }

    pub fn delete(&mut self, id: PageId) {
        self.shown.remove(&id);
        self.pending.retain(|o| !matches!(&o.change, NoteChange::Put { page: p, .. } if p.id == id));
        self.queue(NoteChange::Delete(id));
    }

    /// The server's answer or push. Returns the refusals and conflict
    /// copies made (to say).
    pub fn take(&mut self, reply: &NotesReply) -> (Vec<String>, Vec<PageId>) {
        for p in &reply.pages {
            self.confirmed.insert(p.id, p.clone());
        }
        for id in &reply.gone {
            self.confirmed.remove(id);
        }
        let answered: HashSet<u64> = reply.acked.iter().copied().chain(reply.refused.iter().map(|r| r.0)).collect();
        self.pending.retain(|p| !answered.contains(&p.op));
        // What is shown: the server's copies with the ops still waiting on
        // top.
        self.shown = self.confirmed.clone();
        for p in &self.pending {
            match &p.change {
                NoteChange::Put { page, .. } => {
                    self.shown.insert(page.id, (**page).clone());
                }
                NoteChange::Delete(id) => {
                    self.shown.remove(id);
                }
            }
        }
        self.rev += 1;
        (reply.refused.iter().map(|r| r.1.clone()).collect(), reply.conflicts.iter().map(|c| c.1).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chummer_core::campaign::notes::NoteShare;
    use chummer_net::SecretKey;

    fn id(n: u8) -> EndpointId {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    fn store() -> (NoteStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!("chummer-notes-{}-{}", std::process::id(), PageId::random()));
        (NoteStore::open(&dir), dir)
    }

    fn put_op(op: u64, page: &NotePage, base: u64) -> NoteOp {
        NoteOp { op, change: NoteChange::Put { page: Box::new(page.clone()), base } }
    }

    #[test]
    fn players_never_get_secrets_not_even_as_a_change() {
        let (gm, anna) = (id(1), id(2));
        let (mut st, dir) = store();
        let mut page = NotePage::new("Mama Z", None);
        page.body = "Sells guns.\n::: gm\nWorks for Lone Star.\n:::\n".into();
        page.share = NoteShare::Everyone;
        let (r, _) = st.apply(gm, Role::Gm, "GM", vec![put_op(1, &page, 0)]);
        assert_eq!(r.acked, [1]);
        let seen = st.outgoing(anna, Role::Player);
        assert_eq!(seen.pages.len(), 1);
        assert_eq!(seen.pages[0].body, "Sells guns.\n");
        // The GM changes only the secret: Anna is sent nothing.
        let mut p2 = st.pages().next().unwrap().clone();
        p2.body = "Sells guns.\n::: gm\nWorks for Knight Errant now.\n:::\n".into();
        let (r, _) = st.apply(gm, Role::Gm, "GM", vec![put_op(2, &p2, 1)]);
        assert!(r.refused.is_empty() && r.conflicts.is_empty(), "{r:?}");
        let seen = st.outgoing(anna, Role::Player);
        assert!(seen.pages.is_empty() && seen.gone.is_empty(), "{seen:?}");
        // Unshared: gone for her.
        let mut p3 = st.pages().next().unwrap().clone();
        p3.share = NoteShare::Private;
        st.apply(gm, Role::Gm, "GM", vec![put_op(3, &p3, 2)]);
        assert_eq!(st.outgoing(anna, Role::Player).gone, [page.id]);
        // Kept on disk: opened again, the same.
        let again = NoteStore::open(&dir);
        assert_eq!(again.pages().next().map(|p| p.body.clone()), Some(p2.body));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn players_pages_the_gm_reads_and_conflicts() {
        let (gm, anna, bob) = (id(1), id(2), id(3));
        let (mut st, dir) = store();
        let diary = NotePage::new("Diary", None);
        let (r, _) = st.apply(anna, Role::Player, "Anna", vec![put_op(1, &diary, 0)]);
        assert_eq!(r.acked, [1]);
        assert_eq!(st.outgoing(gm, Role::Gm).pages.len(), 1, "the GM reads it");
        assert!(st.outgoing(bob, Role::Player).pages.is_empty(), "Bob does not");
        let kept = st.pages().next().unwrap().clone();
        assert_eq!(kept.owner, Some(member_key(&anna)));
        let (r, _) = st.apply(gm, Role::Gm, "GM", vec![put_op(2, &kept, 1)]);
        assert_eq!(r.refused.len(), 1, "the GM does not write it");
        // Two edits on revision 1: the second is kept as a copy.
        let mut a = kept.clone();
        a.body = "online".into();
        let mut b = kept.clone();
        b.body = "offline".into();
        let (r, _) = st.apply(anna, Role::Player, "Anna", vec![put_op(3, &a, 1), put_op(4, &b, 1)]);
        assert_eq!(r.acked, [3, 4]);
        assert_eq!(r.conflicts.len(), 1);
        assert_eq!(st.pages().count(), 2);
        assert!(st.pages().any(|p| p.body == "offline" && p.title.starts_with("Diary (conflict, Anna, ")));
        // A resent op is taken once.
        let (r, changed) = st.apply(anna, Role::Player, "Anna", vec![put_op(4, &b, 1)]);
        assert!(r.acked == [4] && !changed);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn pictures_only_from_what_is_seen() {
        let (gm, anna) = (id(1), id(2));
        let (mut st, dir) = store();
        let mut page = NotePage::new("Docks", None);
        page.body = "![](blob:aa11)\n::: gm\n![](blob:bb22)\n:::\n".into();
        page.share = NoteShare::Everyone;
        st.apply(gm, Role::Gm, "GM", vec![put_op(1, &page, 0)]);
        assert!(st.may_fetch(&anna, Role::Player, &BlobId("aa11".into())));
        assert!(!st.may_fetch(&anna, Role::Player, &BlobId("bb22".into())), "a secret picture");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn copies_show_own_changes_until_answered() {
        let mut c = NoteCopies::default();
        let mut p = NotePage::new("Plan", None);
        c.put(p.clone());
        p.body = "more".into();
        c.put(p.clone());
        assert_eq!(c.outbox().len(), 1, "the last save of a page wins");
        assert_eq!(c.shown()[&p.id].body, "more");
        let op = c.outbox()[0].op;
        let mut kept = p.clone();
        kept.rev = 1;
        let (refused, conflicts) = c.take(&NotesReply { pages: vec![kept], acked: vec![op], ..Default::default() });
        assert!(refused.is_empty() && conflicts.is_empty() && c.outbox().is_empty());
        assert_eq!(c.shown()[&p.id].rev, 1);
        assert_eq!(date_of(1_766_102_400_000), "2025-12-19");
    }
}
