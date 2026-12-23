//! The knowledge base on disk: SQLite, with FTS5 for full-text search.
//!
//! `entry` holds originals (never updated once written), `edit` the GM's
//! changes by entry key, and `fts` the text as shown, for search.

use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};

use super::{Edit, Entry, Kind, View};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("knowledge base: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("knowledge base: no entry {0}")]
    Missing(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// What an import changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Imported {
    /// Entries that were not there.
    pub added: usize,
    /// Entries whose book text was read again differently.
    pub refreshed: usize,
}

/// A search result.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub book: String,
    pub page: i32,
    /// A few words around the match ("…" where cut).
    pub snippet: String,
}

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS entry(
    key TEXT PRIMARY KEY,
    kind INTEGER NOT NULL,
    file TEXT NOT NULL,
    record TEXT NOT NULL,
    title TEXT NOT NULL,
    tags TEXT NOT NULL,
    book TEXT NOT NULL,
    page INTEGER NOT NULL,
    original TEXT
);
CREATE INDEX IF NOT EXISTS entry_source ON entry(book, page);
CREATE TABLE IF NOT EXISTS edit(
    key TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    tags TEXT NOT NULL,
    text TEXT NOT NULL
);
CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(key UNINDEXED, title, tags, body, tokenize = 'unicode61 remove_diacritics 2');
";

/// Tags are stored as one string, one tag per line.
fn join_tags(t: &[String]) -> String {
    t.join("\n")
}

fn split_tags(s: &str) -> Vec<String> {
    s.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

impl Store {
    /// Open (or create) the knowledge base at `path`.
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        Self::init(Connection::open(path)?)
    }

    /// A knowledge base in memory (tests, a pack being read).
    pub fn memory() -> Result<Store> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Store> {
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        db.execute_batch(SCHEMA)?;
        // The original an edit was made on (older bases: none).
        let has_base = db.prepare("SELECT base FROM edit LIMIT 0").is_ok();
        if !has_base {
            db.execute_batch("ALTER TABLE edit ADD COLUMN base TEXT")?;
        }
        Ok(Store { db })
    }

    /// The book reader ([`super::READER`]) that made the imported texts;
    /// 0: one before they were numbered.
    pub fn reader(&self) -> u32 {
        self.db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap_or(0)
    }

    /// The whole import was made by this build's reader.
    pub fn set_reader(&mut self) -> Result<()> {
        Ok(self.db.pragma_update(None, "user_version", super::READER)?)
    }

    /// The imported texts are an older reader's: reading the books again
    /// gives more and better ones.
    pub fn outdated(&self) -> bool {
        self.reader() < super::READER && self.db.query_row("SELECT 1 FROM entry WHERE original IS NOT NULL LIMIT 1", [], |_| Ok(())).optional().ok().flatten().is_some()
    }

    pub fn len(&self) -> usize {
        self.db.query_row("SELECT count(*) FROM entry", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether an entry exists.
    pub fn contains(&self, key: &str) -> bool {
        self.db.query_row("SELECT 1 FROM entry WHERE key = ?1", [key], |_| Ok(())).optional().ok().flatten().is_some()
    }

    /// Add an entry. An entry that is already there keeps its original:
    /// returns false and changes nothing.
    pub fn add(&mut self, e: &Entry) -> Result<bool> {
        let tx = self.db.transaction()?;
        let added = Self::add_in(&tx, e)?;
        tx.commit()?;
        Ok(added)
    }

    /// Add many entries at once (an import); returns how many were new.
    pub fn add_all(&mut self, es: &[Entry]) -> Result<usize> {
        let tx = self.db.transaction()?;
        let mut n = 0;
        for e in es {
            n += usize::from(Self::add_in(&tx, e)?);
        }
        tx.commit()?;
        Ok(n)
    }

    /// An import: add new entries, and give entries imported before the
    /// original read now when it differs (the reader got better). The
    /// GM's edit on top stays as it is; [`Store::book_changed`] tells
    /// that the book text under it changed. Entries the GM wrote are not
    /// touched.
    pub fn import(&mut self, es: &[Entry]) -> Result<Imported> {
        let tx = self.db.transaction()?;
        let mut out = Imported::default();
        for e in es {
            if Self::add_in(&tx, e)? {
                out.added += 1;
                continue;
            }
            let Some(text) = &e.original else { continue };
            let old: Option<Option<String>> = tx.query_row("SELECT original FROM entry WHERE key = ?1", [&e.key], |r| r.get(0)).optional()?;
            let Some(Some(old)) = old else { continue };
            if old == *text {
                continue;
            }
            // An edit made before bases were kept was made on the old text.
            tx.execute("UPDATE edit SET base = ?2 WHERE key = ?1 AND base IS NULL", params![e.key, old])?;
            tx.execute("UPDATE entry SET original = ?2, title = ?3, book = ?4, page = ?5 WHERE key = ?1", params![e.key, text, e.title, e.book, e.page])?;
            Self::reindex(&tx, &e.key)?;
            out.refreshed += 1;
        }
        tx.commit()?;
        Ok(out)
    }

    /// Whether the book text of `key` changed since the GM edited it (a
    /// later import read it differently).
    pub fn book_changed(&self, key: &str) -> bool {
        self.db
            .query_row("SELECT 1 FROM edit d JOIN entry e ON e.key = d.key WHERE d.key = ?1 AND d.base IS NOT NULL AND e.original IS NOT NULL AND d.base <> e.original", [key], |_| Ok(()))
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// The book text `key`'s edit was made on, when it has changed since.
    pub fn edit_base(&self, key: &str) -> Option<String> {
        if !self.book_changed(key) {
            return None;
        }
        self.db.query_row("SELECT base FROM edit WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    fn add_in(tx: &Connection, e: &Entry) -> Result<bool> {
        let n = tx.execute(
            "INSERT OR IGNORE INTO entry(key, kind, file, record, title, tags, book, page, original) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![e.key, e.kind.code(), e.file, e.record, e.title, join_tags(&e.tags), e.book, e.page, e.original],
        )?;
        if n > 0 {
            Self::reindex(tx, &e.key)?;
        }
        Ok(n > 0)
    }

    /// Remove an imported original so it can be imported again. The GM's
    /// edit, if any, stays and applies to the new import.
    pub fn forget_original(&mut self, key: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM entry WHERE key = ?1 AND original IS NOT NULL", [key])?;
        Self::reindex(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    /// Remove an entry and its edit.
    pub fn delete(&mut self, key: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM entry WHERE key = ?1", [key])?;
        tx.execute("DELETE FROM edit WHERE key = ?1", [key])?;
        Self::reindex(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    /// Set the GM's edit of an entry.
    pub fn set_edit(&mut self, key: &str, edit: &Edit) -> Result<()> {
        if !self.contains(key) {
            return Err(StoreError::Missing(key.to_owned()));
        }
        let tx = self.db.transaction()?;
        // Made on the book text as it is now.
        tx.execute("INSERT OR REPLACE INTO edit(key, title, tags, text, base) VALUES (?1, ?2, ?3, ?4, (SELECT original FROM entry WHERE key = ?1))", params![key, edit.title, join_tags(&edit.tags), edit.text])?;
        Self::reindex(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    /// Take the GM's edit back: the original shows again.
    pub fn revert(&mut self, key: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM edit WHERE key = ?1", [key])?;
        Self::reindex(&tx, key)?;
        tx.commit()?;
        Ok(())
    }

    /// A new entry written by the GM: no original, the text is its edit.
    pub fn write(&mut self, mut e: Entry, edit: &Edit) -> Result<()> {
        e.original = None;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO entry(key, kind, file, record, title, tags, book, page, original) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
            params![e.key, e.kind.code(), e.file, e.record, e.title, join_tags(&e.tags), e.book, e.page],
        )?;
        tx.execute("INSERT OR REPLACE INTO edit(key, title, tags, text) VALUES (?1, ?2, ?3, ?4)", params![e.key, edit.title, join_tags(&edit.tags), edit.text])?;
        Self::reindex(&tx, &e.key)?;
        tx.commit()?;
        Ok(())
    }

    /// Change the book and page of an entry the GM wrote.
    pub fn set_source(&mut self, key: &str, book: &str, page: i32) -> Result<()> {
        self.db.execute("UPDATE entry SET book = ?2, page = ?3 WHERE key = ?1 AND original IS NULL", params![key, book, page])?;
        Ok(())
    }

    /// Rebuild the search row of one entry.
    fn reindex(tx: &Connection, key: &str) -> Result<()> {
        tx.execute("DELETE FROM fts WHERE key = ?1", [key])?;
        tx.execute(
            "INSERT INTO fts(key, title, tags, body)
             SELECT e.key, coalesce(d.title, e.title), coalesce(d.tags, e.tags), coalesce(d.text, e.original, '')
             FROM entry e LEFT JOIN edit d ON d.key = e.key WHERE e.key = ?1",
            [key],
        )?;
        Ok(())
    }

    fn view_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<View> {
        let entry = Entry {
            key: r.get(0)?,
            kind: Kind::from_code(r.get(1)?),
            file: r.get(2)?,
            record: r.get(3)?,
            title: r.get(4)?,
            tags: split_tags(&r.get::<_, String>(5)?),
            book: r.get(6)?,
            page: r.get(7)?,
            original: r.get(8)?,
        };
        let edit = match r.get::<_, Option<String>>(9)? {
            Some(title) => Some(Edit { title, tags: split_tags(&r.get::<_, String>(10)?), text: r.get(11)? }),
            None => None,
        };
        Ok(View { entry, edit })
    }

    const VIEW: &'static str = "SELECT e.key, e.kind, e.file, e.record, e.title, e.tags, e.book, e.page, e.original, d.title, d.tags, d.text FROM entry e LEFT JOIN edit d ON d.key = e.key";

    pub fn get(&self, key: &str) -> Option<View> {
        self.db.query_row(&format!("{} WHERE e.key = ?1", Self::VIEW), [key], Self::view_row).optional().ok().flatten()
    }

    /// The entry of a book link: the data record's entry when known, else
    /// an entry on that book page with that name (a saved item whose data
    /// id is not at hand), else the only entry on that page.
    pub fn find(&self, file: &str, record: &str, name: &str, book: &str, page: i32) -> Option<View> {
        if !record.is_empty() {
            if let Some(v) = self.get(&super::record_key(file, record)) {
                return Some(v);
            }
            // A saved item's record id, its data file not known.
            if file.is_empty() {
                if let Some(v) = self.query(&format!("{} WHERE e.record = ?1 COLLATE NOCASE LIMIT 1", Self::VIEW), [record]).pop() {
                    return Some(v);
                }
            }
        }
        let on_page: Vec<View> = self.query(&format!("{} WHERE e.book = ?1 AND e.page = ?2", Self::VIEW), params![book, page]);
        let name = name.trim();
        if !name.is_empty() {
            if let Some(v) = on_page.iter().find(|v| v.entry.title.eq_ignore_ascii_case(name) || v.title().eq_ignore_ascii_case(name)) {
                return Some(v.clone());
            }
            return None;
        }
        let mut rules = on_page.into_iter().filter(|v| v.entry.kind == Kind::Rule);
        match (rules.next(), rules.next()) {
            (Some(v), None) => Some(v),
            _ => None,
        }
    }

    /// The entry of another record of `file` that `name` is a variant of
    /// ("Fishing Pole (Good)": "Fishing Pole", or "Fishing Pole (Cheap)"
    /// when only that one has an entry), for a record with none of its
    /// own. The base itself first, then the first sibling by title.
    pub fn related(&self, file: &str, name: &str) -> Option<View> {
        let base = super::variant_base(name)?;
        // (A saved item's data file may not be known: any file then.)
        let sql = format!("{} WHERE (?1 = '' OR e.file = ?1) AND e.title LIKE ?2 ORDER BY length(e.title), e.title", Self::VIEW);
        let like = format!("{}%", base.replace(['%', '_'], ""));
        self.query(&sql, params![file, like])
            .into_iter()
            .filter(|v| !v.entry.title.eq_ignore_ascii_case(name.trim()) && super::variant_base(&v.entry.title).as_deref().unwrap_or(&v.entry.title.to_lowercase()) == base)
            .min_by_key(|v| usize::from(!v.entry.title.eq_ignore_ascii_case(&base)))
    }

    fn query(&self, sql: &str, p: impl rusqlite::Params) -> Vec<View> {
        let Ok(mut st) = self.db.prepare(sql) else { return Vec::new() };
        st.query_map(p, Self::view_row).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }

    /// Every entry, in key order.
    pub fn all(&self) -> Vec<View> {
        self.query(&format!("{} ORDER BY e.key", Self::VIEW), [])
    }

    /// Full-text search: every word must match (as a word prefix). Best
    /// first; titles count most.
    pub fn search(&self, text: &str, limit: usize) -> Vec<Hit> {
        let Some(q) = fts_query(text) else { return Vec::new() };
        let sql = "SELECT f.key, e.kind, f.title, e.book, e.page, snippet(fts, 3, '', '', '…', 14)
                   FROM fts f JOIN entry e ON e.key = f.key
                   WHERE fts MATCH ?1 ORDER BY bm25(fts, 0.0, 10.0, 4.0, 1.0) LIMIT ?2";
        let Ok(mut st) = self.db.prepare(sql) else { return Vec::new() };
        st.query_map(params![q, limit as i64], |r| {
            Ok(Hit { key: r.get(0)?, kind: Kind::from_code(r.get(1)?), title: r.get(2)?, book: r.get(3)?, page: r.get(4)?, snippet: r.get::<_, String>(5)?.split_whitespace().collect::<Vec<_>>().join(" ") })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Replace everything with `views` (a pack received from the GM).
    pub fn replace_all(&mut self, views: &[View]) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute_batch("DELETE FROM entry; DELETE FROM edit; DELETE FROM fts;")?;
        for v in views {
            let e = &v.entry;
            tx.execute(
                "INSERT OR REPLACE INTO entry(key, kind, file, record, title, tags, book, page, original) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![e.key, e.kind.code(), e.file, e.record, e.title, join_tags(&e.tags), e.book, e.page, e.original],
            )?;
            if let Some(d) = &v.edit {
                tx.execute("INSERT OR REPLACE INTO edit(key, title, tags, text) VALUES (?1, ?2, ?3, ?4)", params![e.key, d.title, join_tags(&d.tags), d.text])?;
            }
            Self::reindex(&tx, &e.key)?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// The user's search as an FTS5 query: each word a quoted prefix, all
/// required. `None` when nothing is left to search for.
fn fts_query(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"*", w.to_lowercase()))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::{diff, item_key, rule_key, Change};
    use crate::sources::SourceRef;

    // Invented text only: no book text in tests.
    fn widget() -> Entry {
        Entry::item("gear.xml", "AAA-1", "Glowing Widget", &SourceRef { book: "XB".into(), page: 12 }, "A widget that glows in the dark. It hums when shaken.".into())
    }

    #[test]
    fn originals_never_change() {
        let mut s = Store::memory().unwrap();
        assert!(s.add(&widget()).unwrap());
        let mut again = widget();
        again.original = Some("Something else.".into());
        assert!(!s.add(&again).unwrap(), "a second import does not replace the original");
        assert_eq!(s.get(&item_key("gear.xml", "aaa-1")).unwrap().text(), widget().original.unwrap());
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn an_older_readers_texts_are_read_again() {
        let mut s = Store::memory().unwrap();
        assert!(!s.outdated(), "nothing imported");
        s.import(&[widget()]).unwrap();
        assert!(s.outdated());
        s.set_reader().unwrap();
        assert!(!s.outdated());
    }

    #[test]
    fn an_import_refreshes_originals_under_edits() {
        let mut s = Store::memory().unwrap();
        let key = widget().key;
        assert_eq!(s.import(&[widget()]).unwrap(), Imported { added: 1, refreshed: 0 });
        assert_eq!(s.import(&[widget()]).unwrap(), Imported::default(), "the same text: nothing to do");
        let edit = Edit { title: "Glowing Widget".into(), tags: vec![], text: "A house widget.".into() };
        s.set_edit(&key, &edit).unwrap();
        assert!(!s.book_changed(&key));
        let mut better = widget();
        better.original = Some("A widget that glows in the dark. It hums when shaken, and sings.".into());
        assert_eq!(s.import(&[better.clone()]).unwrap(), Imported { added: 0, refreshed: 1 });
        let v = s.get(&key).unwrap();
        assert_eq!(v.entry.original, better.original, "the book text is the new reading");
        assert_eq!(v.text(), "A house widget.", "the GM's edit stays on top");
        assert!(s.book_changed(&key), "and is marked: the book text under it changed");
        assert_eq!(s.edit_base(&key).as_deref(), widget().original.as_deref());
        assert_eq!(s.search("sings", 5).len(), 0, "search finds what is shown (the edit)");
        s.set_edit(&key, &edit).unwrap();
        assert!(!s.book_changed(&key), "editing again takes the new text as its base");
        // A written entry is the GM's own: an import leaves it alone.
        let written = Entry { key: rule_key("w1"), kind: Kind::Rule, file: String::new(), record: String::new(), title: "Hop".into(), tags: vec![], book: String::new(), page: 0, original: None };
        s.write(written.clone(), &Edit { title: "Hop".into(), tags: vec![], text: "Hop twice.".into() }).unwrap();
        let mut over = written;
        over.original = Some("Something imported.".into());
        assert_eq!(s.import(&[over]).unwrap(), Imported::default());
        assert_eq!(s.get(&rule_key("w1")).unwrap().text(), "Hop twice.");
    }

    #[test]
    fn variants_find_their_family() {
        let mut s = Store::memory().unwrap();
        let src = SourceRef { book: "XB".into(), page: 5 };
        s.add(&Entry::item("gear.xml", "p1", "Wobble Pole (Cheap)", &src, "A cheap invented pole.".into())).unwrap();
        s.add(&Entry::item("gear.xml", "p2", "Wobble Pole", &src, "The invented pole.".into())).unwrap();
        s.add(&Entry::item("gear.xml", "p3", "Wobble Pole Holder", &src, "Holds it.".into())).unwrap();
        assert_eq!(s.related("gear.xml", "Wobble Pole (Good)").unwrap().entry.title, "Wobble Pole", "the base first");
        assert_eq!(s.related("", "Wobble Pole, Folding, Blue").unwrap().entry.title, "Wobble Pole", "any file");
        assert!(s.related("gear.xml", "Wobble Pole").is_none(), "no variant");
        assert!(s.related("weapons.xml", "Wobble Pole (Good)").is_none(), "another file");
        s.delete(&item_key("gear.xml", "p2")).unwrap();
        assert_eq!(s.related("gear.xml", "Wobble Pole (Good)").unwrap().entry.title, "Wobble Pole (Cheap)", "else a sibling");
        assert_eq!(crate::knowledge::variant_base("Qi Focus, Individualized, Partial").as_deref(), Some("qi focus"));
    }

    #[test]
    fn edits_layer_and_revert() {
        let mut s = Store::memory().unwrap();
        s.add(&widget()).unwrap();
        let key = widget().key;
        let edit = Edit { title: "Glowing Widget".into(), tags: vec!["house rule".into()], text: "A widget that glows blue in the dark. It hums when shaken.".into() };
        s.set_edit(&key, &edit).unwrap();
        let v = s.get(&key).unwrap();
        assert!(v.changed());
        assert_eq!(v.text(), edit.text);
        assert_eq!(v.entry.original.as_deref(), widget().original.as_deref(), "the original is kept");
        let changes = diff(v.entry.original.as_deref().unwrap(), v.text());
        assert!(changes.contains(&Change::Added("blue ".into())));
        assert_eq!(s.search("blue", 5).len(), 1, "search finds the edited text");
        assert!(s.search("blue house", 5).len() == 1, "and its tags");
        s.revert(&key).unwrap();
        let v = s.get(&key).unwrap();
        assert!(!v.changed());
        assert!(s.search("blue", 5).is_empty());
        assert!(s.set_edit("item/gear.xml/none", &edit).is_err());
    }

    #[test]
    fn written_rules_and_lookup() {
        let mut s = Store::memory().unwrap();
        s.add(&widget()).unwrap();
        let key = rule_key("r1");
        let rule = Entry { key: key.clone(), kind: Kind::Rule, file: String::new(), record: String::new(), title: "Sparkle Checks".into(), tags: vec!["magic".into()], book: "XB".into(), page: 40, original: None };
        let edit = Edit { title: "Sparkle Checks".into(), tags: vec!["magic".into()], text: "Roll two dice per sparkle.".into() };
        s.write(rule, &edit).unwrap();
        let v = s.get(&key).unwrap();
        assert!(v.written() && !v.changed());
        assert_eq!(v.text(), "Roll two dice per sparkle.");
        // Lookups: by record id, by name on the page, the only rule on a page.
        assert_eq!(s.find("gear.xml", "aaa-1", "", "", 0).unwrap().entry.title, "Glowing Widget");
        assert_eq!(s.find("", "AAA-1", "", "", 0).unwrap().entry.title, "Glowing Widget", "a saved item's record id");
        assert_eq!(s.find("gear.xml", "", "glowing widget", "XB", 12).unwrap().entry.title, "Glowing Widget");
        assert!(s.find("gear.xml", "", "Other", "XB", 12).is_none());
        assert_eq!(s.find("", "", "", "XB", 40).unwrap().entry.key, key);
        // Search: prefixes, every word, titles first.
        let hits = s.search("spark", 5);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].kind, Kind::Rule);
        assert!(s.search("widget dice", 5).is_empty());
        assert_eq!(s.search("\"(*", 5), Vec::new(), "odd input is no error");
        // Packs: everything, edits included, into another store.
        let mut other = Store::memory().unwrap();
        other.replace_all(&s.all()).unwrap();
        assert_eq!(other.all(), s.all());
        assert_eq!(other.search("sparkle", 5).len(), 1);
        s.delete(&key).unwrap();
        assert!(s.get(&key).is_none() && s.search("sparkle", 5).is_empty());
    }

    #[test]
    fn reimport_keeps_edits() {
        let mut s = Store::memory().unwrap();
        s.add(&widget()).unwrap();
        let key = widget().key;
        s.set_edit(&key, &Edit { title: "W".into(), tags: vec![], text: "Mine.".into() }).unwrap();
        s.forget_original(&key).unwrap();
        assert!(s.get(&key).is_none());
        s.add(&widget()).unwrap();
        assert_eq!(s.get(&key).unwrap().text(), "Mine.");
    }

    #[test]
    fn on_disk() {
        let dir = std::env::temp_dir().join(format!("chummer-kb-{}", std::process::id()));
        let path = dir.join("kb.sqlite");
        {
            let mut s = Store::open(&path).unwrap();
            s.add(&widget()).unwrap();
        }
        assert_eq!(Store::open(&path).unwrap().search("hums", 3).len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
