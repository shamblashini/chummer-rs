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
//! The server keeps the full pages and sends each member their view; a
//! put on an old revision is kept as a conflict copy, never lost
//! ([`put`]).

use std::collections::BTreeSet;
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

/// The page a link's target names: its path ("NPCs/Mama Z") or, failing
/// that, its title, case ignored. Several of the same title: the one
/// whose folder is the linking page's, else the first.
pub fn resolve<'a>(pages: &'a [NotePage], target: &str, from_folder: &str) -> Option<&'a NotePage> {
    let t = target.trim().trim_end_matches(".md");
    let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
    if let Some(p) = pages.iter().find(|p| same(&p.path(), t)) {
        return Some(p);
    }
    let named: Vec<&NotePage> = pages.iter().filter(|p| same(&p.title, t)).collect();
    named.iter().find(|p| same(&p.folder, from_folder)).or_else(|| named.first()).copied()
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
}

/// What a put did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotePut {
    /// Taken: the page as now kept (its rev bumped).
    Taken(NotePage),
    /// Made on an old revision: the page stays as it is, and the edit is
    /// kept as a new page next to it ("Title (conflict, Name, date)").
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

/// A put of `page`, made from revision `base`. `stored`: the page as
/// kept (none: a new page).
pub fn put(stored: Option<&NotePage>, mut page: NotePage, base: u64, by: PutBy) -> Result<NotePut, NoteError> {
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
            // (Owner and id never change by a put.)
            page.owner = s.owner.clone();
            page.id = s.id;
            if s.rev == base {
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
        let new = put(None, NotePage::new("Diary", None), 0, anna(5)).unwrap();
        let NotePut::Taken(kept) = new else { panic!("taken") };
        assert_eq!((kept.owner.as_deref(), kept.rev, kept.updated_at), (Some(ANNA), 1, 5), "a new page is its author's");
        assert_eq!(put(Some(&kept), kept.clone(), 1, gm(6)), Err(NoteError::NotOwner), "the GM reads, does not write");
        let mut edit = kept.clone();
        edit.body = "first".into();
        edit.owner = None;
        let Ok(NotePut::Taken(v2)) = put(Some(&kept), edit, 1, anna(7)) else { panic!("taken") };
        assert_eq!((v2.rev, v2.owner.as_deref()), (2, Some(ANNA)), "the owner stays");
        // An offline edit made on revision 1: kept beside it, not lost.
        let mut late = kept.clone();
        late.body = "offline".into();
        let Ok(NotePut::Conflict(copy)) = put(Some(&v2), late, 1, anna(8)) else { panic!("a conflict") };
        assert_eq!((copy.title.as_str(), copy.body.as_str()), ("Diary (conflict, Anna, 12-19)", "offline"));
        assert_ne!(copy.id, v2.id);
        assert_eq!(put(None, NotePage::new(" ", None), 0, gm(1)), Err(NoteError::NoTitle));
    }
}
