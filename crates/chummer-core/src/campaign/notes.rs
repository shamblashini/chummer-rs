//! The campaign's notes vault: markdown pages in folders, written by the
//! GM and by the players.
//!
//! - A page belongs to its owner: the GM (`owner: None`) or a player (their
//!   member key, 64 hex digits, the identity the chat's audiences use).
//!   The owner writes it; the GM can always read every page; who else
//!   reads it is its [`NoteShare`].
//! - `[[Page]]` and `[[Page|shown text]]` link pages; `[[npc:…]]`,
//!   `[[item:…]]`, `[[rule:…]]` and `[[board:…]]` embed a member, a
//!   knowledge entry or a board; `![](blob:<hash>)` is a picture; `#tag`
//!   tags the page. All of these are read from the body ([`parse`]):
//!   nothing about them is stored or synced.
//! - In the GM's pages, `::: gm` … `:::` blocks are secret: a player's
//!   view of the page ([`view_for`]) never has them.
//!
//! - A page link is kept by the page's id (`[[id:…]]`): a rename or a
//!   move breaks none. People and the AI assistant read and write titles
//!   ([`ids_to_titles`], [`titles_to_ids`]); an export writes titles.
//!
//! The server keeps the full pages and sends each member their view; a
//! put on an old revision is merged with what changed since ([`merge3`]),
//! and kept as a conflict copy only when both changed the same lines, so
//! nothing is lost ([`put`]).

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::PageId;

/// Who reads a page besides its owner and the GM.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NoteShare {
    /// Only its owner (and the GM).
    #[default]
    Private,
    /// Everyone in the campaign.
    Everyone,
    /// These members (member keys, hex).
    Members(Vec<String>),
}

/// A page of the vault.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotePage {
    pub id: PageId,
    /// Its folder ("NPCs/Fixers"; empty: the top).
    pub folder: String,
    pub title: String,
    /// Markdown.
    pub body: String,
    /// The player who owns it (member key, hex); `None`: the GM.
    pub owner: Option<String>,
    pub share: NoteShare,
    /// Counts the puts the server took.
    pub rev: u64,
    /// Who made the last change (member key, hex) and when (Unix ms).
    pub updated_by: String,
    pub updated_at: i64,
    /// Its place among the folders and pages of its folder (low first;
    /// the server sets it: [`Vault`]).
    #[serde(default)]
    pub order: i64,
}

/// Who is looking: the GM, or a player by member key (hex).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader<'a> {
    Gm,
    Player(&'a str),
}

impl NotePage {
    pub fn new(title: impl Into<String>, owner: Option<String>) -> NotePage {
        NotePage { id: PageId::random(), title: title.into(), owner, ..Default::default() }
    }

    /// "NPCs/Fixers/Mama Z".
    pub fn path(&self) -> String {
        if self.folder.is_empty() {
            self.title.clone()
        } else {
            format!("{}/{}", self.folder.trim_end_matches('/'), self.title)
        }
    }

    pub fn gm_owned(&self) -> bool {
        self.owner.is_none()
    }

    /// Whether `v` may read it: the GM always, its owner, and those it is
    /// shared with.
    pub fn readable_by(&self, v: Reader) -> bool {
        match v {
            Reader::Gm => true,
            Reader::Player(me) => {
                self.owner.as_deref() == Some(me)
                    || match &self.share {
                        NoteShare::Private => false,
                        NoteShare::Everyone => true,
                        NoteShare::Members(m) => m.iter().any(|x| x == me),
                    }
            }
        }
    }

    /// Whether `v` may change it: its owner only (the GM reads the
    /// players' pages, and does not write them).
    pub fn writable_by(&self, v: Reader) -> bool {
        match (v, &self.owner) {
            (Reader::Gm, None) => true,
            (Reader::Player(me), Some(o)) => o == me,
            _ => false,
        }
    }
}

/// The page as `v` may see it: none if they may not; a player's view of
/// a GM page without its secret blocks.
pub fn view_for(page: &NotePage, v: Reader) -> Option<NotePage> {
    if !page.readable_by(v) {
        return None;
    }
    let mut out = page.clone();
    if v != Reader::Gm && page.gm_owned() {
        out.body = strip_gm(&page.body);
        // (When and by whom it last changed would say a secret changed;
        // a player does not write the GM's pages, so needs no revision.)
        out.rev = 0;
        out.updated_by.clear();
        out.updated_at = 0;
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Secret blocks
// ---------------------------------------------------------------------------

/// The line that opens a secret block.
pub const GM_OPEN: &str = "::: gm";
/// The line that closes it.
pub const GM_CLOSE: &str = ":::";

/// The byte ranges of the secret blocks, their fence lines included. A
/// block left open runs to the end (hidden rather than shown). Fences
/// inside code blocks do not count.
pub fn gm_blocks(body: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    let mut code = false;
    let mut at = 0;
    for line in body.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with("```") {
            code = !code;
        } else if !code {
            match open {
                None if t.eq_ignore_ascii_case(GM_OPEN) || t.eq_ignore_ascii_case(":::gm") => open = Some(at),
                Some(start) if t == GM_CLOSE => {
                    out.push(start..at + line.len());
                    open = None;
                }
                _ => {}
            }
        }
        at += line.len();
    }
    if let Some(start) = open {
        out.push(start..body.len());
    }
    out
}

/// The body without its secret blocks.
pub fn strip_gm(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut at = 0;
    for r in gm_blocks(body) {
        out.push_str(&body[at..r.start]);
        at = r.end;
    }
    out.push_str(&body[at..]);
    out
}

/// The body with `selection` (byte range) wrapped in a secret block, on
/// lines of its own: what the editor's "GM secret" button does. Returns
/// the new body and where the cursor goes (inside the block).
pub fn wrap_gm(body: &str, selection: Range<usize>) -> (String, usize) {
    let (start, end) = (selection.start.min(body.len()), selection.end.min(body.len()).max(selection.start.min(body.len())));
    let (before, inner, after) = (&body[..start], &body[start..end], &body[end..]);
    let mut out = String::with_capacity(body.len() + 16);
    out.push_str(before);
    if !before.is_empty() && !before.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(GM_OPEN);
    out.push('\n');
    let cursor = out.len() + inner.len();
    out.push_str(inner);
    if !inner.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(GM_CLOSE);
    if !after.starts_with('\n') {
        out.push('\n');
    }
    out.push_str(after);
    (out, cursor)
}

// ---------------------------------------------------------------------------
// Links, embeds, pictures and tags
// ---------------------------------------------------------------------------

/// What an embed shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmbedKind {
    /// A campaign member (`npc:` or `member:`).
    Member,
    /// A knowledge entry: an item, or a rule.
    Item,
    Rule,
    Board,
}

impl EmbedKind {
    fn from_prefix(p: &str) -> Option<EmbedKind> {
        match p.to_ascii_lowercase().as_str() {
            "npc" | "member" | "pc" => Some(EmbedKind::Member),
            "item" => Some(EmbedKind::Item),
            "rule" => Some(EmbedKind::Rule),
            "board" | "map" => Some(EmbedKind::Board),
            _ => None,
        }
    }
}

/// A link of a page's body, with where it is (bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoteLink {
    /// `[[Target]]` or `[[Target|label]]`: another page (by title or
    /// path).
    Page { target: String, label: Option<String>, at: Range<usize> },
    /// `[[kind:Name]]`.
    Embed { kind: EmbedKind, name: String, label: Option<String>, at: Range<usize> },
    /// `![alt](blob:<hash>)`.
    Picture { hash: String, alt: String, at: Range<usize> },
}

impl NoteLink {
    pub fn at(&self) -> Range<usize> {
        match self {
            NoteLink::Page { at, .. } | NoteLink::Embed { at, .. } | NoteLink::Picture { at, .. } => at.clone(),
        }
    }
}

/// The byte ranges that are code (fenced blocks and `inline` spans):
/// nothing in them is a link or tag.
fn code_ranges(body: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut fence: Option<usize> = None;
    for line in body.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            match fence {
                None => fence = Some(at),
                Some(s) => {
                    out.push(s..at + line.len());
                    fence = None;
                }
            }
        } else if fence.is_none() {
            // Inline spans on the line.
            let b = line.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'`' {
                    if let Some(j) = line[i + 1..].find('`') {
                        out.push(at + i..at + i + j + 2);
                        i += j + 2;
                        continue;
                    }
                }
                i += 1;
            }
        }
        at += line.len();
    }
    if let Some(s) = fence {
        out.push(s..body.len());
    }
    out
}

fn in_any(ranges: &[Range<usize>], i: usize) -> bool {
    ranges.iter().any(|r| r.contains(&i))
}

/// The links, embeds and pictures of a body, in order.
pub fn links(body: &str) -> Vec<NoteLink> {
    let code = code_ranges(body);
    let mut out = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let rest = &body[i..];
        if rest.starts_with("[[") && !in_any(&code, i) {
            if let Some(end) = rest[2..].find("]]") {
                let inner = &rest[2..2 + end];
                let at = i..i + end + 4;
                if !inner.contains('\n') && !inner.trim().is_empty() {
                    let (target, label) = match inner.split_once('|') {
                        Some((t, l)) => (t.trim(), Some(l.trim().to_owned()).filter(|l| !l.is_empty())),
                        None => (inner.trim(), None),
                    };
                    let embed = target.split_once(':').and_then(|(p, n)| EmbedKind::from_prefix(p.trim()).map(|k| (k, n.trim())));
                    out.push(match embed {
                        Some((kind, name)) => NoteLink::Embed { kind, name: name.to_owned(), label, at: at.clone() },
                        None => NoteLink::Page { target: target.to_owned(), label, at: at.clone() },
                    });
                    i = at.end;
                    continue;
                }
            }
        }
        if rest.starts_with("![") && !in_any(&code, i) {
            if let Some(close) = rest.find("](") {
                if let Some(end) = rest[close + 2..].find(')') {
                    let alt = &rest[2..close];
                    let url = rest[close + 2..close + 2 + end].trim();
                    if let Some(hash) = url.strip_prefix("blob:") {
                        if !alt.contains('\n') && !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                            let at = i..i + close + 3 + end;
                            out.push(NoteLink::Picture { hash: hash.to_ascii_lowercase(), alt: alt.to_owned(), at: at.clone() });
                            i = at.end;
                            continue;
                        }
                    }
                }
            }
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

/// The `#tags` of a body, lower case, in order, once each. A tag starts
/// a word, has a letter, and may hold `-`, `_` and `/`; headings (`# `),
/// code and links do not count.
pub fn tags(body: &str) -> Vec<String> {
    let code = code_ranges(body);
    let linked: Vec<Range<usize>> = links(body).iter().map(NoteLink::at).collect();
    let mut out: Vec<String> = Vec::new();
    for (i, c) in body.char_indices() {
        if c != '#' || in_any(&code, i) || in_any(&linked, i) {
            continue;
        }
        let prev = body[..i].chars().next_back();
        if prev.is_some_and(|p| p.is_alphanumeric() || p == '#' || p == '&') {
            continue;
        }
        let tag: String = body[i + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/')).collect();
        let tag = tag.trim_end_matches(['/', '-']).to_lowercase();
        if tag.chars().any(char::is_alphabetic) && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out
}

/// What a body has: its links, embeds, pictures and tags.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteParts {
    pub links: Vec<NoteLink>,
    pub tags: Vec<String>,
}

pub fn parse(body: &str) -> NoteParts {
    NoteParts { links: links(body), tags: tags(body) }
}

/// The page a link's target names: its id (`id:…`), its path ("NPCs/Mama Z")
/// or, failing that, its title, case ignored. Several of the same title: the one
/// whose folder is the linking page's, else the first by folder and
/// title (whatever order `pages` is in: the server, the app and the AI
/// assistant all find the same page).
pub fn resolve<'a>(pages: &'a [NotePage], target: &str, from_folder: &str) -> Option<&'a NotePage> {
    if let Some(id) = link_id(target) {
        return pages.iter().find(|p| p.id == id);
    }
    let t = target.trim().trim_end_matches(".md");
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    let first = |v: Vec<&'a NotePage>| v.into_iter().min_by_key(|p| (p.folder.to_lowercase(), p.title.to_lowercase(), p.id));
    if let Some(p) = first(pages.iter().filter(|p| same(&p.path(), t)).collect()) {
        return Some(p);
    }
    let named: Vec<&NotePage> = pages.iter().filter(|p| same(&p.title, t)).collect();
    first(named.iter().filter(|p| same(&p.folder, from_folder)).copied().collect()).or_else(|| first(named))
}

/// The pages that link to `page` (by its path or title), in the order of
/// `pages`.
pub fn backlinks<'a>(pages: &'a [NotePage], page: &NotePage) -> Vec<&'a NotePage> {
    pages
        .iter()
        .filter(|p| p.id != page.id)
        .filter(|p| links(&p.body).iter().any(|l| matches!(l, NoteLink::Page { target, .. } if resolve(pages, target, &p.folder).is_some_and(|r| r.id == page.id))))
        .collect()
}

/// The pictures (blob hashes) a page shows to `v`: what `v` may fetch.
pub fn pictures_for(page: &NotePage, v: Reader) -> Vec<String> {
    view_for(page, v).map(|p| links(&p.body).into_iter().filter_map(|l| if let NoteLink::Picture { hash, .. } = l { Some(hash) } else { None }).collect()).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Folders and the order of the tree
// ---------------------------------------------------------------------------

/// A folder of the vault, kept even when empty. Its path ("NPCs/Fixers")
/// is what names it; pages name theirs the same way ([`NotePage::folder`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteFolder {
    pub path: String,
    /// Its place among the folders and pages of its parent (low first).
    pub order: i64,
    /// The player who made it (member key, hex); `None`: the GM's.
    pub owner: Option<String>,
}

/// A thing in the tree: a page or a folder (by path).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NoteItem {
    Page(PageId),
    Folder(String),
}

/// The gap left between neighbours: a move takes the middle, so it
/// changes only the item moved (until a gap runs out).
pub const ORDER_STEP: i64 = 1 << 16;

/// "NPCs / Fixers/" as "NPCs/Fixers".
pub fn clean_folder(f: &str) -> String {
    f.split('/').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("/")
}

/// The folder a folder is in ("NPCs" of "NPCs/Fixers"; "" at the top).
pub fn parent_folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |x| x.0)
}

/// A folder's own name ("Fixers" of "NPCs/Fixers").
pub fn folder_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |x| x.1)
}

/// Whether `path` is `folder` or inside it (every path is in "").
pub fn in_folder(path: &str, folder: &str) -> bool {
    folder.is_empty() || path == folder || path.strip_prefix(folder).is_some_and(|r| r.starts_with('/'))
}

fn join_folder(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// The folders and their ancestors, each once.
fn with_ancestors<'a>(paths: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for p in paths {
        let mut p = p;
        while !p.is_empty() && out.insert(p.to_owned()) {
            p = parent_folder(p);
        }
    }
    out
}

/// The children of `parent` in their order: (item, order). Ties (pages
/// and folders from before there was an order) go folders first, then
/// by name.
fn children<'a>(pages: impl Iterator<Item = &'a NotePage>, folders: &[NoteFolder], parent: &str) -> Vec<(NoteItem, i64)> {
    let mut v: Vec<(i64, u8, String, NoteItem)> = Vec::new();
    for f in folders.iter().filter(|f| !f.path.is_empty() && parent_folder(&f.path) == parent) {
        v.push((f.order, 0, folder_name(&f.path).to_lowercase(), NoteItem::Folder(f.path.clone())));
    }
    for p in pages.filter(|p| p.folder == parent) {
        v.push((p.order, 1, format!("{}\u{0}{}", p.title.to_lowercase(), p.id), NoteItem::Page(p.id)));
    }
    v.sort_by(|a, b| (a.0, a.1, &a.2).cmp(&(b.0, b.1, &b.2)));
    v.into_iter().map(|(o, _, _, i)| (i, o)).collect()
}

/// A row of the tree as shown: an item and how deep it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    pub item: NoteItem,
    pub depth: usize,
}

/// The vault as a tree, in order, folders before what they hold. A page
/// in a folder with no record of its own still shows (in that folder).
pub fn tree(pages: &[NotePage], folders: &[NoteFolder]) -> Vec<TreeRow> {
    let mut all: Vec<NoteFolder> = folders.to_vec();
    let known: BTreeSet<String> = folders.iter().map(|f| f.path.clone()).collect();
    for p in with_ancestors(pages.iter().map(|p| p.folder.as_str())) {
        if !known.contains(&p) {
            all.push(NoteFolder { path: p, ..Default::default() });
        }
    }
    let mut out = Vec::new();
    fn walk(pages: &[NotePage], folders: &[NoteFolder], parent: &str, depth: usize, out: &mut Vec<TreeRow>) {
        for (item, _) in children(pages.iter(), folders, parent) {
            let sub = if let NoteItem::Folder(f) = &item { Some(f.clone()) } else { None };
            out.push(TreeRow { item, depth });
            if let Some(f) = sub {
                walk(pages, folders, &f, depth + 1, out);
            }
        }
    }
    walk(pages, &all, "", 0, &mut out);
    out
}

/// The folders `v` sees: the GM all; a player those that hold (at any
/// depth) a page they read, and their own, with the folders around them.
/// A folder's name can be a secret, so no other.
pub fn folders_for<'a>(pages: impl Iterator<Item = &'a NotePage>, folders: &[NoteFolder], v: Reader) -> Vec<NoteFolder> {
    let Reader::Player(me) = v else { return folders.to_vec() };
    let seen: Vec<&str> = pages.filter(|p| p.readable_by(v)).map(|p| p.folder.as_str()).chain(folders.iter().filter(|f| f.owner.as_deref() == Some(me)).map(|f| f.path.as_str())).collect();
    let keep = with_ancestors(seen.into_iter());
    folders.iter().filter(|f| keep.contains(&f.path)).cloned().collect()
}

/// The pages and folders of a vault, to arrange: the server's whole
/// vault, or an app's copy of what it sees.
pub struct Vault<'a> {
    pub pages: &'a mut BTreeMap<PageId, NotePage>,
    pub folders: &'a mut Vec<NoteFolder>,
}

impl Vault<'_> {
    fn children(&self, parent: &str) -> Vec<(NoteItem, i64)> {
        children(self.pages.values(), self.folders, parent)
    }

    pub fn folder(&self, path: &str) -> Option<&NoteFolder> {
        self.folders.iter().find(|f| f.path == path)
    }

    /// The order after the last child of `parent`.
    fn last(&self, parent: &str) -> i64 {
        self.children(parent).iter().map(|c| c.1).max().map_or(ORDER_STEP, |m| m.saturating_add(ORDER_STEP))
    }

    /// Records for the folders pages name that have none (pages from
    /// before folders were kept), in place by name.
    pub fn ensure_all(&mut self) -> bool {
        let known: BTreeSet<String> = self.folders.iter().map(|f| f.path.clone()).collect();
        let owners: BTreeMap<String, Option<String>> = self.pages.values().map(|p| (p.folder.clone(), p.owner.clone())).collect();
        let missing: Vec<String> = with_ancestors(self.pages.values().map(|p| p.folder.as_str())).into_iter().filter(|p| !known.contains(p)).collect();
        for path in &missing {
            let owner = owners.get(path).cloned().flatten();
            self.folders.push(NoteFolder { path: path.clone(), order: 0, owner });
        }
        !missing.is_empty()
    }

    /// The folder `path` and those around it, made (last in their
    /// parents) where missing, as `owner`'s. True: one was made.
    pub fn ensure(&mut self, path: &str, owner: Option<&str>) -> bool {
        let path = clean_folder(path);
        let mut made = false;
        let mut at = String::new();
        for seg in path.split('/').filter(|s| !s.is_empty()) {
            let parent = std::mem::take(&mut at);
            at = join_folder(&parent, seg);
            if self.folder(&at).is_none() {
                let order = self.last(&parent);
                self.folders.push(NoteFolder { path: at.clone(), order, owner: owner.map(str::to_owned) });
                made = true;
            }
        }
        made
    }

    /// A new page (not in the vault yet) goes last in its folder, which
    /// is made if missing.
    pub fn place_new(&mut self, page: &mut NotePage) {
        page.folder = clean_folder(&page.folder);
        self.ensure(&page.folder.clone(), page.owner.as_deref());
        page.order = self.last(&page.folder);
    }

    fn set_order(&mut self, item: &NoteItem, order: i64) {
        match item {
            NoteItem::Page(id) => {
                if let Some(p) = self.pages.get_mut(id) {
                    p.order = order;
                }
            }
            NoteItem::Folder(path) => {
                if let Some(f) = self.folders.iter_mut().find(|f| f.path == *path) {
                    f.order = order;
                }
            }
        }
    }

    /// Put `item` (already in `parent`) before `before` there, or last.
    fn position(&mut self, item: &NoteItem, parent: &str, before: Option<&NoteItem>) {
        let sibs: Vec<(NoteItem, i64)> = self.children(parent).into_iter().filter(|(i, _)| i != item).collect();
        let at = before.and_then(|b| sibs.iter().position(|(i, _)| i == b)).unwrap_or(sibs.len());
        let prev = at.checked_sub(1).map(|i| sibs[i].1);
        let next = sibs.get(at).map(|s| s.1);
        let order = match (prev, next) {
            (None, None) => Some(ORDER_STEP),
            (Some(p), None) => p.checked_add(ORDER_STEP),
            (None, Some(n)) => n.checked_sub(ORDER_STEP),
            (Some(p), Some(n)) => (n.checked_sub(p).is_some_and(|d| d >= 2)).then(|| p + (n - p) / 2),
        };
        match order {
            Some(o) => self.set_order(item, o),
            // No room left between them: the whole folder numbered again.
            None => {
                let mut list: Vec<NoteItem> = sibs.into_iter().map(|s| s.0).collect();
                list.insert(at, item.clone());
                for (k, it) in list.iter().enumerate() {
                    self.set_order(it, (k as i64 + 1) * ORDER_STEP);
                }
            }
        }
    }

    /// Move `item` into the folder `into` ("": the top), before `before`
    /// (one of that folder's items) or last. A folder takes what it holds.
    pub fn move_item(&mut self, item: &NoteItem, into: &str, before: Option<&NoteItem>) -> Result<(), NoteError> {
        let into = clean_folder(into);
        match item {
            NoteItem::Page(id) => {
                let owner = self.pages.get(id).ok_or(NoteError::Missing)?.owner.clone();
                self.ensure(&into, owner.as_deref());
                if let Some(p) = self.pages.get_mut(id) {
                    p.folder = into.clone();
                }
                self.position(item, &into, before);
            }
            NoteItem::Folder(path) => {
                let owner = self.folder(path).ok_or(NoteError::Missing)?.owner.clone();
                if in_folder(&into, path) {
                    return Err(NoteError::IntoItself);
                }
                let new = join_folder(&into, folder_name(path));
                if new != *path {
                    self.ensure(&into, owner.as_deref());
                    self.rename_folder(path, &new)?;
                }
                self.position(&NoteItem::Folder(new), &into, before);
            }
        }
        Ok(())
    }

    /// A new folder, last in its parent. False: it was there already.
    pub fn new_folder(&mut self, path: &str, owner: Option<&str>) -> Result<bool, NoteError> {
        let path = clean_folder(path);
        if path.is_empty() {
            return Err(NoteError::NoFolderName);
        }
        Ok(self.ensure(&path, owner))
    }

    /// The folder `from` (and all it holds) is `to` now; in the same
    /// place when only its name changed, else last in its new parent.
    pub fn rename_folder(&mut self, from: &str, to: &str) -> Result<(), NoteError> {
        let to = clean_folder(to);
        let owner = self.folder(from).ok_or(NoteError::Missing)?.owner.clone();
        if to.is_empty() {
            return Err(NoteError::NoFolderName);
        }
        if to == from {
            return Ok(());
        }
        if in_folder(&to, from) {
            return Err(NoteError::IntoItself);
        }
        if self.folders.iter().any(|f| f.path != from && f.path.eq_ignore_ascii_case(&to)) {
            return Err(NoteError::FolderExists);
        }
        let moved = parent_folder(&to) != parent_folder(from);
        let new_parent = parent_folder(&to).to_owned();
        self.ensure(&new_parent, owner.as_deref());
        let order = self.last(&new_parent);
        let re = |p: &str| format!("{to}{}", &p[from.len()..]);
        for f in self.folders.iter_mut().filter(|f| in_folder(&f.path, from)) {
            f.path = re(&f.path);
        }
        for p in self.pages.values_mut().filter(|p| in_folder(&p.folder, from)) {
            p.folder = re(&p.folder);
        }
        if moved {
            self.set_order(&NoteItem::Folder(to), order);
        }
        Ok(())
    }

    /// The pages in folder `path`, at any depth.
    pub fn pages_in(&self, path: &str) -> Vec<PageId> {
        self.pages.values().filter(|p| in_folder(&p.folder, path)).map(|p| p.id).collect()
    }

    /// The folder `path` out, with what it holds: the pages `can_delete`
    /// allows are deleted (returned), the others go up to its parent.
    pub fn delete_folder(&mut self, path: &str, can_delete: impl Fn(&NotePage) -> bool) -> Vec<PageId> {
        if path.is_empty() {
            return Vec::new();
        }
        let up = parent_folder(path).to_owned();
        let mut gone = Vec::new();
        for id in self.pages_in(path) {
            if self.pages.get(&id).is_some_and(&can_delete) {
                self.pages.remove(&id);
                gone.push(id);
            } else if let Some(p) = self.pages.get_mut(&id) {
                p.folder = up.clone();
                let mut p = p.clone();
                self.place_new(&mut p);
                if let Some(q) = self.pages.get_mut(&id) {
                    q.order = p.order;
                }
            }
        }
        self.folders.retain(|f| !in_folder(&f.path, path));
        gone
    }
}

// ---------------------------------------------------------------------------
// Links by id
// ---------------------------------------------------------------------------

/// `body` with each page link's target replaced where `to` gives a new
/// one (given the target as written, trimmed), its `|label` kept; `None`
/// when nothing changed. Code is left as it is.
pub fn retarget_links(body: &str, mut to: impl FnMut(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(body.len());
    let mut at = 0;
    let mut changed = false;
    for l in links(body) {
        let NoteLink::Page { target, at: r, .. } = l else { continue };
        let Some(new) = to(&target) else { continue };
        let inner = &body[r.start + 2..r.end - 2];
        let label = inner.split_once('|').map(|(_, l)| l);
        out.push_str(&body[at..r.start]);
        out.push_str("[[");
        out.push_str(&new);
        if let Some(l) = label {
            out.push('|');
            out.push_str(l);
        }
        out.push_str("]]");
        at = r.end;
        changed = true;
    }
    if !changed {
        return None;
    }
    out.push_str(&body[at..]);
    Some(out)
}

/// A page link by id, as bodies keep them: `[[id:<page id>]]` (or
/// `[[id:<page id>|text]]`), so a rename or a move breaks nothing. What
/// people (and the AI assistant) read and write is `[[Title]]`: the
/// editor, the reading view and MCP show titles ([`ids_to_titles`]), and
/// a save turns the titles back ([`titles_to_ids`]).
pub const ID_LINK: &str = "id:";

/// The page an `id:` link target names.
pub fn link_id(target: &str) -> Option<PageId> {
    target.trim().strip_prefix(ID_LINK)?.trim().parse().ok()
}

/// What a link to `p` is written as among `pages`: its title, or its path
/// when another page has the title too.
pub fn link_name(p: &NotePage, pages: &[NotePage]) -> String {
    if pages.iter().any(|x| x.id != p.id && x.title.trim().eq_ignore_ascii_case(p.title.trim())) {
        p.path()
    } else {
        p.title.clone()
    }
}

/// `body` with its id links to pages of `pages` that `convert` takes
/// written as titles (or paths: [`link_name`]); the others stay as they
/// are.
pub fn ids_to_titles(body: &str, pages: &[NotePage], convert: impl Fn(&NotePage) -> bool) -> String {
    retarget_links(body, |target| {
        let id = link_id(target)?;
        let p = pages.iter().find(|p| p.id == id).filter(|p| convert(p))?;
        Some(link_name(p, pages))
    })
    .unwrap_or_else(|| body.to_owned())
}

/// `body` with its title and path links written by id where one of
/// `pages` is the page they name ([`resolve`], from `from_folder`), else
/// where `known` names one (the titles as they were when the writing
/// began: a page renamed meanwhile is still found). Links to no page stay
/// titles. `None`: nothing changed.
pub fn titles_to_ids(body: &str, pages: &[NotePage], from_folder: &str, known: impl Fn(&str) -> Option<PageId>) -> Option<String> {
    retarget_links(body, |target| {
        if link_id(target).is_some() {
            return None;
        }
        let id = resolve(pages, target, from_folder).map(|p| p.id).or_else(|| known(target))?;
        Some(format!("{ID_LINK}{id}"))
    })
}

// ---------------------------------------------------------------------------
// Three-way merge
// ---------------------------------------------------------------------------

/// The hunks that turn `a` into `b` (lines): (lines of `a`, lines of
/// `b`), in order. The common start and end are skipped first; a middle
/// too large to compare closely is one hunk.
fn diff(a: &[&str], b: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let (a2, b2) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let (n, m) = (a2.len(), b2.len());
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 || m == 0 || n.saturating_mul(m) > 4_000_000 {
        return vec![(pre..pre + n, pre..pre + m)];
    }
    // The longest common lines from each (i, j) on.
    let w = m + 1;
    let mut t = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a2[i] == b2[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j, mut si, mut sj) = (0, 0, 0, 0);
    while i < n || j < m {
        if i < n && j < m && a2[i] == b2[j] {
            if si < i || sj < j {
                out.push((pre + si..pre + i, pre + sj..pre + j));
            }
            i += 1;
            j += 1;
            (si, sj) = (i, j);
        } else if j < m && (i == n || t[i * w + j + 1] >= t[(i + 1) * w + j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if si < n || sj < m {
        out.push((pre + si..pre + n, pre + sj..pre + m));
    }
    out
}

/// Whether two changes of the base touch the same lines (two insertions
/// at one place count).
fn clash(a: &Range<usize>, b: &Range<usize>) -> bool {
    (a.start < b.end && b.start < a.end) || (a.is_empty() && b.is_empty() && a.start == b.start)
}

/// A line-based three-way merge: what `theirs` and `mine` each changed
/// from `base`, both kept. `None` when they changed the same lines
/// differently (a conflict).
pub fn merge3(base: &str, theirs: &str, mine: &str) -> Option<String> {
    if theirs == mine || base == mine {
        return Some(theirs.to_owned());
    }
    if base == theirs {
        return Some(mine.to_owned());
    }
    // A last line without its newline: given one, so a line typed after
    // it does not count as a change to it; the end as the side that
    // changed it.
    let nl = |s: &str| s.ends_with('\n') || s.is_empty();
    let end = if nl(mine) != nl(base) { nl(mine) } else { nl(theirs) };
    let whole = |s: &str| if nl(s) { s.to_owned() } else { format!("{s}\n") };
    let (base, theirs, mine) = (whole(base), whole(theirs), whole(mine));
    let (o, t, m): (Vec<&str>, Vec<&str>, Vec<&str>) = (base.split_inclusive('\n').collect(), theirs.split_inclusive('\n').collect(), mine.split_inclusive('\n').collect());
    let (ht, hm) = (diff(&o, &t), diff(&o, &m));
    let mut out = String::with_capacity(theirs.len().max(mine.len()));
    let (mut at, mut x, mut y) = (0, 0, 0);
    loop {
        let (r, lines) = match (ht.get(x), hm.get(y)) {
            (None, None) => break,
            (Some(a), Some(b)) if clash(&a.0, &b.0) => {
                // The same change on both sides is no conflict.
                if a.0 != b.0 || t[a.1.clone()] != m[b.1.clone()] {
                    return None;
                }
                x += 1;
                y += 1;
                (a.0.clone(), &t[a.1.clone()])
            }
            (Some(a), Some(b)) if (a.0.start, !a.0.is_empty()) <= (b.0.start, !b.0.is_empty()) => {
                x += 1;
                (a.0.clone(), &t[a.1.clone()])
            }
            (Some(a), None) => {
                x += 1;
                (a.0.clone(), &t[a.1.clone()])
            }
            (_, Some(b)) => {
                y += 1;
                (b.0.clone(), &m[b.1.clone()])
            }
        };
        for l in &o[at..r.start] {
            out.push_str(l);
        }
        for l in lines {
            out.push_str(l);
        }
        at = r.end;
    }
    for l in &o[at..] {
        out.push_str(l);
    }
    if !end && out.ends_with('\n') {
        out.pop();
    }
    Some(out)
}

// ---------------------------------------------------------------------------
// Puts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoteError {
    #[error("Only the page's owner can change it")]
    NotOwner,
    #[error("The page is no longer there")]
    Missing,
    #[error("A page needs a title")]
    NoTitle,
    #[error("A folder of that name is there already")]
    FolderExists,
    #[error("A folder cannot go inside itself")]
    IntoItself,
    #[error("A folder needs a name")]
    NoFolderName,
}

/// What a put did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotePut {
    /// Taken: the page as now kept (its rev bumped).
    Taken(NotePage),
    /// Made on an old revision, changing what changed since: the page
    /// stays as it is, and the edit is kept as a new page next to it ("Title (conflict, Name, date)").
    Conflict(NotePage),
}

/// Who puts a page, and when.
#[derive(Debug, Clone, Copy)]
pub struct PutBy<'a> {
    pub reader: Reader<'a>,
    /// Their member key (hex) and name (for a conflict copy's title).
    pub key: &'a str,
    pub name: &'a str,
    /// Unix ms, and the date as shown.
    pub now: i64,
    pub date: &'a str,
}

/// A put of `page`, made from revision `base` (`based_on`: the page as
/// it was then, to merge with). `stored`: the page as kept (none: a new
/// page).
pub fn put(stored: Option<&NotePage>, mut page: NotePage, base: u64, based_on: Option<&NotePage>, by: PutBy) -> Result<NotePut, NoteError> {
    let (v, who, date) = (by.reader, by.name, by.date);
    if page.title.trim().is_empty() {
        return Err(NoteError::NoTitle);
    }
    page.updated_by = by.key.to_owned();
    page.updated_at = by.now;
    match stored {
        None => {
            // A new page is its author's.
            page.owner = match v {
                Reader::Gm => None,
                Reader::Player(me) => Some(me.to_owned()),
            };
            page.rev = 1;
            Ok(NotePut::Taken(page))
        }
        Some(s) => {
            if !s.writable_by(v) {
                return Err(NoteError::NotOwner);
            }
            // (Owner and id never change by a put, nor its place: a move
            // does that, so a draft saved late never undoes a drag.)
            page.owner = s.owner.clone();
            page.id = s.id;
            page.folder = s.folder.clone();
            page.order = s.order;
            if s.rev == base {
                page.rev = s.rev + 1;
                return Ok(NotePut::Taken(page));
            }
            // Made on an older revision: what both changed is kept when
            // they changed different lines (the title and share: the side
            // that changed it).
            let merged = based_on.filter(|b| b.id == s.id).and_then(|b| merge3(&b.body, &s.body, &page.body).map(|body| (b, body)));
            if let Some((b, body)) = merged {
                if page.title == b.title {
                    page.title = s.title.clone();
                }
                if page.share == b.share {
                    page.share = s.share.clone();
                }
                page.body = body;
                page.rev = s.rev + 1;
                Ok(NotePut::Taken(page))
            } else {
                let mut copy = page;
                copy.id = PageId::random();
                copy.title = format!("{} (conflict, {who}, {date})", s.title);
                copy.rev = 1;
                Ok(NotePut::Conflict(copy))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// A folder of Markdown files (Obsidian's vault form)
// ---------------------------------------------------------------------------

/// Where pictures go in an exported folder.
pub const ATTACHMENTS: &str = "attachments";

/// A name safe as a file or folder name on every system.
fn file_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '-' } else { c }).collect();
    let t = t.trim().trim_matches('.').to_owned();
    if t.is_empty() {
        "Untitled".into()
    } else {
        t
    }
}

/// The picture file's extension, from its first bytes.
fn picture_ext(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        "jpg"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "bin"
    }
}

/// `pages` as a folder of Markdown files (path, bytes): a page is
/// `<folder>/<title>.md`, its pictures files in `attachments/` linked by
/// relative path (`picture`: a picture's bytes by hash, none: left as it
/// is). Secret blocks stay `::: gm` fences; who reads a page goes in its
/// front matter when it is not only its owner.
pub fn export(pages: &[NotePage], mut picture: impl FnMut(&str) -> Option<Vec<u8>>) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut written: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for p in pages {
        // Links by title, as Obsidian reads them.
        let body = ids_to_titles(&p.body, pages, |_| true);
        let p = &NotePage { body, ..p.clone() };
        let folder: Vec<String> = p.folder.split('/').map(str::trim).filter(|s| !s.is_empty()).map(file_name).collect();
        let mut path = folder.iter().cloned().chain([format!("{}.md", file_name(&p.title))]).collect::<Vec<_>>().join("/");
        // (Two pages of one name in a folder: the second numbered.)
        let mut n = 1;
        while taken.contains(&path.to_lowercase()) {
            n += 1;
            path = folder.iter().cloned().chain([format!("{} ({n}).md", file_name(&p.title))]).collect::<Vec<_>>().join("/");
        }
        taken.insert(path.to_lowercase());
        let up = "../".repeat(folder.len());
        let mut body = String::new();
        let mut at = 0;
        for l in links(&p.body) {
            if let NoteLink::Picture { hash, alt, at: r } = l {
                body.push_str(&p.body[at..r.start]);
                let file = match written.get(&hash) {
                    Some(f) => Some(f.clone()),
                    None => picture(&hash).map(|bytes| {
                        let f = format!("{ATTACHMENTS}/{hash}.{}", picture_ext(&bytes));
                        out.push((f.clone(), bytes));
                        written.insert(hash.clone(), f.clone());
                        f
                    }),
                };
                match file {
                    Some(f) => body.push_str(&format!("![{alt}]({up}{f})")),
                    None => body.push_str(&p.body[r.clone()]),
                }
                at = r.end;
            }
        }
        body.push_str(&p.body[at..]);
        let front = match &p.share {
            NoteShare::Private => String::new(),
            NoteShare::Everyone => "---\nshare: everyone\n---\n".to_owned(),
            NoteShare::Members(m) => format!("---\nshare: [{}]\n---\n", m.join(", ")),
        };
        out.push((path, format!("{front}{body}").into_bytes()));
    }
    out
}

/// Pages from a folder of Markdown files (path, bytes), as
/// [`export`] writes them or Obsidian keeps them: the folder and title
/// from the path, the share from the front matter, pictures linked by
/// relative path or `![[name.png]]` stored through `store` (bytes to the
/// picture's hash; none: the link stays as it is). Owned by `owner`.
pub fn import(files: &[(String, Vec<u8>)], owner: Option<String>, mut store: impl FnMut(&[u8]) -> Option<String>) -> Vec<NotePage> {
    let norm = |p: &str| p.replace('\\', "/").trim_start_matches("./").to_owned();
    let by_path: std::collections::BTreeMap<String, &Vec<u8>> = files.iter().map(|(p, b)| (norm(p).to_lowercase(), b)).collect();
    let mut stored: std::collections::BTreeMap<String, Option<String>> = std::collections::BTreeMap::new();
    let mut out = Vec::new();
    for (path, bytes) in files {
        let path = norm(path);
        let Some(stem) = path.strip_suffix(".md").or_else(|| path.strip_suffix(".MD")) else { continue };
        // (Obsidian's own folder is not pages.)
        if path.split('/').any(|s| s.starts_with('.')) {
            continue;
        }
        let (folder, title) = match stem.rsplit_once('/') {
            Some((f, t)) => (f.to_owned(), t.to_owned()),
            None => (String::new(), stem.to_owned()),
        };
        let mut text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
        // Front matter: who reads it.
        let mut share = NoteShare::Private;
        if let Some(rest) = text.strip_prefix("---\n") {
            if let Some(end) = rest.find("\n---\n") {
                for line in rest[..end].lines() {
                    if let Some(v) = line.strip_prefix("share:") {
                        let v = v.trim();
                        share = if v.eq_ignore_ascii_case("everyone") {
                            NoteShare::Everyone
                        } else if let Some(list) = v.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
                            NoteShare::Members(list.split(',').map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect())
                        } else {
                            NoteShare::Private
                        };
                    }
                }
                text = rest[end + 5..].to_owned();
            }
        }
        // Pictures: a relative path from the page, or a name anywhere.
        let mut find = |target: &str| -> Option<String> {
            let target = target.trim().trim_start_matches('<').trim_end_matches('>').replace("%20", " ");
            let mut parts: Vec<&str> = if folder.is_empty() { Vec::new() } else { folder.split('/').collect() };
            for seg in target.split('/') {
                match seg {
                    ".." => {
                        parts.pop();
                    }
                    "." | "" => {}
                    s => parts.push(s),
                }
            }
            let full = parts.join("/").to_lowercase();
            let bytes = by_path.get(&full).or_else(|| {
                let name = target.rsplit('/').next().unwrap_or(&target).to_lowercase();
                by_path.iter().find(|(p, _)| p.rsplit('/').next() == Some(name.as_str())).map(|(_, b)| b)
            })?;
            let key = full;
            stored.entry(key).or_insert_with(|| store(bytes)).clone()
        };
        let mut body = String::new();
        let mut rest = text.as_str();
        while let Some(i) = rest.find("![") {
            body.push_str(&rest[..i]);
            let tail = &rest[i..];
            // ![alt](path) or ![[name.png]]
            let done = if let Some(inner) = tail.strip_prefix("![[").and_then(|t| t.find("]]").map(|e| &t[..e])) {
                let name = inner.split('|').next().unwrap_or(inner);
                find(name).map(|h| (format!("![{}](blob:{h})", name.rsplit('/').next().unwrap_or(name).rsplit_once('.').map_or(name, |x| x.0)), inner.len() + 5))
            } else if let (Some(close), true) = (tail.find("]("), tail.len() > 2) {
                let alt = &tail[2..close];
                tail[close + 2..].find(')').and_then(|e| {
                    let target = &tail[close + 2..close + 2 + e];
                    if target.starts_with("blob:") || target.contains("://") || alt.contains('\n') {
                        return None;
                    }
                    find(target).map(|h| (format!("![{alt}](blob:{h})"), close + 3 + e))
                })
            } else {
                None
            };
            match done {
                Some((md, len)) => {
                    body.push_str(&md);
                    rest = &tail[len..];
                }
                None => {
                    body.push_str("![");
                    rest = &tail[2..];
                }
            }
        }
        body.push_str(rest);
        out.push(NotePage { id: PageId::random(), folder, title, body, owner: owner.clone(), share, ..Default::default() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANNA: &str = "aa";
    const BOB: &str = "bb";

    fn gm_page(body: &str) -> NotePage {
        NotePage { body: body.into(), ..NotePage::new("Mama Z", None) }
    }

    #[test]
    fn who_reads_and_writes() {
        let mut p = gm_page("x");
        assert!(p.readable_by(Reader::Gm) && !p.readable_by(Reader::Player(ANNA)), "the GM's pages start private");
        p.share = NoteShare::Members(vec![ANNA.into()]);
        assert!(p.readable_by(Reader::Player(ANNA)) && !p.readable_by(Reader::Player(BOB)));
        assert!(p.writable_by(Reader::Gm) && !p.writable_by(Reader::Player(ANNA)));
        let mine = NotePage::new("Anna's diary", Some(ANNA.into()));
        assert!(mine.readable_by(Reader::Gm), "the GM can always read");
        assert!(!mine.writable_by(Reader::Gm), "but does not write a player's page");
        assert!(mine.writable_by(Reader::Player(ANNA)) && !mine.readable_by(Reader::Player(BOB)));
    }

    #[test]
    fn secret_blocks_never_reach_players() {
        let body = "Mama Z sells guns.\n::: gm\nShe works for Lone Star.\n:::\nAsk for the back room.\n```\n::: gm\ncode, not a block\n:::\n```\n::: gm\nunclosed";
        let mut p = gm_page(body);
        p.share = NoteShare::Everyone;
        let seen = view_for(&p, Reader::Player(BOB)).unwrap().body;
        assert_eq!(seen, "Mama Z sells guns.\nAsk for the back room.\n```\n::: gm\ncode, not a block\n:::\n```\n");
        assert!(!seen.contains("Lone Star") && !seen.contains("unclosed"));
        assert_eq!(view_for(&p, Reader::Gm).unwrap().body, body, "the GM sees all");
        // A player's own page has no secrets: ":::" is text there.
        let mine = NotePage { body: "::: gm\nmine\n:::\n".into(), ..NotePage::new("x", Some(ANNA.into())) };
        assert_eq!(view_for(&mine, Reader::Player(ANNA)).unwrap().body, mine.body);
    }

    #[test]
    fn the_secret_button_wraps_the_selection() {
        let (b, cursor) = wrap_gm("one two three", 4..7);
        assert_eq!(b, "one \n::: gm\ntwo\n:::\n three");
        assert_eq!(&b[..cursor], "one \n::: gm\ntwo");
        assert_eq!(strip_gm(&b), "one \n three");
        let (b, _) = wrap_gm("", 0..0);
        assert_eq!(b, "::: gm\n\n:::\n");
    }

    #[test]
    fn links_embeds_pictures_tags() {
        let body = "# Heading\nSee [[Mama Z]] and [[NPCs/Fixers/Rico|Rico]]; [[npc:Ghost]], [[item: Ares Predator V ]], [[rule:Full Defense|FD]], [[board:Docks]].\n![the docks](blob:ABCdef01) `[[not a link]] #notatag` #run-3 #Fixers, issue#4 ##x #2080 [[x #intag]]";
        let l = links(body);
        let short: Vec<String> = l
            .iter()
            .map(|l| match l {
                NoteLink::Page { target, label, .. } => format!("page {target} {label:?}"),
                NoteLink::Embed { kind, name, label, .. } => format!("{kind:?} {name} {label:?}"),
                NoteLink::Picture { hash, alt, .. } => format!("pic {hash} {alt}"),
            })
            .collect();
        assert_eq!(short, ["page Mama Z None", "page NPCs/Fixers/Rico Some(\"Rico\")", "Member Ghost None", "Item Ares Predator V None", "Rule Full Defense Some(\"FD\")", "Board Docks None", "pic abcdef01 the docks", "page x #intag None"]);
        assert_eq!(&body[l[0].at()], "[[Mama Z]]");
        assert_eq!(tags(body), ["run-3", "fixers"]);
    }

    #[test]
    fn resolve_and_backlinks() {
        let mut a = NotePage::new("Mama Z", None);
        a.folder = "NPCs/Fixers".into();
        let mut b = NotePage::new("Mama Z", None);
        b.folder = "Old".into();
        let mut c = NotePage::new("Run 3", None);
        c.folder = "NPCs/Fixers".into();
        c.body = "Met [[Mama Z]] at the docks; also [[Old/Mama Z|the old one]].".into();
        let pages = vec![a.clone(), b.clone(), c.clone()];
        assert_eq!(resolve(&pages, "mama z", "NPCs/Fixers").map(|p| p.id), Some(a.id), "the same folder first");
        assert_eq!(resolve(&pages, "Old/Mama Z", "").map(|p| p.id), Some(b.id), "a path");
        assert_eq!(backlinks(&pages, &a).iter().map(|p| p.id).collect::<Vec<_>>(), [c.id]);
        assert_eq!(backlinks(&pages, &b).len(), 1);
        assert!(backlinks(&pages, &c).is_empty());
    }

    #[test]
    fn pictures_follow_the_view() {
        let mut p = gm_page("![](blob:aa11)\n::: gm\n![](blob:bb22)\n:::\n");
        p.share = NoteShare::Everyone;
        assert_eq!(pictures_for(&p, Reader::Gm), ["aa11", "bb22"]);
        assert_eq!(pictures_for(&p, Reader::Player(ANNA)), ["aa11"], "a secret picture cannot be fetched");
        p.share = NoteShare::Private;
        assert!(pictures_for(&p, Reader::Player(ANNA)).is_empty());
    }

    fn anna(now: i64) -> PutBy<'static> {
        PutBy { reader: Reader::Player(ANNA), key: ANNA, name: "Anna", now, date: "12-19" }
    }

    fn gm(now: i64) -> PutBy<'static> {
        PutBy { reader: Reader::Gm, key: "gm", name: "GM", now, date: "12-19" }
    }

    #[test]
    fn a_folder_of_markdown_and_back() {
        let mut a = NotePage::new("Mama Z", None);
        a.folder = "NPCs/Fixers".into();
        a.body = "Sells guns. See [[Run 3]].\n::: gm\nWorks for Lone Star.\n:::\n![the docks](blob:aa11)\n".into();
        a.share = NoteShare::Everyone;
        let mut b = NotePage::new("Run 3", None);
        b.body = "Same map: ![](blob:aa11)".into();
        let png = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
        let files = export(&[a.clone(), b.clone()], |h| (h == "aa11").then(|| png.clone()));
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["attachments/aa11.png", "NPCs/Fixers/Mama Z.md", "Run 3.md"], "the picture once");
        let mama = String::from_utf8(files[1].1.clone()).unwrap();
        assert!(mama.starts_with("---\nshare: everyone\n---\n"));
        assert!(mama.contains("::: gm\nWorks for Lone Star.\n:::") && mama.contains("![the docks](../../attachments/aa11.png)"), "{mama}");
        // Back: the same pages, the picture stored again.
        let mut stored = Vec::new();
        let back = import(&files, None, |bytes| {
            stored.push(bytes.to_vec());
            Some("bb22".into())
        });
        assert_eq!(stored.len(), 1, "one picture, stored once");
        let m = back.iter().find(|p| p.title == "Mama Z").unwrap();
        assert_eq!((m.folder.as_str(), &m.share), ("NPCs/Fixers", &NoteShare::Everyone));
        assert_eq!(m.body, a.body.replace("aa11", "bb22"));
        assert_eq!(back.iter().find(|p| p.title == "Run 3").unwrap().body, "Same map: ![](blob:bb22)");
        // Obsidian's embeds and folders.
        let obs = vec![("Places/Docks.md".to_owned(), b"![[docks.png]] and [[Mama Z]]".to_vec()), ("Pics/docks.png".to_owned(), png.clone()), (".obsidian/app.md".to_owned(), b"x".to_vec())];
        let back = import(&obs, None, |_| Some("cc33".into()));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].body, "![docks](blob:cc33) and [[Mama Z]]");
    }

    #[test]
    fn puts_and_conflicts() {
        let new = put(None, NotePage::new("Diary", None), 0, None, anna(5)).unwrap();
        let NotePut::Taken(kept) = new else { panic!("taken") };
        assert_eq!((kept.owner.as_deref(), kept.rev, kept.updated_at), (Some(ANNA), 1, 5), "a new page is its author's");
        assert_eq!(put(Some(&kept), kept.clone(), 1, None, gm(6)), Err(NoteError::NotOwner), "the GM reads, does not write");
        let mut edit = kept.clone();
        edit.body = "first".into();
        edit.owner = None;
        let Ok(NotePut::Taken(v2)) = put(Some(&kept), edit, 1, None, anna(7)) else { panic!("taken") };
        assert_eq!((v2.rev, v2.owner.as_deref()), (2, Some(ANNA)), "the owner stays");
        // An offline edit made on revision 1: kept beside it, not lost.
        let mut late = kept.clone();
        late.body = "offline".into();
        let Ok(NotePut::Conflict(copy)) = put(Some(&v2), late, 1, Some(&kept), anna(8)) else { panic!("a conflict") };
        assert_eq!((copy.title.as_str(), copy.body.as_str()), ("Diary (conflict, Anna, 12-19)", "offline"));
        assert_ne!(copy.id, v2.id);
        assert_eq!(put(None, NotePage::new(" ", None), 0, None, gm(1)), Err(NoteError::NoTitle));
    }

    /// A vault of pages (title, folder) and no folder records yet.
    fn vault_of(list: &[(&str, &str)]) -> (BTreeMap<PageId, NotePage>, Vec<NoteFolder>) {
        let pages = list.iter().map(|(t, f)| NotePage { folder: (*f).into(), ..NotePage::new(*t, None) }).map(|p| (p.id, p)).collect();
        (pages, Vec::new())
    }

    fn id_of(pages: &BTreeMap<PageId, NotePage>, title: &str) -> PageId {
        pages.values().find(|p| p.title == title).unwrap().id
    }

    fn shown(pages: &BTreeMap<PageId, NotePage>, folders: &[NoteFolder]) -> Vec<String> {
        let list: Vec<NotePage> = pages.values().cloned().collect();
        tree(&list, folders)
            .into_iter()
            .map(|r| {
                let name = match r.item {
                    NoteItem::Folder(f) => format!("{}/", folder_name(&f)),
                    NoteItem::Page(id) => pages[&id].title.clone(),
                };
                format!("{}{name}", "  ".repeat(r.depth))
            })
            .collect()
    }

    #[test]
    fn a_free_order_of_pages_and_folders() {
        let (mut pages, mut folders) = vault_of(&[("Rico", "NPCs/Fixers"), ("Mama Z", "NPCs/Fixers"), ("Docks", "Places"), ("Plan", "")]);
        let mut v = Vault { pages: &mut pages, folders: &mut folders };
        // Folders from the pages, by name, before the top's pages.
        assert!(v.ensure_all());
        assert_eq!(shown(&pages, &folders), ["NPCs/", "  Fixers/", "    Mama Z", "    Rico", "Places/", "  Docks", "Plan"]);
        let mut v = Vault { pages: &mut pages, folders: &mut folders };
        // Plan above NPCs; Rico above Mama Z; Places into NPCs.
        let (plan, rico, mama) = (id_of(v.pages, "Plan"), id_of(v.pages, "Rico"), id_of(v.pages, "Mama Z"));
        v.move_item(&NoteItem::Page(plan), "", Some(&NoteItem::Folder("NPCs".into()))).unwrap();
        v.move_item(&NoteItem::Page(rico), "NPCs/Fixers", Some(&NoteItem::Page(mama))).unwrap();
        v.move_item(&NoteItem::Folder("Places".into()), "NPCs", None).unwrap();
        assert_eq!(shown(&pages, &folders), ["Plan", "NPCs/", "  Fixers/", "    Rico", "    Mama Z", "  Places/", "    Docks"]);
        assert_eq!(pages[&id_of(&pages, "Docks")].folder, "NPCs/Places", "a folder takes its pages along");
        let mut v = Vault { pages: &mut pages, folders: &mut folders };
        // Never into itself; empty folders kept; a new page goes last.
        assert_eq!(v.move_item(&NoteItem::Folder("NPCs".into()), "NPCs/Fixers", None), Err(NoteError::IntoItself));
        v.new_folder("Runs", None).unwrap();
        let mut run = NotePage { folder: "NPCs/Fixers".into(), ..NotePage::new("Johnson", None) };
        v.place_new(&mut run);
        v.pages.insert(run.id, run);
        assert_eq!(shown(&pages, &folders), ["Plan", "NPCs/", "  Fixers/", "    Rico", "    Mama Z", "    Johnson", "  Places/", "    Docks", "Runs/"]);
        // Many moves to one spot: the gap runs out, the folder is numbered again.
        let mut v = Vault { pages: &mut pages, folders: &mut folders };
        for _ in 0..40 {
            let (m, j) = (id_of(v.pages, "Mama Z"), id_of(v.pages, "Johnson"));
            v.move_item(&NoteItem::Page(j), "NPCs/Fixers", Some(&NoteItem::Page(m))).unwrap();
            v.move_item(&NoteItem::Page(m), "NPCs/Fixers", Some(&NoteItem::Page(j))).unwrap();
        }
        assert_eq!(shown(&pages, &folders)[2..6], ["  Fixers/", "    Rico", "    Mama Z", "    Johnson"]);
        // A folder deleted: what may go goes, the rest moves up.
        let mut v = Vault { pages: &mut pages, folders: &mut folders };
        let rico = id_of(v.pages, "Rico");
        let gone = v.delete_folder("NPCs/Fixers", |p| p.id != rico);
        assert_eq!(gone.len(), 2);
        assert_eq!(pages[&rico].folder, "NPCs");
        assert!(!folders.iter().any(|f| f.path.starts_with("NPCs/Fixers")));
    }

    #[test]
    fn players_see_only_folders_with_pages_they_read() {
        let mut pages = vec![NotePage { folder: "Secret/Plot".into(), ..NotePage::new("Twist", None) }, NotePage { folder: "Places/Docks".into(), share: NoteShare::Everyone, ..NotePage::new("Pier 4", None) }];
        let mut map: BTreeMap<PageId, NotePage> = pages.iter().map(|p| (p.id, p.clone())).collect();
        let mut folders = Vec::new();
        let mut v = Vault { pages: &mut map, folders: &mut folders };
        v.ensure_all();
        v.new_folder("Anna's", Some(ANNA)).unwrap();
        v.new_folder("Empty", None).unwrap();
        let names = |v: Vec<NoteFolder>| v.into_iter().map(|f| f.path).collect::<Vec<_>>();
        assert_eq!(names(folders_for(pages.iter(), &folders, Reader::Gm)).len(), 6);
        assert_eq!(names(folders_for(pages.iter(), &folders, Reader::Player(ANNA))), ["Places", "Places/Docks", "Anna's"]);
        assert_eq!(names(folders_for(pages.iter(), &folders, Reader::Player(BOB))), ["Places", "Places/Docks"]);
        // The last page Bob reads there is unshared: the folders go too.
        pages[1].share = NoteShare::Private;
        assert!(folders_for(pages.iter(), &folders, Reader::Player(BOB)).is_empty());
    }

    #[test]
    fn links_by_id_shown_by_title() {
        let (pages, _) = vault_of(&[("Mama Z", "NPCs"), ("Docks", "Places"), ("Mama Z", "Old")]);
        let list: Vec<NotePage> = pages.values().cloned().collect();
        let mama = list.iter().find(|p| p.folder == "NPCs").unwrap().id;
        let docks = id_of(&pages, "Docks");
        // Typed by title or path; kept by id; a name no page has stays.
        let typed = "Ask [[docks|the pier]], [[NPCs/Mama Z]], [[Zebra]], [[npc:Ghost]]. `[[Docks]]`";
        let kept = titles_to_ids(typed, &list, "", |_| None).unwrap();
        assert_eq!(kept, format!("Ask [[id:{docks}|the pier]], [[id:{mama}]], [[Zebra]], [[npc:Ghost]]. `[[Docks]]`"));
        assert_eq!(resolve(&list, &format!("id:{docks}"), "").map(|p| p.id), Some(docks));
        // A rename while writing: the old title still finds it.
        let mut renamed = list.clone();
        renamed.iter_mut().find(|p| p.id == docks).unwrap().title = "Pier 4".into();
        assert_eq!(titles_to_ids("[[Docks]]", &renamed, "", |t| (t == "Docks").then_some(docks)).unwrap(), format!("[[id:{docks}]]"));
        // Shown with today's titles; a title two pages share, as a path.
        assert_eq!(ids_to_titles(&kept, &renamed, |_| true), "Ask [[Pier 4|the pier]], [[NPCs/Mama Z]], [[Zebra]], [[npc:Ghost]]. `[[Docks]]`");
        assert_eq!(ids_to_titles(&kept, &renamed, |p| p.id != mama), format!("Ask [[Pier 4|the pier]], [[id:{mama}]], [[Zebra]], [[npc:Ghost]]. `[[Docks]]`"));
    }

    #[test]
    fn merges_what_both_changed() {
        let base = "# Plan\nMeet at the docks.\nBring cash.\nLeave by noon.\n";
        let theirs = "# Plan\nMeet at the pier.\nBring cash.\nLeave by noon.\n";
        let mine = "# Plan\nMeet at the docks.\nBring cash.\nLeave by noon.\nCall Rico.\n";
        assert_eq!(merge3(base, theirs, mine).unwrap(), "# Plan\nMeet at the pier.\nBring cash.\nLeave by noon.\nCall Rico.\n");
        // Both inserted at the start, and both made the same change: fine.
        assert_eq!(merge3("a\nb\n", "x\na\nb\n", "a\nB\n").unwrap(), "x\na\nB\n");
        assert_eq!(merge3("a\nb\nz\n", "a\nc\nz\n", "a\nc\nz\nq\n").unwrap(), "a\nc\nz\nq\n");
        // The same line changed two ways: a conflict.
        assert_eq!(merge3(base, theirs, &base.replace("docks", "station")), None);
        assert_eq!(merge3("a\n", "a\nx\n", "a\ny\n"), None, "two insertions at one place");
        // A line typed after a last line without its newline, while that line changed.
        assert_eq!(merge3("Ask Rico.", "Please ask Rico.", "Ask Rico.\nBring cash.").unwrap(), "Please ask Rico.\nBring cash.");
        // A put on an old revision merges; title and share come from the side that changed them.
        let v1 = NotePage { body: base.into(), rev: 1, ..NotePage::new("Plan", None) };
        let v2 = NotePage { body: theirs.into(), title: "The plan".into(), rev: 2, ..v1.clone() };
        let edit = NotePage { body: mine.into(), share: NoteShare::Everyone, ..v1.clone() };
        let Ok(NotePut::Taken(m)) = put(Some(&v2), edit, 1, Some(&v1), gm(9)) else { panic!("merged") };
        assert_eq!((m.title.as_str(), &m.share, m.rev), ("The plan", &NoteShare::Everyone, 3));
        assert!(m.body.contains("pier") && m.body.contains("Call Rico."));
    }
}
