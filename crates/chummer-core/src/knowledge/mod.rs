//! The knowledge base: the text of item and rule entries, so a player can
//! read what a piece of gear or a rule does without opening the book.
//!
//! The text comes from the GM's own sourcebook PDFs ([`pdf`], [`import`])
//! or is written by the GM. It is private: it lives on the GM's computer
//! and on the campaign's server, and goes only to the campaign's members.
//! It is never part of the program, its data or its tests.
//!
//! An [`Entry`] holds the original text, stored once and never changed. A
//! GM's change is an [`Edit`] kept apart from it, so the app can show the
//! original next to the edit ([`diff`]) and take the edit back.

pub mod concepts;
pub mod pack;
pub mod pdf;

#[cfg(feature = "knowledge")]
pub mod import;

#[cfg(feature = "knowledge")]
pub mod books;

#[cfg(feature = "knowledge")]
pub mod pdfium;
/// (Needs its characters.)
#[cfg(feature = "knowledge")]
pub mod cutout;

#[cfg(feature = "knowledge")]
mod store;
#[cfg(feature = "knowledge")]
pub use store::{Hit, Imported, Store, StoreError};

use serde::{Deserialize, Serialize};

use crate::sources::SourceRef;

/// Where the user's own knowledge base is kept.
pub fn default_path() -> Option<std::path::PathBuf> {
    crate::paths::data_root().map(|d| d.join("knowledge.sqlite"))
}

/// What an entry describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A data record (a weapon, a spell, a quality ...).
    Item,
    /// A rule (a game mechanic with a name of its own).
    Rule,
}

#[cfg_attr(not(feature = "knowledge"), allow(dead_code))]
impl Kind {
    fn code(self) -> i64 {
        match self {
            Kind::Item => 0,
            Kind::Rule => 1,
        }
    }

    fn from_code(c: i64) -> Kind {
        if c == 1 { Kind::Rule } else { Kind::Item }
    }
}

/// One entry. `original` is the imported text; `None` when the GM wrote
/// the entry (its text is then in its [`Edit`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Stable key: [`item_key`] or [`rule_key`]. GM edits refer to it.
    pub key: String,
    pub kind: Kind,
    /// Items: the data file (`weapons.xml`) and the record's id.
    pub file: String,
    pub record: String,
    pub title: String,
    pub tags: Vec<String>,
    /// Book code and printed page ("" and 0 when none).
    pub book: String,
    pub page: i32,
    pub original: Option<String>,
}

impl Entry {
    /// An imported item entry.
    pub fn item(file: &str, record: &str, title: &str, source: &SourceRef, text: String) -> Entry {
        Entry {
            key: item_key(file, record),
            kind: Kind::Item,
            file: file.to_owned(),
            record: record.to_owned(),
            title: title.to_owned(),
            tags: Vec::new(),
            book: source.book.clone(),
            page: source.page,
            original: Some(text),
        }
    }

    /// An imported entry of a data record: an item, or a rule from the
    /// game data's lists of rules and actions.
    pub fn of_record(kind: Kind, file: &str, record: &str, title: &str, source: &SourceRef, text: String) -> Entry {
        Entry { key: record_key(file, record), kind, ..Entry::item(file, record, title, source, text) }
    }

    pub fn source(&self) -> Option<SourceRef> {
        SourceRef::new(&self.book, &self.page.to_string())
    }
}

/// A GM's change to an entry: what it shows instead of the original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub title: String,
    pub tags: Vec<String>,
    pub text: String,
}

/// An entry as shown: the original and the GM's edit, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub entry: Entry,
    pub edit: Option<Edit>,
}

impl View {
    pub fn title(&self) -> &str {
        self.edit.as_ref().map_or(&self.entry.title, |e| &e.title)
    }

    pub fn tags(&self) -> &[String] {
        self.edit.as_ref().map_or(&self.entry.tags, |e| &e.tags)
    }

    pub fn text(&self) -> &str {
        match &self.edit {
            Some(e) => &e.text,
            None => self.entry.original.as_deref().unwrap_or_default(),
        }
    }

    /// The GM changed an imported entry (there is an original to compare).
    pub fn changed(&self) -> bool {
        self.edit.is_some() && self.entry.original.is_some()
    }

    /// The GM wrote the entry (no imported text).
    pub fn written(&self) -> bool {
        self.entry.original.is_none()
    }
}

/// The key of an item entry.
pub fn item_key(file: &str, record: &str) -> String {
    format!("item/{file}/{}", record.trim().to_lowercase())
}

/// The name a variant record shares with its family, lower case: the
/// name without what is in brackets and after the first comma ("Fishing
/// Pole (Good)", "Qi Focus, Individualized, Partial"). `None` when the
/// name is no variant.
pub fn variant_base(name: &str) -> Option<String> {
    let mut out = String::new();
    let mut depth = 0;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            c if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let base = out.split(',').next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    (!base.is_empty() && base != name.trim().to_lowercase()).then_some(base)
}

/// The key of a data record's entry: a rule's for the lists of rules and
/// actions (`references.xml`, `actions.xml`), else an item's.
pub fn record_key(file: &str, record: &str) -> String {
    if RULE_FILES.contains(&file) {
        rule_key(&format!("{file}/{}", record.trim().to_lowercase()))
    } else {
        item_key(file, record)
    }
}

/// The number of this build's book reader: raised when it finds more
/// entries or reads them better, so the app reads the books again.
pub const READER: u32 = 1;

/// The data files whose records are rules.
pub const RULE_FILES: &[&str] = &["references.xml", "actions.xml"];

/// The key of a rule entry (a fresh one per rule).
pub fn rule_key(id: &str) -> String {
    format!("rule/{id}")
}

/// A new random id for a rule entry.
pub fn new_rule_id() -> String {
    let mut b = [0u8; 8];
    // Time and a counter are enough: ids only need to differ per GM.
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let h = blake3::hash(format!("{t}-{n}-{}", std::process::id()).as_bytes());
    b.copy_from_slice(&h.as_bytes()[..8]);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Tags as typed ("matrix, noise") to a list.
pub fn parse_tags(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in s.split([',', ';']).map(str::trim).filter(|t| !t.is_empty()) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_owned());
        }
    }
    out
}

/// One piece of a word diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Same(String),
    Removed(String),
    Added(String),
}

/// The changes from `old` to `new`, word by word (whitespace kept with the
/// word before it). Adjacent pieces of the same kind are merged.
pub fn diff(old: &str, new: &str) -> Vec<Change> {
    let a = words(old);
    let b = words(new);
    // Common prefix and suffix first: edits are usually small.
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..].iter().rev().zip(b[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (am, bm) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let mut out: Vec<Change> = Vec::new();
    let push = |out: &mut Vec<Change>, c: Change| {
        match (out.last_mut(), &c) {
            (Some(Change::Same(s)), Change::Same(t)) | (Some(Change::Removed(s)), Change::Removed(t)) | (Some(Change::Added(s)), Change::Added(t)) => s.push_str(t),
            _ => out.push(c),
        }
    };
    for w in &a[..pre] {
        push(&mut out, Change::Same((*w).to_owned()));
    }
    // Longest common subsequence over the middle. Too large: all removed,
    // then all added.
    let (n, m) = (am.len(), bm.len());
    if n * m > 4_000_000 {
        for w in am {
            push(&mut out, Change::Removed((*w).to_owned()));
        }
        for w in bm {
            push(&mut out, Change::Added((*w).to_owned()));
        }
    } else {
        let mut t = vec![0u32; (n + 1) * (m + 1)];
        let at = |i: usize, j: usize| i * (m + 1) + j;
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[at(i, j)] = if am[i] == bm[j] { t[at(i + 1, j + 1)] + 1 } else { t[at(i + 1, j)].max(t[at(i, j + 1)]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n || j < m {
            if i < n && j < m && am[i] == bm[j] {
                push(&mut out, Change::Same(am[i].to_owned()));
                i += 1;
                j += 1;
            } else if i < n && (j == m || t[at(i + 1, j)] >= t[at(i, j + 1)]) {
                push(&mut out, Change::Removed(am[i].to_owned()));
                i += 1;
            } else {
                push(&mut out, Change::Added(bm[j].to_owned()));
                j += 1;
            }
        }
    }
    for w in &a[a.len() - suf..] {
        push(&mut out, Change::Same((*w).to_owned()));
    }
    out
}

/// Words with their trailing whitespace.
fn words(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            in_space = true;
        } else if in_space {
            out.push(&s[start..i]);
            start = i;
            in_space = false;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_marks_words() {
        let d = diff("The widget hums softly.\nIt glows.", "The widget hums loudly.\nIt glows blue.");
        assert_eq!(
            d,
            vec![
                Change::Same("The widget hums ".into()),
                Change::Removed("softly.\n".into()),
                Change::Added("loudly.\n".into()),
                Change::Same("It ".into()),
                Change::Removed("glows.".into()),
                Change::Added("glows blue.".into()),
            ]
        );
        assert_eq!(diff("same", "same"), vec![Change::Same("same".into())]);
        assert_eq!(diff("", "new text"), vec![Change::Added("new text".into())]);
    }

    #[test]
    fn keys_and_tags() {
        assert_eq!(item_key("gear.xml", " ABC-1 "), "item/gear.xml/abc-1");
        assert_eq!(parse_tags("matrix, Noise; noise,, "), vec!["matrix".to_string(), "Noise".into()]);
        assert_ne!(new_rule_id(), new_rule_id());
    }
}
