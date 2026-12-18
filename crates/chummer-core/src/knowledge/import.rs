//! Import entries from the user's own sourcebook PDFs with Poppler.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use super::pdf::{self, Outcome, Page};
use super::Entry;
use crate::data::{self, DataStore};
use crate::sources::{self, SourceRef, SourcebookLibrary};

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("importing needs Poppler's pdftohtml, which was not found (it comes with pdftotext: the poppler or poppler-utils package). You can still write entries by hand.")]
    NoPoppler,
    #[error("no sourcebook PDFs are linked (Settings → Sourcebooks)")]
    NoBooks,
}

/// Whether the tool the import needs is installed.
pub fn available() -> Result<(), ImportError> {
    sources::which(TOOL).or_else(|| sources::which(&format!("{TOOL}.exe"))).map(drop).ok_or(ImportError::NoPoppler)
}

const TOOL: &str = "pdftohtml";

/// A data record to find the entry of.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub file: String,
    pub record: String,
    pub name: String,
    pub source: SourceRef,
}

/// Every record of the browsable game data that names a book and page.
pub fn targets(store: &DataStore) -> Vec<Target> {
    let mut out = Vec::new();
    for (_, file, container, item) in data::BROWSABLE {
        if *file == "books.xml" {
            continue;
        }
        let Ok(doc) = store.doc(file) else { continue };
        for r in data::records(&doc, container, item) {
            let id = r.id();
            let Some(source) = SourceRef::of(r.el()) else { continue };
            if id.is_empty() {
                continue;
            }
            out.push(Target { file: (*file).to_owned(), record: id, name: r.name(), source });
        }
    }
    out
}

/// What became of one target.
#[derive(Debug, Clone, PartialEq)]
pub enum Got {
    /// The entry, and where its text jumps to another column or page.
    Found(Entry, Vec<(String, String)>),
    NotFound,
    Ambiguous,
    /// The book's PDF is not linked or cannot be read.
    NoBook,
}

/// Run poppler on PDF pages `first..=last`.
pub fn read_pages(pdf: &Path, first: u32, last: u32) -> Option<Vec<Page>> {
    let mut cmd = Command::new(TOOL);
    cmd.args(["-xml", "-i", "-q", "-nodrm", "-f", &first.to_string(), "-l", &last.to_string(), "-stdout"]).arg(pdf);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() && out.stdout.is_empty() {
        return None;
    }
    Some(pdf::parse_xml(&String::from_utf8_lossy(&out.stdout)))
}

/// The fonts of a book, from a few pages at each of `at`: its body font
/// is a property of the whole book, and some stretches of pages are
/// mostly sidebars or stat blocks.
pub fn sample_fonts(pdf: &Path, at: &[u32]) -> pdf::FontCount {
    let mut c = pdf::FontCount::default();
    for &p in at {
        for page in read_pages(pdf, p.max(1), p.max(1) + 4).unwrap_or_default() {
            c.add(&page);
        }
    }
    c
}

/// Five pages spread over `pages` (sorted), to sample a book at.
pub fn spread(pages: &[u32]) -> Vec<u32> {
    let (Some(&lo), Some(&hi)) = (pages.first(), pages.last()) else { return Vec::new() };
    let (lo, hi) = (lo.saturating_sub(40).max(1), hi + 40);
    let mut v: Vec<u32> = (0..5).map(|i| lo + (hi - lo) * i / 4).collect();
    v.dedup();
    v
}

/// Pages of one PDF, read in chunks as they are needed.
struct Book<'a> {
    pdf: &'a Path,
    pages: HashMap<u32, Page>,
    read_from: Vec<u32>,
    fonts: pdf::FontCount,
    vocab: pdf::Vocab,
}

const CHUNK: u32 = 24;

impl Book<'_> {
    fn pages(&mut self, first: u32, last: u32) -> Vec<Page> {
        let first = first.max(1);
        for p in first..=last {
            if !self.pages.contains_key(&p) && !self.read_from.iter().any(|&s| p >= s && p < s + CHUNK) {
                self.read_from.push(p);
                for page in read_pages(self.pdf, p, p + CHUNK - 1).unwrap_or_default() {
                    self.fonts.add(&page);
                    self.vocab.add_page(&page);
                    self.pages.entry(page.number).or_insert(page);
                }
            }
        }
        (first..=last).filter_map(|p| self.pages.get(&p).cloned()).collect()
    }
}

/// Find the entries of `targets` in the linked PDFs. `progress(done,
/// total)` is called as it goes; `cancel` stops it.
pub fn run(lib: &SourcebookLibrary, targets: &[Target], mut progress: impl FnMut(usize, usize), cancel: &AtomicBool) -> Vec<(Target, Got)> {
    let mut by_book: BTreeMap<&str, Vec<&Target>> = BTreeMap::new();
    for t in targets {
        by_book.entry(t.source.book.as_str()).or_default().push(t);
    }
    let mut out = Vec::with_capacity(targets.len());
    let total = targets.len();
    let mut vocabs: BTreeMap<&str, pdf::Vocab> = BTreeMap::new();
    for (book, mut ts) in by_book {
        let linked = lib.books.get(book).and_then(|b| b.path.as_ref().filter(|p| p.is_file()).map(|p| (p.clone(), b.offset)));
        let Some((path, offset)) = linked else {
            out.extend(ts.into_iter().map(|t| (t.clone(), Got::NoBook)));
            progress(out.len(), total);
            continue;
        };
        ts.sort_by_key(|t| t.source.page);
        let at: Vec<u32> = ts.iter().map(|t| (t.source.page + offset).max(1) as u32).collect();
        let fonts = sample_fonts(&path, &spread(&at));
        let mut b = Book { pdf: &path, pages: HashMap::new(), read_from: Vec::new(), fonts, vocab: pdf::Vocab::default() };
        for t in ts {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            let page = (t.source.page + offset).max(1) as u32;
            let pages = b.pages(page.saturating_sub(1), page + 1 + pdf::PAGES_AFTER);
            let Some(body) = b.fonts.body() else {
                out.push((t.clone(), Got::NoBook));
                continue;
            };
            let r = match pdf::extract_kind(&pages, page, &t.name, pdf::kind_words(&t.file), &body) {
                Outcome::Found(f) => Got::Found(Entry::item(&t.file, &t.record, &t.name, &t.source, f.text), f.jumps),
                Outcome::NotFound if pages.is_empty() => Got::NoBook,
                Outcome::NotFound => Got::NotFound,
                Outcome::Ambiguous => Got::Ambiguous,
            };
            out.push((t.clone(), r));
            if out.len() % 16 == 0 {
                progress(out.len(), total);
            }
            // Pages well behind are not needed again.
            b.pages.retain(|&n, _| n + 2 >= page);
        }
        vocabs.insert(book, b.vocab);
        progress(out.len(), total);
    }
    finish(&mut out, &vocabs);
    out
}

/// Settle the text of what was found, with the words of every book read:
/// line-end hyphens, and the "fi"/"fl" of books that lost them.
fn finish(out: &mut [(Target, Got)], vocabs: &BTreeMap<&str, pdf::Vocab>) {
    let mut all = pdf::Vocab::default();
    vocabs.values().for_each(|v| all.add(v));
    let mut others: HashMap<&str, pdf::Vocab> = HashMap::new();
    for (book, own) in vocabs {
        let mut rest = pdf::Vocab::default();
        vocabs.iter().filter(|(b, _)| *b != book).for_each(|(_, v)| rest.add(v));
        if pdf::lost_ligatures(own, &rest) {
            others.insert(book, rest);
        }
    }
    for (t, got) in out.iter_mut() {
        let Got::Found(e, _) = got else { continue };
        let Some(text) = e.original.take() else { continue };
        let mut text = pdf::finish(&text, &all);
        if let (Some(rest), Some(own)) = (others.get(t.source.book.as_str()), vocabs.get(t.source.book.as_str())) {
            text = pdf::mend_ligatures(&text, own, rest);
        }
        e.original = Some(text);
    }
}
