//! The books index: the text of every page of the user's PDFs (linked
//! sourcebooks and search-only PDFs), for full-text search. SQLite FTS5,
//! one row per page, with the section each page is in (from the PDF's
//! bookmarks).
//!
//! It lives in the user's data folder (`books.sqlite`) and is never sent
//! anywhere: it is the user's own books' text. A PDF is read again only
//! when it changed (size, time, a hash of its start), so adding a book or
//! replacing one costs that book only.

use std::path::{Path, PathBuf};
use std::process::Command;

use rusqlite::{params, Connection, OptionalExtension};

use super::StoreError;
use crate::sources::SourcebookLibrary;

type Result<T> = std::result::Result<T, StoreError>;

/// Where the user's books index is kept.
pub fn default_path() -> Option<PathBuf> {
    crate::paths::data_root().map(|d| d.join("books.sqlite"))
}

/// Marks a match in a snippet ([`BookHit::snippet`]): start and end.
pub const MARK_START: char = '\u{2}';
pub const MARK_END: char = '\u{3}';

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS pdf(
    book TEXT PRIMARY KEY,
    path TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    head TEXT NOT NULL,
    pages INTEGER NOT NULL,
    offset INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS section(
    book TEXT NOT NULL,
    page INTEGER NOT NULL,
    depth INTEGER NOT NULL,
    title TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS section_book ON section(book, page);
CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(book UNINDEXED, page UNINDEXED, section UNINDEXED, heads, body, tokenize = 'unicode61 remove_diacritics 2');
CREATE VIRTUAL TABLE IF NOT EXISTS vocab USING fts5vocab(fts, 'row');
CREATE TABLE IF NOT EXISTS words(term TEXT PRIMARY KEY, cnt INTEGER NOT NULL, first TEXT NOT NULL, len INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS words_near ON words(first, len);
";

/// One PDF to index: its book code (a search-only PDF: `~` and its file
/// name), file and page offset (PDF page = printed page + offset).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pdf {
    pub book: String,
    pub path: PathBuf,
    pub offset: i32,
}

impl Pdf {
    pub fn search_only(&self) -> bool {
        self.book.starts_with('~')
    }
}

/// Every PDF of the library: the linked books, then the search-only.
pub fn pdfs(lib: &SourcebookLibrary) -> Vec<Pdf> {
    let mut out: Vec<Pdf> = lib.books.iter().filter_map(|(code, b)| b.path.as_ref().map(|p| Pdf { book: code.clone(), path: p.clone(), offset: b.offset })).collect();
    for p in &lib.search_only {
        let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        // (Two files of the same name: the second numbered.)
        let mut book = format!("~{name}");
        let mut n = 1;
        while out.iter().any(|o| o.book == book) {
            n += 1;
            book = format!("~{name} ({n})");
        }
        out.push(Pdf { book, path: p.clone(), offset: 0 });
    }
    out
}

/// A search hit: a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookHit {
    pub book: String,
    pub path: PathBuf,
    /// The page in the PDF, and as printed (offset taken off).
    pub pdf_page: i32,
    pub printed: i32,
    /// The bookmarks it is under, outermost first ("Combat › Simple
    /// Actions").
    pub section: String,
    /// A few words around the match, the matches between
    /// [`MARK_START`] and [`MARK_END`].
    pub snippet: String,
    /// A heading that starts on the page is the text searched for.
    pub titled: bool,
}

/// What [`BooksIndex::update`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Updated {
    /// PDFs read (new or changed).
    pub read: usize,
    /// PDFs as they were.
    pub kept: usize,
    /// PDFs no longer in the library, taken out.
    pub dropped: usize,
    /// PDFs that could not be read.
    pub failed: usize,
    pub pages: usize,
}

pub struct BooksIndex {
    db: Connection,
}

impl BooksIndex {
    pub fn open(path: &Path) -> Result<BooksIndex> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        Self::init(Connection::open(path)?)
    }

    pub fn memory() -> Result<BooksIndex> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<BooksIndex> {
        // (The reader waits a moment for the writer, never long: it is the
        // UI's.)
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 250;")?;
        db.execute_batch(SCHEMA)?;
        Ok(BooksIndex { db })
    }

    /// The books in the index, with their page counts.
    pub fn books(&self) -> Vec<(String, usize)> {
        let Ok(mut st) = self.db.prepare("SELECT book, pages FROM pdf ORDER BY book") else { return Vec::new() };
        st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize))).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }

    pub fn pages(&self) -> usize {
        self.db.query_row("SELECT coalesce(sum(pages), 0) FROM pdf", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
    }

    /// Bring the index up to the library: read the PDFs that are new or
    /// changed, drop those gone. `progress(done, total)` after each PDF;
    /// `stop` ends it early (what was read stays).
    pub fn update(&mut self, pdfs: &[Pdf], mut progress: impl FnMut(usize, usize), stop: &std::sync::atomic::AtomicBool) -> Result<Updated> {
        let mut out = Updated::default();
        // Gone from the library.
        let known: Vec<String> = self.books().into_iter().map(|(b, _)| b).collect();
        for b in known.iter().filter(|b| !pdfs.iter().any(|p| &p.book == *b)) {
            self.forget(b)?;
            out.dropped += 1;
        }
        // The PDFs to read: new or changed.
        let mut todo: Vec<(&Pdf, (i64, i64, String))> = Vec::new();
        for p in pdfs {
            let Some(stamp) = stamp(&p.path) else {
                out.failed += 1;
                continue;
            };
            let same: Option<(String, i64, i64, String, i64)> = self.db.query_row("SELECT path, size, mtime, head, offset FROM pdf WHERE book = ?1", [&p.book], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional()?;
            if same.as_ref().is_some_and(|s| s.0 == p.path.display().to_string() && s.1 == stamp.0 && s.2 == stamp.1 && s.3 == stamp.2) {
                // A new page offset is only a number to change.
                if same.as_ref().is_some_and(|s| s.4 != i64::from(p.offset)) {
                    self.db.execute("UPDATE pdf SET offset = ?1 WHERE book = ?2", params![p.offset, p.book])?;
                }
                out.kept += 1;
            } else {
                todo.push((p, stamp));
            }
        }
        let total = todo.len();
        progress(0, total);
        // Read a few at a time (Poppler on other cores), store one by one.
        let workers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
        let (tx, rx) = std::sync::mpsc::channel();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut done = 0;
        let mut err = None;
        std::thread::scope(|s| {
            for _ in 0..workers {
                let (tx, next, todo) = (tx.clone(), &next, &todo);
                s.spawn(move || loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= todo.len() || stop.load(std::sync::atomic::Ordering::Relaxed) {
                        break;
                    }
                    let _ = tx.send((i, read_pdf(&todo[i].0.path)));
                });
            }
            drop(tx);
            for (i, read) in rx {
                let (p, stamp) = &todo[i];
                match read {
                    Some((pages, outline)) if err.is_none() => match self.store(p, stamp, &pages, &outline) {
                        Ok(()) => {
                            out.pages += pages.len();
                            out.read += 1;
                        }
                        Err(e) => err = Some(e),
                    },
                    Some(_) => {}
                    None => out.failed += 1,
                }
                done += 1;
                progress(done, total);
            }
        });
        if let Some(e) = err {
            return Err(e);
        }
        if out.read + out.dropped > 0 {
            // The words of the books, for typos.
            self.db.execute_batch("DELETE FROM words; INSERT INTO words SELECT term, cnt, substr(term, 1, 1), length(term) FROM vocab;")?;
        }
        Ok(out)
    }

    fn forget(&mut self, book: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM fts WHERE book = ?1", [book])?;
        tx.execute("DELETE FROM section WHERE book = ?1", [book])?;
        tx.execute("DELETE FROM pdf WHERE book = ?1", [book])?;
        tx.commit()?;
        Ok(())
    }

    /// Store a PDF's pages (text per page) and bookmarks (page, depth,
    /// title) as read at `stamp` (size, time, hash). Tests put invented
    /// pages in with it.
    pub fn store(&mut self, p: &Pdf, stamp: &(i64, i64, String), pages: &[String], outline: &[(u32, usize, String)]) -> Result<()> {
        self.forget(&p.book)?;
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO pdf(book, path, size, mtime, head, pages, offset) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)", params![p.book, p.path.display().to_string(), stamp.0, stamp.1, stamp.2, pages.len() as i64, p.offset])?;
        for (page, depth, title) in outline {
            tx.execute("INSERT INTO section(book, page, depth, title) VALUES (?1, ?2, ?3, ?4)", params![p.book, *page as i64, *depth as i64, title])?;
        }
        for (i, text) in pages.iter().enumerate() {
            let n = i as u32 + 1;
            // The headings that start on the page weigh more.
            let heads = outline.iter().filter(|o| o.0 == n).map(|o| o.2.as_str()).collect::<Vec<_>>().join(" \u{203a} ");
            tx.execute("INSERT INTO fts(book, page, section, heads, body) VALUES (?1, ?2, ?3, ?4, ?5)", params![p.book, n as i64, section_at(outline, n), heads, text])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Full-text search: every word as a word start; pages best first.
    /// `books`: only these (none: all). When few pages match, a word the
    /// books do not have is read as the nearest one they do (a typo).
    pub fn search(&self, text: &str, books: &[String], limit: usize) -> Vec<BookHit> {
        let words: Vec<String> = text.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric() || *c == '-').collect::<String>()).filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let hits = self.query(&words, books, limit);
        if hits.len() >= 3 {
            return hits;
        }
        // Few hits: maybe a typo. Each word as the nearest word of the
        // books, and the text as the nearest heading.
        let mut hits = hits;
        let add = |hits: &mut Vec<BookHit>, more: Vec<BookHit>| {
            for h in more {
                if hits.len() < limit && !hits.iter().any(|o| o.book == h.book && o.pdf_page == h.pdf_page) {
                    hits.push(h);
                }
            }
        };
        let fixed: Vec<String> = words.iter().map(|w| self.nearest_word(w).unwrap_or_else(|| w.clone())).collect();
        if fixed != words {
            let more = self.query(&fixed, books, limit);
            add(&mut hits, more);
        }
        if hits.len() < 3 {
            if let Some(h) = self.nearest_heading(&words.join(" ")) {
                let w: Vec<String> = h.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric() || *c == '-').collect::<String>()).filter(|w| !w.is_empty()).collect();
                let more = self.query(&w, books, limit);
                add(&mut hits, more);
            }
        }
        hits
    }

    /// The heading (bookmark) of the books nearest to `text`: a letter
    /// or two off (by its length), not the same.
    pub fn nearest_heading(&self, text: &str) -> Option<String> {
        let t = text.to_lowercase();
        let n = t.chars().count() as i64;
        if n < 5 {
            return None;
        }
        let max = if n >= 10 { 2 } else { 1 };
        let Ok(mut st) = self.db.prepare("SELECT DISTINCT title FROM section WHERE length(title) BETWEEN ?1 AND ?2") else { return None };
        let rows: Vec<String> = st.query_map(params![n - max as i64, n + max as i64], |r| r.get(0)).map(|r| r.flatten().collect()).unwrap_or_default();
        rows.into_iter().map(|h| (edit_distance(&t, &h.to_lowercase()), h)).filter(|(d, _)| *d > 0 && *d <= max).min_by_key(|(d, _)| *d).map(|(_, h)| h)
    }

    /// The pages with the words as a phrase first, then those with them
    /// anywhere.
    fn query(&self, words: &[String], books: &[String], limit: usize) -> Vec<BookHit> {
        let words: Vec<String> = words.iter().map(|w| w.replace('"', "")).collect();
        let mut hits = Vec::new();
        if words.len() > 1 {
            hits = self.query_fts(&format!("\"{}\"*", words.join(" ")), books, limit);
        }
        if hits.len() < limit {
            let all = self.query_fts(&words.iter().map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" "), books, limit);
            for h in all {
                if hits.len() >= limit {
                    break;
                }
                if !hits.iter().any(|o: &BookHit| o.book == h.book && o.pdf_page == h.pdf_page) {
                    hits.push(h);
                }
            }
        }
        // The page with the heading first.
        hits.sort_by_key(|h| !h.titled);
        hits
    }

    fn query_fts(&self, q: &str, books: &[String], limit: usize) -> Vec<BookHit> {
        let phrase: String = q.split('"').filter(|w| !w.trim().is_empty() && w.trim() != "*").map(str::trim).collect::<Vec<_>>().join(" ").to_lowercase();
        let filter = if books.is_empty() { String::new() } else { format!(" AND p.book IN ({})", books.iter().map(|b| format!("'{}'", b.replace('\'', "''"))).collect::<Vec<_>>().join(",")) };
        let sql = format!(
            "SELECT p.book, f.path, p.page, f.offset, p.section, p.heads, snippet(fts, 4, '{MARK_START}', '{MARK_END}', '…', 18)
             FROM fts p JOIN pdf f ON f.book = p.book
             WHERE fts MATCH ?1{filter} ORDER BY bm25(fts, 0, 0, 0, 8, 1) LIMIT ?2"
        );
        let Ok(mut st) = self.db.prepare(&sql) else { return Vec::new() };
        st.query_map(params![q, limit as i64], |r| {
            let page: i64 = r.get(2)?;
            let offset: i64 = r.get(3)?;
            Ok(BookHit {
                book: r.get(0)?,
                path: PathBuf::from(r.get::<_, String>(1)?),
                pdf_page: page as i32,
                printed: (page - offset) as i32,
                section: r.get(4)?,
                titled: titled(&r.get::<_, String>(5)?, &phrase),
                snippet: r.get::<_, String>(6)?.split_whitespace().collect::<Vec<_>>().join(" "),
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// The word of the books nearest to `w` (one or two letters off,
    /// counting by how often it is in the books), if `w` itself is not in
    /// them.
    pub fn nearest_word(&self, w: &str) -> Option<String> {
        let w = w.to_lowercase();
        if w.chars().count() < 4 {
            return None;
        }
        let have: bool = self.db.query_row("SELECT 1 FROM words WHERE term = ?1", [&w], |_| Ok(true)).optional().ok().flatten().is_some();
        if have {
            return None;
        }
        let n = w.chars().count() as i64;
        let first: String = w.chars().take(1).collect();
        let Ok(mut st) = self.db.prepare("SELECT term, cnt FROM words WHERE first = ?1 AND len BETWEEN ?2 AND ?3") else { return None };
        let rows: Vec<(String, i64)> = st.query_map(params![first, n - 2, n + 2], |r| Ok((r.get(0)?, r.get(1)?))).map(|r| r.flatten().collect()).unwrap_or_default();
        let max = if n >= 8 { 2 } else { 1 };
        rows.into_iter().map(|(t, c)| (edit_distance(&w, &t), c, t)).filter(|(d, _, _)| *d <= max).min_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1))).map(|(_, _, t)| t)
    }
}

/// Bookmarks: (page, depth, title).
type Outline = Vec<(u32, usize, String)>;

/// Size, modification time and a hash of the first MiB: what tells that
/// a PDF changed.
fn stamp(path: &Path) -> Option<(i64, i64, String)> {
    use std::io::Read;
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let mut head = vec![0u8; 1 << 20];
    let mut f = std::fs::File::open(path).ok()?;
    let n = f.read(&mut head).ok()?;
    Some((meta.len() as i64, mtime, blake3::hash(&head[..n]).to_hex().to_string()))
}

/// A PDF's text per page (Poppler's `pdftotext`) and its bookmarks
/// (`pdftohtml -xml`): (page, depth, title).
fn read_pdf(path: &Path) -> Option<(Vec<String>, Outline)> {
    // Poppler when it is installed (twice as fast here: it runs beside
    // the app), else pdfium.
    static POPPLER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*POPPLER.get_or_init(|| crate::sources::which("pdftotext").is_some()) && super::pdfium::available() {
        let doc = super::pdfium::Doc::open(path).ok()?;
        let pages = (1..=doc.pages()).map(|n| doc.text(n).split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        return Some((pages, doc.outline()));
    }
    let mut cmd = Command::new("pdftotext");
    cmd.args(["-q", "-enc", "UTF-8"]).arg(path).arg("-");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if out.stdout.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut pages: Vec<String> = text.split('\u{c}').map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    // (The text ends with a page break.)
    if pages.last().is_some_and(String::is_empty) {
        pages.pop();
    }
    let mut cmd = Command::new("pdftohtml");
    cmd.args(["-xml", "-i", "-q", "-nodrm", "-f", "1", "-l", "1", "-stdout"]).arg(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let outline = cmd.output().map(|o| outline_tree(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
    Some((pages, outline))
}

/// The bookmarks of `pdftohtml -xml` output with their depth (nested
/// `<outline>` blocks).
pub fn outline_tree(xml: &str) -> Vec<(u32, usize, String)> {
    let mut out = Vec::new();
    let Some(start) = xml.find("<outline") else { return out };
    let mut depth = 0usize;
    let mut rest = &xml[start..];
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        if rest.starts_with("<outline") {
            depth += 1;
            rest = &rest[8..];
        } else if rest.starts_with("</outline>") {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                break;
            }
            rest = &rest[10..];
        } else if let Some(t) = rest.strip_prefix("<item ") {
            let (Some(end), Some(close)) = (t.find('>'), t.find("</item>")) else { break };
            let page = t[..end].split("page=\"").nth(1).and_then(|v| v.split('"').next()).and_then(|v| v.parse().ok());
            if let Some(p) = page {
                out.push((p, depth.saturating_sub(1), super::pdf::unescape_text(t[end + 1..close].trim())));
            }
            rest = &t[close..];
        } else {
            rest = &rest[1..];
        }
    }
    out
}

/// The bookmarks a page is under, outermost first: "Combat › The Basics".
fn section_at(outline: &[(u32, usize, String)], page: u32) -> String {
    let mut chain: Vec<&str> = Vec::new();
    for (p, depth, title) in outline {
        if *p > page {
            break;
        }
        chain.truncate(*depth);
        if chain.len() == *depth {
            chain.push(title);
        }
    }
    chain.join(" \u{203a} ")
}

/// Whether one of the headings (`heads`, " › " between) starts with the
/// text searched for, or is that text with a letter or two more
/// ("called shot": "Called Shots").
fn titled(heads: &str, phrase: &str) -> bool {
    !phrase.is_empty() && heads.split(" \u{203a} ").any(|h| h.to_lowercase().starts_with(phrase))
}

/// Letters to add, drop or change to make one word the other.
fn edit_distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + usize::from(a[i - 1] != b[j - 1]));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    // Invented pages.
    fn index() -> BooksIndex {
        let mut ix = BooksIndex::memory().unwrap();
        let p = Pdf { book: "XB".into(), path: "/nowhere/xb.pdf".into(), offset: 2 };
        let outline = vec![(1, 0, "Widgets".to_owned()), (2, 1, "Glow Widgets".to_owned()), (3, 0, "Gadgets".to_owned())];
        let pages = vec!["The widget chapter.".to_owned(), "A glowing widget hums when it is shaken by a wobbler.".to_owned(), "Gadgets are not widgets.".to_owned()];
        ix.store(&p, &(1, 2, "h".into()), &pages, &outline).unwrap();
        ix.db.execute_batch("INSERT INTO words SELECT term, cnt, substr(term, 1, 1), length(term) FROM vocab;").unwrap();
        ix
    }

    #[test]
    fn pages_with_their_sections() {
        let ix = index();
        let hits = ix.search("hums", &[], 10);
        assert_eq!(hits.len(), 1);
        let h = &hits[0];
        assert_eq!((h.book.as_str(), h.pdf_page, h.printed), ("XB", 2, 0));
        assert_eq!(h.section, "Widgets \u{203a} Glow Widgets");
        assert!(h.snippet.contains(&format!("{MARK_START}hums{MARK_END}")), "{}", h.snippet);
        assert_eq!(ix.search("widget", &[], 10).len(), 3, "a word start: widgets too");
        assert_eq!(ix.search("widget", &["YB".into()], 10).len(), 0, "another book only");
        assert_eq!(ix.pages(), 3);
    }

    #[test]
    fn a_typo_finds_the_word() {
        let ix = index();
        assert_eq!(ix.nearest_word("wobbelr"), None, "too far");
        assert_eq!(ix.nearest_word("wobler").as_deref(), Some("wobbler"));
        assert_eq!(ix.search("wobler", &[], 10).len(), 1);
        assert_eq!(ix.nearest_word("hums"), None, "a word of the books");
        assert_eq!(edit_distance("predater", "predator"), 1);
        assert_eq!(ix.nearest_heading("glow widgest").as_deref(), Some("Glow Widgets"));
    }

    #[test]
    fn bookmarks_with_depth() {
        let x = "<pdf2xml><page number=\"1\"></page><outline><item page=\"1\">Combat</item><outline><item page=\"2\">The Basics</item><outline><item page=\"3\">Initiative &amp; more</item></outline></outline><item page=\"9\">Magic</item></outline></pdf2xml>";
        let o = outline_tree(x);
        assert_eq!(o, vec![(1, 0, "Combat".into()), (2, 1, "The Basics".into()), (3, 2, "Initiative & more".into()), (9, 0, "Magic".into())]);
        assert_eq!(section_at(&o, 4), "Combat \u{203a} The Basics \u{203a} Initiative & more");
        assert_eq!(section_at(&o, 9), "Magic");
    }
}
