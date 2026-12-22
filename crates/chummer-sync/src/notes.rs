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
use chummer_core::campaign::notes::{self, put, view_for, NoteFolder, NoteItem, NotePage, NotePut, PutBy, Reader, Vault};
use chummer_core::campaign::PageId;
use chummer_net::invite::Role;
use chummer_net::EndpointId;
use serde::{Deserialize, Serialize};

/// The most pages one campaign holds, and the longest a page may be.
pub const MAX_PAGES: usize = 5000;
pub const MAX_PAGE_BYTES: usize = 512 << 10;
/// The most folders, the longest folder path and the deepest one.
pub const MAX_FOLDERS: usize = 2000;
const MAX_FOLDER_BYTES: usize = 400;
const MAX_FOLDER_DEPTH: usize = 12;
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
    /// A page, new or changed, made on revision `base` (0: a new page)
    /// from `based_on` (the page as it was then): when the page changed
    /// since, the server merges the two (a conflict copy only when both
    /// changed the same lines).
    Put {
        page: Box<NotePage>,
        base: u64,
        #[serde(default)]
        based_on: Option<Box<NotePage>>,
    },
    /// A page taken out (its owner's).
    Delete(PageId),
    /// The GM takes back what the AI assistant did to a page: it is as
    /// it was before (a new revision), out again (the AI made it), or back
    /// (the AI deleted it). The GM only.
    Undo(PageId),
    /// A page or a folder moved into `folder` ("": the top), before
    /// `before` (one of that folder's items) or last. The order is the
    /// same for everyone; a page's revision stays.
    Move { item: NoteItem, folder: String, before: Option<NoteItem> },
    /// A new folder (kept when empty), last in its parent.
    NewFolder(String),
    /// A folder renamed (or moved): what it holds goes with it.
    RenameFolder { from: String, to: String },
    /// A folder out: the pages in it its sender may delete go with it,
    /// the others up to its parent.
    DeleteFolder(String),
}

/// A page as it was before the AI assistant first changed it (made,
/// edited or deleted it), kept until the GM undoes the change or a member
/// changes the page. Only the GM's devices are sent it (it can hold
/// `::: gm` text).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiBefore {
    pub page: PageId,
    /// The page as it was (`None`: the AI made it).
    pub before: Option<NotePage>,
    /// The key the assistant used, and its label ("Claude").
    pub key: String,
    pub label: String,
    /// When the AI first changed it (Unix ms).
    pub at: i64,
}

/// The `updated_by` of a page the AI assistant changed with key `key`.
pub fn ai_author(key: &str) -> String {
    format!("{AI_PREFIX}{key}")
}

/// What `updated_by` starts with for the AI assistant.
pub const AI_PREFIX: &str = "ai:";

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
    /// To the GM's devices: before copies of what the AI assistant
    /// changed, new or changed, and those no longer kept.
    pub ai: Vec<AiBefore>,
    pub ai_gone: Vec<PageId>,
    /// This holds every page and before copy the device sees (it joined
    /// again): drop any others.
    pub full: bool,
    /// The folders this member sees, all of them, when they changed.
    #[serde(default)]
    pub folders: Option<Vec<NoteFolder>>,
}

impl NotesReply {
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty() && self.gone.is_empty() && self.acked.is_empty() && self.refused.is_empty() && self.conflicts.is_empty() && self.ai.is_empty() && self.ai_gone.is_empty() && !self.full && self.folders.is_none()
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
    /// Before copies of what the AI assistant changed
    /// (`notes/before/<id>.json`).
    befores: BTreeMap<PageId, AiBefore>,
    /// The view each device was last sent of each page it sees.
    sent: BTreeMap<(EndpointId, PageId), NotePage>,
    /// The before copies each GM device was last sent.
    sent_ai: BTreeMap<(EndpointId, PageId), AiBefore>,
    /// The folders, kept when empty (`notes/tree/folders.json`), and the
    /// list each device was last sent.
    folders: Vec<NoteFolder>,
    sent_folders: BTreeMap<EndpointId, Vec<NoteFolder>>,
    /// Devices that joined again: their next answer holds everything.
    fresh: BTreeSet<EndpointId>,
    seen: VecDeque<(EndpointId, u64)>,
    seen_set: HashSet<(EndpointId, u64)>,
}

/// Where the before copies are kept, in the notes folder (not `*.json`
/// beside the pages: those are pages).
const BEFORE_DIR: &str = "before";
/// Where the folders are kept, in the notes folder.
const TREE_DIR: &str = "tree";
const FOLDERS_FILE: &str = "folders.json";

fn owner_reader(owner: &Option<String>) -> Reader<'_> {
    match owner {
        None => Reader::Gm,
        Some(k) => Reader::Player(k),
    }
}

/// A page without its text: enough to see what an op moved or renamed.
fn shell(p: &NotePage) -> NotePage {
    NotePage { id: p.id, folder: p.folder.clone(), title: p.title.clone(), body: String::new(), owner: p.owner.clone(), share: p.share.clone(), rev: p.rev, updated_by: String::new(), updated_at: 0, order: p.order }
}

fn read_json<T: serde::de::DeserializeOwned>(dir: &Path, mut each: impl FnMut(T)) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<T>(&b).map_err(|e| e.to_string())) {
            Ok(n) => each(n),
            Err(e) => tracing::warn!("{}: {e}", p.display()),
        }
    }
}

impl NoteStore {
    /// The pages saved in `dir` (unreadable files are skipped, and said).
    pub fn open(dir: &Path) -> NoteStore {
        let mut pages = BTreeMap::new();
        read_json(dir, |mut n: NotePage| {
            n.folder = notes::clean_folder(&n.folder);
            pages.insert(n.id, n);
        });
        let mut befores = BTreeMap::new();
        read_json(&dir.join(BEFORE_DIR), |b: AiBefore| {
            befores.insert(b.page, b);
        });
        let path = dir.join(TREE_DIR).join(FOLDERS_FILE);
        let mut folders: Vec<NoteFolder> = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                tracing::warn!("{}: {e}", path.display());
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        // Folders from before they were kept: made from the pages'.
        let made = Vault { pages: &mut pages, folders: &mut folders }.ensure_all();
        let mut st = NoteStore { dir: dir.to_owned(), pages, befores, sent: BTreeMap::new(), sent_ai: BTreeMap::new(), folders, sent_folders: BTreeMap::new(), fresh: BTreeSet::new(), seen: VecDeque::new(), seen_set: HashSet::new() };
        if made {
            st.save_folders();
        }
        // Links by title from before links were kept by id: by id now.
        for id in st.link_all(None) {
            if let Err(e) = st.save(&id) {
                tracing::warn!("could not save page {id}: {e}");
            }
        }
        st
    }

    /// Page `id`'s links by title written by id, as its owner finds them
    /// (a link to a page they do not read stays a title).
    fn link_one(&mut self, id: &PageId) {
        let Some(q) = self.pages.get(id) else { return };
        let r = owner_reader(&q.owner);
        let seen: Vec<NotePage> = self.pages.values().filter(|p| p.readable_by(r)).map(shell).collect();
        if let Some(b) = notes::titles_to_ids(&q.body, &seen, &q.folder, |_| None) {
            if let Some(q) = self.pages.get_mut(id) {
                q.body = b;
            }
        }
    }

    /// The links to pages taken out (`gone`) written as their titles, in
    /// the pages whose owner read them (else they stay, shown as a page
    /// no longer there); those pages get a new revision.
    fn unlink(&mut self, gone: &[NotePage], by: &str) {
        let now = crate::hub::now_ms();
        for q in self.pages.values_mut() {
            if !q.body.contains("[[id:") {
                continue;
            }
            let r = owner_reader(&q.owner);
            let body = notes::ids_to_titles(&q.body, gone, |p| p.readable_by(r));
            if body != q.body {
                q.body = body;
                q.rev += 1;
                q.updated_by = by.to_owned();
                q.updated_at = now;
            }
        }
    }

    /// Every page's links by title that now name a page (one was made,
    /// renamed or moved), written by id; those pages get a new revision
    /// (`by`: by whom; none: keep who changed them last). Returns them.
    fn link_all(&mut self, by: Option<&str>) -> Vec<PageId> {
        let shells: Vec<NotePage> = self.pages.values().map(shell).collect();
        let mut seen: BTreeMap<Option<String>, Vec<NotePage>> = BTreeMap::new();
        let mut changed = Vec::new();
        let now = crate::hub::now_ms();
        let ids: Vec<PageId> = self.pages.keys().copied().collect();
        for id in ids {
            let q = &self.pages[&id];
            if !notes::links(&q.body).iter().any(|l| matches!(l, notes::NoteLink::Page { target, .. } if notes::link_id(target).is_none())) {
                continue;
            }
            let vis = seen.entry(q.owner.clone()).or_insert_with(|| {
                let r = owner_reader(&q.owner);
                shells.iter().filter(|p| p.readable_by(r)).cloned().collect()
            });
            if let Some(b) = notes::titles_to_ids(&q.body, vis, &q.folder, |_| None) {
                if let Some(q) = self.pages.get_mut(&id) {
                    q.body = b;
                    q.rev += 1;
                    if let Some(by) = by {
                        q.updated_by = by.to_owned();
                        q.updated_at = now;
                    }
                    changed.push(id);
                }
            }
        }
        changed
    }

    /// The folders, kept when empty.
    pub fn folders(&self) -> &[NoteFolder] {
        &self.folders
    }

    fn save_folders(&self) {
        let dir = self.dir.join(TREE_DIR);
        let r = std::fs::create_dir_all(&dir).and_then(|_| crate::persist::write_atomic(&dir.join(FOLDERS_FILE), &serde_json::to_vec_pretty(&self.folders).expect("folders serialise")));
        if let Err(e) = r {
            tracing::warn!("could not save the notes' folders: {e}");
        }
    }

    fn vault(&mut self) -> Vault<'_> {
        Vault { pages: &mut self.pages, folders: &mut self.folders }
    }

    /// Whether folder `path` may be made (with those around it).
    fn room_for(&self, path: &str) -> Result<(), String> {
        let path = notes::clean_folder(path);
        if path.len() > MAX_FOLDER_BYTES || path.split('/').count() > MAX_FOLDER_DEPTH {
            return Err("the folder's path is too long".into());
        }
        let mut new = 0;
        let mut p = path.as_str();
        while !p.is_empty() {
            if !self.folders.iter().any(|f| f.path == p) {
                new += 1;
            }
            p = notes::parent_folder(p);
        }
        if new > 0 && self.folders.len() + new > MAX_FOLDERS {
            return Err("too many folders".into());
        }
        Ok(())
    }

    /// Whether `role` (`key`) may rename, move or delete folder `path`:
    /// the GM any; a player one of theirs that holds only theirs.
    fn may_change_folder(&self, role: Role, key: &str, path: &str) -> Result<(), String> {
        if !self.folders.iter().any(|f| f.path == path) {
            return Err("the folder is no longer there".into());
        }
        if role == Role::Gm {
            return Ok(());
        }
        let theirs = self.folders.iter().filter(|f| notes::in_folder(&f.path, path)).all(|f| f.owner.as_deref() == Some(key)) && self.pages.values().filter(|p| notes::in_folder(&p.folder, path)).all(|p| p.owner.as_deref() == Some(key));
        if theirs {
            Ok(())
        } else {
            Err("only the folder's owner can change it".into())
        }
    }

    pub fn pages(&self) -> impl Iterator<Item = &NotePage> {
        self.pages.values()
    }

    pub fn page(&self, id: &PageId) -> Option<&NotePage> {
        self.pages.get(id)
    }

    /// The before copies of what the AI assistant changed.
    pub fn befores(&self) -> impl Iterator<Item = &AiBefore> {
        self.befores.values()
    }

    fn save_before(&self, id: &PageId) {
        let dir = self.dir.join(BEFORE_DIR);
        let path = dir.join(format!("{id}.json"));
        let r = match self.befores.get(id) {
            Some(b) => std::fs::create_dir_all(&dir).and_then(|_| crate::persist::write_atomic(&path, &serde_json::to_vec_pretty(b).expect("before copies serialise"))),
            None => match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        };
        if let Err(e) = r {
            tracing::warn!("could not save the before copy of page {id}: {e}");
        }
    }

    /// A member changed page `id` (or the GM undid the AI's change): its
    /// before copy goes.
    fn clear_before(&mut self, id: &PageId) {
        if self.befores.remove(id).is_some() {
            self.save_before(id);
        }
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
            match self.run(role, &key, name, op.change) {
                Ok((id, conflict, gone)) => {
                    // A member's change: the AI's before copies of what it
                    // took out go (the change is theirs now).
                    for g in gone {
                        self.clear_before(&g);
                    }
                    match id {
                        Some(id) if conflict => reply.conflicts.push((op.op, id)),
                        Some(id) => self.clear_before(&id),
                        None => {}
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

    /// One op, then what it means elsewhere: when a page was made, renamed
    /// or moved, links by title that now name it are written by id (those
    /// pages get new revisions), and every page and folder changed is
    /// saved. Returns the page put,
    /// deleted or undone (with whether it is a conflict copy) and the
    /// pages taken out.
    fn run(&mut self, role: Role, key: &str, name: &str, change: NoteChange) -> Result<(Option<PageId>, bool, Vec<PageId>), String> {
        let before: Vec<NotePage> = self.pages.values().map(shell).collect();
        let folders = self.folders.clone();
        let (id, conflict) = self.apply_one(role, key, name, change)?;
        let was: BTreeMap<PageId, &NotePage> = before.iter().map(|b| (b.id, b)).collect();
        if self.pages.values().any(|p| was.get(&p.id).is_none_or(|b| b.title != p.title || b.folder != p.folder)) {
            self.link_all(Some(key));
        }
        // Pages taken out: the links to them are their titles again (made
        // again, or brought back, they link again).
        let out: Vec<NotePage> = before.iter().filter(|b| !self.pages.contains_key(&b.id)).cloned().collect();
        if !out.is_empty() {
            self.unlink(&out, key);
        }
        let mut gone = Vec::new();
        for b in &before {
            match self.pages.get(&b.id) {
                Some(p) if shell(p) == *b => continue,
                Some(_) => {}
                None => gone.push(b.id),
            }
            if let Err(e) = self.save(&b.id) {
                tracing::warn!("could not save page {}: {e}", b.id);
            }
        }
        // (A new page, or a conflict copy.)
        if let Some(id) = id.filter(|id| !before.iter().any(|b| b.id == *id)) {
            if let Err(e) = self.save(&id) {
                tracing::warn!("could not save page {id}: {e}");
            }
        }
        if self.folders != folders {
            self.save_folders();
        }
        Ok((id, conflict, gone))
    }

    fn apply_one(&mut self, role: Role, key: &str, name: &str, change: NoteChange) -> Result<(Option<PageId>, bool), String> {
        let r = reader(role, key);
        match change {
            NoteChange::Put { page, base, based_on } => {
                if page.body.len() > MAX_PAGE_BYTES {
                    return Err("the page is too long".into());
                }
                let stored = self.pages.get(&page.id);
                if stored.is_none() && self.pages.len() >= MAX_PAGES {
                    return Err("too many pages".into());
                }
                if stored.is_none() {
                    self.room_for(&page.folder)?;
                }
                // A player's view of a GM page is not theirs to write
                // (and would lose its secret blocks).
                let now = crate::hub::now_ms();
                let date = date_of(now);
                let by = PutBy { reader: r, key, name, now, date: &date };
                if based_on.as_ref().is_some_and(|b| b.body.len() > MAX_PAGE_BYTES) {
                    return Err("the page is too long".into());
                }
                match put(stored, *page, base, based_on.as_deref(), by).map_err(|e| e.to_string())? {
                    NotePut::Taken(mut p) => {
                        let id = p.id;
                        // A new page: last in its folder (made if missing).
                        if !self.pages.contains_key(&id) {
                            self.vault().place_new(&mut p);
                        }
                        self.pages.insert(id, p);
                        self.link_one(&id);
                        Ok((Some(id), false))
                    }
                    NotePut::Conflict(mut p) => {
                        let id = p.id;
                        self.vault().place_new(&mut p);
                        self.pages.insert(id, p);
                        self.link_one(&id);
                        Ok((Some(id), true))
                    }
                }
            }
            NoteChange::Delete(id) => {
                let p = self.pages.get(&id).ok_or("the page is no longer there")?;
                if !p.writable_by(r) {
                    return Err("only the page's owner can delete it".into());
                }
                self.pages.remove(&id);
                Ok((Some(id), false))
            }
            NoteChange::Undo(id) => {
                if role != Role::Gm {
                    return Err("only the GM can undo the AI assistant's changes".into());
                }
                let b = self.befores.get(&id).cloned().ok_or("the AI assistant's change is no longer there to undo")?;
                let cur = self.pages.get(&id);
                match b.before {
                    // It made the page: out again.
                    None => {
                        self.pages.remove(&id);
                    }
                    // As it was, as a new revision (or back, deleted).
                    Some(mut old) => {
                        if cur.is_none() && self.pages.len() >= MAX_PAGES {
                            return Err("too many pages".into());
                        }
                        old.rev = cur.map_or(old.rev, |c| c.rev.max(old.rev)) + 1;
                        old.updated_by = key.to_owned();
                        old.updated_at = crate::hub::now_ms();
                        let owner = old.owner.clone();
                        self.vault().ensure(&old.folder, owner.as_deref());
                        self.pages.insert(id, old);
                        self.link_one(&id);
                    }
                }
                Ok((Some(id), false))
            }
            NoteChange::Move { item, folder, before } => {
                match &item {
                    NoteItem::Page(id) => {
                        let p = self.pages.get(id).ok_or("the page is no longer there")?;
                        if role != Role::Gm && !p.writable_by(r) {
                            return Err("only the page's owner can move it".into());
                        }
                    }
                    NoteItem::Folder(path) => self.may_change_folder(role, key, path)?,
                }
                self.room_for(&folder)?;
                self.vault().move_item(&item, &folder, before.as_ref()).map_err(|e| e.to_string())?;
                Ok((None, false))
            }
            NoteChange::NewFolder(path) => {
                self.room_for(&path)?;
                let owner = (role != Role::Gm).then_some(key);
                self.vault().new_folder(&path, owner).map_err(|e| e.to_string())?;
                Ok((None, false))
            }
            NoteChange::RenameFolder { from, to } => {
                self.may_change_folder(role, key, &from)?;
                self.room_for(&to)?;
                self.vault().rename_folder(&from, &to).map_err(|e| e.to_string())?;
                Ok((None, false))
            }
            NoteChange::DeleteFolder(path) => {
                self.may_change_folder(role, key, &path)?;
                self.vault().delete_folder(&path, |p| p.writable_by(r));
                Ok((None, false))
            }
        }
    }

    /// A change by the AI assistant (key `key`, labelled `label`), made as
    /// the GM's would be (revisions, conflict copies), keeping the page as
    /// it was the first time. Returns the page changed, or the conflict
    /// copy made (`true`). A player's page is refused.
    pub fn apply_ai(&mut self, key: &str, label: &str, change: NoteChange) -> Result<(Option<PageId>, bool), String> {
        let target = match &change {
            NoteChange::Put { page, .. } => Some(page.id),
            NoteChange::Delete(id) | NoteChange::Move { item: NoteItem::Page(id), .. } => Some(*id),
            NoteChange::Undo(_) => return Err("only the GM undoes".into()),
            NoteChange::Move { .. } | NoteChange::NewFolder(_) | NoteChange::RenameFolder { .. } | NoteChange::DeleteFolder(_) => None,
        };
        let before = target.and_then(|t| self.pages.get(&t).cloned());
        if before.as_ref().is_some_and(|p| !p.gm_owned()) {
            return Err("this page is a player's: the AI assistant may read it but never change it".into());
        }
        // A folder deleted: the GM's pages in it, for the GM to bring back.
        let doomed: Vec<NotePage> = match &change {
            NoteChange::DeleteFolder(path) => self.pages.values().filter(|p| p.gm_owned() && notes::in_folder(&p.folder, path)).cloned().collect(),
            _ => Vec::new(),
        };
        let author = ai_author(key);
        let (id, conflict, _) = self.run(Role::Gm, &author, label, change)?;
        let at = crate::hub::now_ms();
        let Some(target) = target else {
            for p in doomed.into_iter().filter(|p| !self.pages.contains_key(&p.id)) {
                let id = p.id;
                match self.befores.get(&id) {
                    // Made and taken out again by the AI: nothing to undo.
                    Some(b) if b.before.is_none() => {
                        self.befores.remove(&id);
                    }
                    Some(_) => {}
                    None => {
                        self.befores.insert(id, AiBefore { page: id, before: Some(p), key: key.to_owned(), label: label.to_owned(), at });
                    }
                }
                self.save_before(&id);
            }
            return Ok((None, false));
        };
        let id = id.unwrap_or(target);
        let first = AiBefore { page: id, before: if conflict { None } else { before }, key: key.to_owned(), label: label.to_owned(), at };
        self.befores.entry(id).or_insert(first);
        // Made and taken out again by the AI: nothing to undo.
        if !self.pages.contains_key(&id) && self.befores.get(&id).is_some_and(|b| b.before.is_none()) {
            self.befores.remove(&id);
        }
        self.save_before(&id);
        Ok((Some(id), conflict))
    }

    /// Forget what `peer` was sent (it joined again: it gets every page).
    pub fn forget(&mut self, peer: &EndpointId) {
        self.sent.retain(|(p, _), _| p != peer);
        self.sent_ai.retain(|(p, _), _| p != peer);
        self.sent_folders.remove(peer);
        self.fresh.insert(*peer);
    }

    /// What `peer` (a `role`) has not been sent yet; marks it sent.
    pub fn outgoing(&mut self, peer: EndpointId, role: Role) -> NotesReply {
        let key = member_key(&peer);
        let r = reader(role, &key);
        let mut out = NotesReply::default();
        let mut visible = BTreeSet::new();
        // (A player's view of a link to a page they do not read: its
        // title, as the writer wrote it; never its id.)
        let shells: Vec<NotePage> = if role == Role::Gm { Vec::new() } else { self.pages.values().map(shell).collect() };
        for (id, p) in &self.pages {
            let Some(mut view) = view_for(p, r) else { continue };
            if role != Role::Gm && view.body.contains("[[id:") {
                view.body = notes::ids_to_titles(&view.body, &shells, |x| !x.readable_by(r));
            }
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
        // The before copies: the GM's devices only.
        if role == Role::Gm {
            for (id, b) in &self.befores {
                if self.sent_ai.get(&(peer, *id)) != Some(b) {
                    out.ai.push(b.clone());
                    self.sent_ai.insert((peer, *id), b.clone());
                }
            }
            let gone: Vec<PageId> = self.sent_ai.keys().filter(|(p, id)| *p == peer && !self.befores.contains_key(id)).map(|(_, id)| *id).collect();
            for id in gone {
                self.sent_ai.remove(&(peer, id));
                out.ai_gone.push(id);
            }
        }
        let folders = notes::folders_for(self.pages.values(), &self.folders, r);
        if self.sent_folders.get(&peer) != Some(&folders) {
            self.sent_folders.insert(peer, folders.clone());
            out.folders = Some(folders);
        }
        out.full = self.fresh.remove(&peer);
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
pub(crate) fn date_of(ms: i64) -> String {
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
    /// The GM's: before copies of what the AI assistant changed.
    ai: BTreeMap<PageId, AiBefore>,
    /// The folders: the server's, and as shown.
    confirmed_folders: Vec<NoteFolder>,
    folders: Vec<NoteFolder>,
    /// Who this app is (the GM, or a player's key): what it shows before
    /// the answer is what the server will do.
    me: Option<(bool, String)>,
    /// Ops sent and not answered yet.
    sent: BTreeSet<u64>,
    /// A put waiting for an earlier put of its page, sent and not answered
    /// (op, the earlier op): it goes once that is answered, based on it.
    chain: BTreeMap<u64, u64>,
}

/// A page put, as shown before the answer: a page it has keeps its place
/// (only a move changes that); a new one goes last in its folder.
fn show_put(shown: &mut BTreeMap<PageId, NotePage>, folders: &mut Vec<NoteFolder>, mut page: NotePage) {
    match shown.get(&page.id) {
        Some(had) => {
            page.folder = had.folder.clone();
            page.order = had.order;
        }
        None => Vault { pages: shown, folders }.place_new(&mut page),
    }
    shown.insert(page.id, page);
}

/// An op that arranges the tree, as shown before the answer: as the
/// server does it for `me` (a folder deleted keeps the pages its sender
/// may not delete, moved up).
fn show_arrange(shown: &mut BTreeMap<PageId, NotePage>, folders: &mut Vec<NoteFolder>, change: &NoteChange, me: &Option<(bool, String)>) {
    let mut v = Vault { pages: shown, folders };
    let (r, owner) = match me {
        Some((false, k)) => (Some(Reader::Player(k.as_str())), Some(k.as_str())),
        Some((true, _)) => (Some(Reader::Gm), None),
        None => (None, None),
    };
    let _ = match change {
        NoteChange::Move { item, folder, before } => v.move_item(item, folder, before.as_ref()),
        NoteChange::NewFolder(path) => v.new_folder(path, owner).map(|_| ()),
        NoteChange::RenameFolder { from, to } => v.rename_folder(from, to),
        NoteChange::DeleteFolder(path) => {
            v.delete_folder(path, |p| r.is_none_or(|r| p.writable_by(r)));
            Ok(())
        }
        _ => Ok(()),
    };
}

impl NoteCopies {
    /// The pages as shown.
    pub fn shown(&self) -> &BTreeMap<PageId, NotePage> {
        &self.shown
    }

    /// The folders as shown (kept when empty).
    pub fn folders(&self) -> &[NoteFolder] {
        &self.folders
    }

    pub fn rev(&self) -> u64 {
        self.rev
    }

    /// Ops not answered yet (a resent one is taken once).
    pub fn outbox(&self) -> &[NoteOp] {
        &self.pending
    }

    /// Who this app is: the GM, or the player with member key `key`.
    pub fn set_me(&mut self, gm: bool, key: String) {
        if self.me.as_ref().is_none_or(|m| m.0 != gm || m.1 != key) {
            self.me = Some((gm, key));
        }
    }

    /// The ops to send now: all not answered, but a put waiting for an
    /// earlier one of its page. Marks them sent.
    pub fn send(&mut self) -> Vec<NoteOp> {
        let waiting: BTreeSet<u64> = self.chain.iter().filter(|(_, before)| self.pending.iter().any(|o| o.op == **before)).map(|(op, _)| *op).collect();
        let out: Vec<NoteOp> = self.pending.iter().filter(|o| !waiting.contains(&o.op)).cloned().collect();
        self.sent.extend(out.iter().map(|o| o.op));
        out
    }

    /// The server's copy of page `id`.
    pub fn confirmed(&self, id: &PageId) -> Option<&NotePage> {
        self.confirmed.get(id)
    }

    /// Whether a save of page `id` waits for its answer.
    pub fn saving(&self, id: &PageId) -> bool {
        self.pending.iter().any(|o| matches!(&o.change, NoteChange::Put { page, .. } if page.id == *id))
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

    /// Save a page (new or changed), made on the server's copy this app
    /// has: shown at once, sent.
    pub fn put(&mut self, page: NotePage) {
        let base = self.confirmed.get(&page.id).cloned();
        self.put_on(page, base);
    }

    /// Save a page made on `based_on` (the server's copy it was written
    /// from; none: a new page): if the page changed since, the server
    /// merges. Shown at once, sent.
    pub fn put_on(&mut self, page: NotePage, based_on: Option<NotePage>) {
        show_put(&mut self.shown, &mut self.folders, page.clone());
        let page = self.shown[&page.id].clone();
        let id = page.id;
        // A save of it not sent yet (offline, or between two sends): this
        // one takes its place, made on the same base.
        let unsent = self.pending.iter_mut().find(|o| !self.sent.contains(&o.op) && matches!(&o.change, NoteChange::Put { page: p, .. } if p.id == id));
        if let Some(NoteOp { change: NoteChange::Put { page: p, .. }, .. }) = unsent {
            *p = Box::new(page);
            self.rev += 1;
            return;
        }
        // One sent and not answered: this one waits for it, and is then
        // made on it.
        let earlier = self.pending.iter().rev().find(|o| matches!(&o.change, NoteChange::Put { page: p, .. } if p.id == id)).map(|o| o.op);
        let base = based_on.as_ref().map_or(0, |b| b.rev);
        self.queue(NoteChange::Put { page: Box::new(page), base, based_on: based_on.map(Box::new) });
        if let Some(e) = earlier {
            self.chain.insert(self.next_op, e);
        }
    }

    pub fn delete(&mut self, id: PageId) {
        self.shown.remove(&id);
        self.pending.retain(|o| !matches!(&o.change, NoteChange::Put { page: p, .. } if p.id == id));
        self.queue(NoteChange::Delete(id));
    }

    /// Move a page or a folder into `folder`, before `before` or last:
    /// shown at once, sent.
    pub fn move_item(&mut self, item: NoteItem, folder: String, before: Option<NoteItem>) {
        self.arrange(NoteChange::Move { item, folder, before });
    }

    pub fn new_folder(&mut self, path: String) {
        self.arrange(NoteChange::NewFolder(path));
    }

    pub fn rename_folder(&mut self, from: String, to: String) {
        self.arrange(NoteChange::RenameFolder { from, to });
    }

    /// A folder out, with the pages in it its owner may delete.
    pub fn delete_folder(&mut self, path: String) {
        self.arrange(NoteChange::DeleteFolder(path));
    }

    fn arrange(&mut self, change: NoteChange) {
        show_arrange(&mut self.shown, &mut self.folders, &change, &self.me);
        self.queue(change);
    }

    /// The GM's: what the AI assistant changed (before copies), less
    /// those being undone.
    pub fn ai(&self) -> impl Iterator<Item = &AiBefore> {
        self.ai.values().filter(|b| !self.undoing(&b.page))
    }

    /// The AI's change to page `id`, if it is still to undo.
    pub fn ai_change(&self, id: &PageId) -> Option<&AiBefore> {
        self.ai.get(id).filter(|b| !self.undoing(&b.page))
    }

    fn undoing(&self, id: &PageId) -> bool {
        self.pending.iter().any(|o| o.change == NoteChange::Undo(*id))
    }

    /// The GM undoes the AI's change to page `id`: shown at once, sent.
    pub fn undo(&mut self, id: PageId) {
        let Some(b) = self.ai.get(&id).cloned() else { return };
        match b.before {
            Some(p) => {
                self.shown.insert(id, p);
            }
            None => {
                self.shown.remove(&id);
            }
        }
        self.pending.retain(|o| !matches!(&o.change, NoteChange::Put { page: p, .. } if p.id == id));
        self.queue(NoteChange::Undo(id));
    }

    /// The server's answer or push. Returns the refusals and conflict
    /// copies made (to say).
    pub fn take(&mut self, reply: &NotesReply) -> (Vec<String>, Vec<PageId>) {
        if reply.full {
            self.confirmed.clear();
            self.ai.clear();
        }
        for b in &reply.ai {
            self.ai.insert(b.page, b.clone());
        }
        for id in &reply.ai_gone {
            self.ai.remove(id);
        }
        for p in &reply.pages {
            self.confirmed.insert(p.id, p.clone());
        }
        for id in &reply.gone {
            self.confirmed.remove(id);
        }
        if let Some(f) = &reply.folders {
            self.confirmed_folders = f.clone();
        }
        let answered: HashSet<u64> = reply.acked.iter().copied().chain(reply.refused.iter().map(|r| r.0)).collect();
        // A put that waited for one answered now: made on it when it was
        // taken (the server merges it with what it became), else on what
        // that one was made on.
        let taken: HashSet<u64> = reply.acked.iter().copied().filter(|op| !reply.conflicts.iter().any(|c| c.0 == *op)).collect();
        let waiting: Vec<(u64, u64)> = self.chain.iter().filter(|(_, e)| answered.contains(e)).map(|(o, e)| (*o, *e)).collect();
        for (op, e) in waiting {
            self.chain.remove(&op);
            let Some(NoteChange::Put { page: earlier, base: eb, based_on: eo }) = self.pending.iter().find(|o| o.op == e).map(|o| o.change.clone()) else { continue };
            let (base, on) = if taken.contains(&e) { (0, Some(earlier)) } else { (eb, eo) };
            if let Some(NoteOp { change: NoteChange::Put { base: b, based_on: o, .. }, .. }) = self.pending.iter_mut().find(|o| o.op == op) {
                *b = base;
                *o = on;
            }
        }
        self.pending.retain(|p| !answered.contains(&p.op));
        let left: HashSet<u64> = self.pending.iter().map(|o| o.op).collect();
        self.sent.retain(|op| left.contains(op));
        self.chain.retain(|op, _| left.contains(op));
        // What is shown: the server's copies with the ops still waiting on
        // top.
        self.shown = self.confirmed.clone();
        self.folders = self.confirmed_folders.clone();
        for p in &self.pending {
            match &p.change {
                NoteChange::Put { page, .. } => show_put(&mut self.shown, &mut self.folders, (**page).clone()),
                NoteChange::Delete(id) => {
                    self.shown.remove(id);
                }
                NoteChange::Undo(id) => match self.ai.get(id).map(|b| b.before.clone()) {
                    Some(Some(p)) => {
                        self.shown.insert(*id, p);
                    }
                    Some(None) => {
                        self.shown.remove(id);
                    }
                    None => {}
                },
                arrange => show_arrange(&mut self.shown, &mut self.folders, arrange, &self.me),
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
        NoteOp { op, change: NoteChange::Put { page: Box::new(page.clone()), base, based_on: None } }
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
    fn links_by_id_merges_and_folders_kept_and_filtered() {
        let (gm, anna) = (id(1), id(2));
        let (mut st, dir) = store();
        let mama = NotePage { folder: "NPCs".into(), ..NotePage::new("Mama Z", None) };
        let run = NotePage { body: "Ask [[Mama Z|her]].".into(), share: NoteShare::Everyone, ..NotePage::new("Run 3", None) };
        st.apply(gm, Role::Gm, "GM", vec![put_op(1, &mama, 0), put_op(2, &run, 0), NoteOp { op: 3, change: NoteChange::NewFolder("Empty".into()) }]);
        assert_eq!(st.folders().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["NPCs", "Empty"]);
        // Kept by id: a rename changes no other page.
        assert_eq!(st.page(&run.id).unwrap().body, format!("Ask [[id:{}|her]].", mama.id));
        let mut renamed = st.page(&mama.id).unwrap().clone();
        renamed.title = "Mama Zed".into();
        let (r, _) = st.apply(gm, Role::Gm, "GM", vec![put_op(4, &renamed, 1)]);
        assert!(r.refused.is_empty(), "{r:?}");
        assert_eq!(st.page(&run.id).unwrap().rev, 1);
        // A link to a page made later is written by id once it is there.
        let mut v2 = st.page(&run.id).unwrap().clone();
        v2.body.push_str("\nThen [[Pier 4]].\n");
        st.apply(gm, Role::Gm, "GM", vec![put_op(7, &v2, 1)]);
        let pier = NotePage::new("Pier 4", None);
        st.apply(gm, Role::Gm, "GM", vec![put_op(8, &pier, 0)]);
        let r3 = st.page(&run.id).unwrap().clone();
        assert_eq!((r3.body.contains(&format!("[[id:{}]]", pier.id)), r3.rev), (true, 3));
        // Two edits made on rev 3: merged, not copied.
        let (mut a, mut b) = (r3.clone(), r3.clone());
        a.body = a.body.replacen("Ask", "Please ask", 1);
        b.body.push_str("Bring cash.\n");
        let on = |page: &NotePage, op| NoteOp { op, change: NoteChange::Put { page: Box::new(page.clone()), base: 3, based_on: Some(Box::new(r3.clone())) } };
        let (r, _) = st.apply(gm, Role::Gm, "GM", vec![on(&a, 9), on(&b, 10)]);
        assert!(r.conflicts.is_empty(), "{r:?}");
        let merged = &st.page(&run.id).unwrap().body;
        assert!(merged.starts_with("Please ask") && merged.ends_with("Bring cash.\n"), "{merged}");
        // Moved: the revision stays; a late save of the old draft does not move it back.
        let (r, _) = st.apply(gm, Role::Gm, "GM", vec![NoteOp { op: 5, change: NoteChange::Move { item: NoteItem::Page(run.id), folder: "Empty".into(), before: None } }]);
        assert!(r.refused.is_empty(), "{r:?}");
        let moved = st.page(&run.id).unwrap().clone();
        assert_eq!((moved.folder.as_str(), moved.rev), ("Empty", 5));
        let mut late = moved.clone();
        late.folder = String::new();
        late.body = "Ask again.".into();
        st.apply(gm, Role::Gm, "GM", vec![put_op(6, &late, 5)]);
        assert_eq!(st.page(&run.id).unwrap().folder, "Empty");
        // Anna sees the folder of the page she reads, not NPCs; a player
        // does not rename the GM's folder.
        let seen = st.outgoing(anna, Role::Player);
        assert!(seen.pages.iter().all(|p| !p.body.contains("id:")), "a player gets titles for pages she does not read: {seen:?}");
        assert_eq!(seen.folders.unwrap().iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Empty"]);
        let (r, _) = st.apply(anna, Role::Player, "Anna", vec![NoteOp { op: 1, change: NoteChange::RenameFolder { from: "Empty".into(), to: "Mine".into() } }]);
        assert_eq!(r.refused.len(), 1);
        // Kept on disk.
        let again = NoteStore::open(&dir);
        assert_eq!(again.folders(), st.folders());
        assert_eq!(again.page(&run.id).unwrap().folder, "Empty");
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
        // Sent and not answered: the next save waits, then is made on it.
        let sent = c.send();
        assert!(sent.is_empty());
        p.body = "one".into();
        c.put(p.clone());
        assert_eq!(c.send().len(), 1);
        p.body = "two".into();
        c.put(p.clone());
        p.body = "three".into();
        c.put(p.clone());
        assert_eq!(c.outbox().len(), 2, "the unsent one replaced");
        let first = c.outbox()[0].op;
        assert_eq!(c.send().iter().map(|o| o.op).collect::<Vec<_>>(), [first], "it waits for the first (resent)");
        c.take(&NotesReply { acked: vec![first], ..Default::default() });
        let next = c.send();
        let NoteChange::Put { page, base, based_on } = &next[0].change else { panic!("a put") };
        assert_eq!((page.body.as_str(), *base, based_on.as_ref().map(|b| b.body.as_str())), ("three", 0, Some("one")));
    }
}
