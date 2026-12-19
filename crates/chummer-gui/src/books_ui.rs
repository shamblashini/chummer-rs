//! The books index in the app: built in the background (a progress chip
//! while it runs), searched from Ctrl+K ("In the books") and from its own
//! view (book filters, hits grouped by book). A hit opens the PDF at its
//! page in the PDF viewer.
//!
//! The index is `books.sqlite` in the user's data folder: never synced,
//! never sent (see `chummer_core::knowledge::books`).

use std::cell::RefCell;
use std::collections::BTreeMap;

use chummer_core::data::DataStore;
use chummer_core::knowledge::books::{self, BookHit, BooksIndex, Pdf, MARK_END, MARK_START};
use chummer_core::lang::Language;
use chummer_core::sources::SourcebookLibrary;
use eframe::egui::{self, RichText};

use crate::theme;
use crate::workspace::{dialog, icons, widgets};

/// The `bg` job that brings the index up to the library.
pub const JOB: &str = "books-index";

/// How often the PDFs are looked at again for changes (seconds).
const RECHECK: f64 = 15.0 * 60.0;

#[derive(Default)]
struct State {
    /// The reader (the job writes through its own connection).
    reader: Option<BooksIndex>,
    /// Bumped when the index changed (caches key on it).
    generation: u64,
    /// The PDFs of the last update, and when it started.
    last: Option<(Vec<Pdf>, f64)>,
}

thread_local! {
    // (The UI thread's; each UI test has its own.)
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub fn generation() -> u64 {
    STATE.with(|s| s.borrow().generation)
}

/// What the progress chip says.
#[cfg(test)]
pub fn indexing_label(lang: &Language, done: usize, total: usize) -> String {
    fill(&lang.tr("Indexing the books {0}/{1}"), done, total)
}

fn fill(template: &str, done: usize, total: usize) -> String {
    template.replace("{0}", &done.to_string()).replace("{1}", &total.to_string())
}

/// Each frame: take a finished update, and start one when the library
/// changed (a book linked, a search-only PDF added) or a while passed (a
/// PDF replaced on disk).
pub fn tick(ctx: &egui::Context, lib: &SourcebookLibrary, lang: &Language) {
    if let Some(r) = crate::bg::take::<Result<books::Updated, String>>(JOB) {
        STATE.with(|s| s.borrow_mut().generation += 1);
        if let Err(e) = r {
            eprintln!("books index: {e}");
        }
    }
    // (UI tests share one data folder: their invented pages stay.)
    if cfg!(test) {
        return;
    }
    let Some(path) = books::default_path() else { return };
    if !can_read() {
        return;
    }
    let pdfs = books::pdfs(lib);
    let now = ctx.input(|i| i.time);
    let due = STATE.with(|s| match &s.borrow().last {
        None => true,
        Some((last, at)) => *last != pdfs || now - at > RECHECK,
    });
    if !due || crate::bg::busy(JOB) {
        return;
    }
    if pdfs.is_empty() && !path.exists() {
        STATE.with(|s| s.borrow_mut().last = Some((pdfs, now)));
        return;
    }
    STATE.with(|s| s.borrow_mut().last = Some((pdfs.clone(), now)));
    let label = lang.tr("Indexing the books {0}/{1}");
    // (Quiet until it has PDFs to read: the check of 35 unchanged books
    // is a moment.)
    crate::bg::spawn(ctx, JOB, "", move || update(&path, &pdfs, &label));
}

/// Whether the PDFs can be read: pdfium, else Poppler's `pdftotext`
/// (looked up once).
pub fn can_read() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(chummer_core::sources::can_read_pdfs)
}

/// The job: bring the index at `path` up to `pdfs`; the progress in the
/// job's chip (`label`: "… {0}/{1}").
fn update(path: &std::path::Path, pdfs: &[Pdf], label: &str) -> Result<books::Updated, String> {
    let mut ix = BooksIndex::open(path).map_err(|e| e.to_string())?;
    let stop = std::sync::atomic::AtomicBool::new(false);
    ix.update(
        pdfs,
        |done, total| {
            // (Quiet when nothing is to read.)
            if total > 0 && done < total {
                crate::bg::set_label(JOB, fill(label, done, total));
            } else {
                crate::bg::set_label(JOB, "");
            }
        },
        &stop,
    )
    .map_err(|e| e.to_string())
}

/// Run `f` with the reader, opened on first use (none: no index yet).
fn with_reader<T>(f: impl FnOnce(&BooksIndex) -> T) -> Option<T> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.reader.is_none() {
            let path = books::default_path()?;
            if !path.exists() {
                return None;
            }
            s.reader = BooksIndex::open(&path).ok();
        }
        s.reader.as_ref().map(f)
    })
}

/// Search the books (`books`: only these; none: all).
pub fn search(text: &str, books: &[String], limit: usize) -> Vec<BookHit> {
    if text.trim().chars().count() < 3 {
        return Vec::new();
    }
    with_reader(|ix| ix.search(text, books, limit)).unwrap_or_default()
}

/// The text with each word the books do not have as the nearest one
/// they do (none: nothing to change).
pub fn respelled(text: &str) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let fixed: Vec<String> = with_reader(|ix| words.iter().map(|w| ix.nearest_word(w).unwrap_or_else(|| (*w).to_owned())).collect())?;
    let fixed = fixed.join(" ");
    (fixed.to_lowercase() != text.trim().to_lowercase()).then_some(fixed)
}

/// The books in the index with their page counts.
pub fn indexed() -> Vec<(String, usize)> {
    with_reader(BooksIndex::books).unwrap_or_default()
}

/// "SR5 p. 195"; a search-only PDF: its file name and the page in it.
pub fn place(h: &BookHit) -> String {
    match h.book.strip_prefix('~') {
        Some(name) => format!("{name} p. {}", h.pdf_page),
        // (Before the first numbered page: the page in the file.)
        None if h.printed < 1 => format!("{} PDF p. {}", h.book, h.pdf_page),
        None => format!("{} p. {}", h.book, h.printed),
    }
}

/// The innermost two sections ("Special Actions › Called Shots").
pub fn short_section(h: &BookHit) -> String {
    let parts: Vec<&str> = h.section.split(" \u{203a} ").collect();
    parts[parts.len().saturating_sub(2)..].join(" \u{203a} ")
}

/// A snippet with its matches marked: the matches in the text colour on
/// an accent wash, the rest muted. `rows`: wrapped to that many lines
/// (0: one line, not wrapped).
pub fn snippet_job(text: &str, size: f32, ws: &theme::WsPalette, width: f32, rows: usize) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat { font_id: egui::FontId::proportional(size), color: ws.muted, ..Default::default() };
    let mark = egui::TextFormat { font_id: egui::FontId::proportional(size), color: ws.text, background: ws.accent.gamma_multiply(0.22), ..Default::default() };
    let mut on = false;
    let mut cur = String::new();
    for c in text.chars() {
        if c == MARK_START || c == MARK_END {
            if !cur.is_empty() {
                job.append(&std::mem::take(&mut cur), 0.0, if on { mark.clone() } else { plain.clone() });
            }
            on = c == MARK_START;
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        job.append(&cur, 0.0, if on { mark } else { plain });
    }
    if rows > 0 {
        job.wrap = egui::text::TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    }
    job
}

/// Open a hit in the PDF viewer.
pub fn open(lib: &SourcebookLibrary, path: &std::path::Path, book: &str, pdf_page: i32, label: &str, query: &str, status: &mut crate::pdf_ui::Status) {
    // In the Book pane when it can (the words marked).
    let offset = lib.books.get(book).map_or(0, |b| b.offset);
    if crate::book_viewer::open_page(path, book, offset, pdf_page, query) {
        *status = None;
        return;
    }
    *status = Some(match lib.open_page(path, pdf_page) {
        Ok(()) => (format!("Opening {label}"), false),
        Err(chummer_core::sources::OpenError::Missing { path, .. }) => (format!("The PDF is not there any more: {}", path.display()), true),
        Err(e) => (e.to_string(), true),
    });
}

/// The full search view.
pub struct BooksView {
    pub open: bool,
    query: String,
    /// Only these books (none: all).
    only: Vec<String>,
    /// Books shown with all their hits.
    unfolded: Vec<String>,
    names: BTreeMap<String, String>,
    focus: bool,
    cache: Option<(CacheKey, Vec<BookHit>)>,
    /// When the text last changed (the search waits for a pause).
    typed_at: f64,
}

/// A hit picked in the view.
pub struct Picked {
    pub path: std::path::PathBuf,
    pub book: String,
    pub pdf_page: i32,
    pub label: String,
    pub query: String,
}

/// Text, books, index generation.
type CacheKey = (String, Vec<String>, u64);

/// The pause in typing before the view searches (seconds).
const PAUSE: f64 = 0.15;

/// Hits shown per book before "Show all".
const PER_BOOK: usize = 6;

impl BooksView {
    pub fn new(store: &DataStore) -> Self {
        BooksView {
            open: false,
            query: String::new(),
            only: Vec::new(),
            unfolded: Vec::new(),
            names: chummer_core::sources::book_list(store).into_iter().map(|b| (b.code, b.name)).collect(),
            focus: false,
            cache: None,
            typed_at: 0.0,
        }
    }

    pub fn show(&mut self, query: &str) {
        self.open = true;
        self.query = query.to_owned();
        self.focus = true;
        self.unfolded.clear();
    }

    fn name(&self, book: &str) -> String {
        match book.strip_prefix('~') {
            Some(file) => file.to_owned(),
            None => self.names.get(book).cloned().unwrap_or_else(|| book.to_owned()),
        }
    }

    fn hits(&mut self, ctx: &egui::Context) -> Vec<BookHit> {
        let key = (self.query.trim().to_owned(), self.only.clone(), generation());
        if let Some((k, r)) = &self.cache {
            if *k == key {
                return r.clone();
            }
            // While typing: the last results, until a pause.
            let wait = PAUSE - (ctx.input(|i| i.time) - self.typed_at);
            if wait > 0.0 {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
                return r.clone();
            }
        }
        let r = search(&self.query, &self.only, 200);
        self.cache = Some((key, r.clone()));
        r
    }

    /// The window; returns a page to open (path, PDF page, label).
    pub fn ui(&mut self, ctx: &egui::Context, lang: &Language) -> Option<Picked> {
        if !self.open {
            return None;
        }
        let mut open = self.open;
        let mut picked = None;
        dialog::window(ctx, "books_search", &lang.tr("Search the books"), &mut open, egui::vec2(760.0, 580.0), true, |ui| picked = self.body(ui, lang));
        self.open = open;
        picked
    }

    fn body(&mut self, ui: &mut egui::Ui, lang: &Language) -> Option<Picked> {
        let ws = theme::ws(ui);
        let mut picked = None;
        let indexed = indexed();
        ui.horizontal(|ui| {
            let r = dialog::search(ui, &mut self.query, &lang.tr("Words in the books"), (ui.available_width() - 180.0).max(200.0));
            if self.focus {
                r.request_focus();
                self.focus = false;
            }
            if r.changed() {
                self.typed_at = ui.input(|i| i.time);
            }
            let pages: usize = indexed.iter().map(|b| b.1).sum();
            ui.label(RichText::new(lang.tr_fmt("{0} pages in {1} PDFs", &[&pages, &indexed.len()])).size(11.5).color(ws.muted));
        });
        if indexed.is_empty() && !can_read() {
            widgets::empty_state(ui, icons::BOOKS, &lang.tr("The books cannot be read"), &lang.tr("Reading PDFs needs pdfium (it comes with the app; tools/fetch-pdfium for a build from source) or Poppler (pdftotext)."));
            return None;
        }
        if indexed.is_empty() {
            widgets::empty_state(ui, icons::BOOKS, &lang.tr("No books indexed yet"), &lang.tr("Link your PDFs in Settings › Sourcebooks; they are indexed in the background."));
            return None;
        }
        let hits = self.hits(ui.ctx());
        // Book filters: the books with hits (and those picked).
        let mut counts: Vec<(String, usize)> = Vec::new();
        for h in &hits {
            match counts.iter_mut().find(|c| c.0 == h.book) {
                Some(c) => c.1 += 1,
                None => counts.push((h.book.clone(), 1)),
            }
        }
        for b in &self.only {
            if !counts.iter().any(|c| &c.0 == b) {
                counts.push((b.clone(), 0));
            }
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            if widgets::all_pill(ui, &lang.tr("All books"), self.only.is_empty()).clicked() {
                self.only.clear();
            }
            for (b, n) in &counts {
                let on = self.only.contains(b);
                let label = format!("{} {n}", b.trim_start_matches('~'));
                if widgets::toggle_pill(ui, on, &label).on_hover_text(self.name(b)).clicked() {
                    if on {
                        self.only.retain(|x| x != b);
                    } else {
                        self.only.push(b.clone());
                    }
                }
            }
        });
        ui.add_space(6.0);
        if self.query.trim().chars().count() < 3 {
            widgets::empty_state(ui, icons::MAGNIFYING_GLASS, &lang.tr("Search every page"), &lang.tr("Type a few words: a rule, a name, a phrase."));
            return None;
        }
        if hits.is_empty() {
            widgets::empty_state(ui, icons::MAGNIFYING_GLASS, &lang.tr("No pages found"), &lang.tr("Try fewer words, or another book."));
            return None;
        }
        egui::ScrollArea::vertical().id_salt("books_hits").auto_shrink([false, false]).show(ui, |ui| {
            for (book, n) in counts.iter().filter(|c| c.1 > 0) {
                let all = self.unfolded.contains(book);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(icons::icon(icons::BOOK_OPEN, 14.0, ws.accent));
                    ui.label(RichText::new(self.name(book)).font(widgets::bold(13.5)).color(ws.text));
                    ui.label(RichText::new(if book.starts_with('~') { lang.tr("search only") } else { book.clone() }).size(11.5).color(ws.muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(if *n == 1 { lang.tr("1 page") } else { lang.tr_fmt("{0} pages", &[n]) }).size(11.5).color(ws.muted));
                    });
                });
                for h in hits.iter().filter(|h| &h.book == book).take(if all { usize::MAX } else { PER_BOOK }) {
                    if hit_row(ui, h, &ws).clicked() {
                        picked = Some(Picked { path: h.path.clone(), book: h.book.clone(), pdf_page: h.pdf_page, label: place(h), query: self.query.trim().to_owned() });
                    }
                }
                if *n > PER_BOOK && !all && ui.link(lang.tr_fmt("Show all {0}", &[n])).clicked() {
                    self.unfolded.push(book.clone());
                }
            }
        });
        picked
    }
}

/// A hit in the search view: page and section, the snippet under them
/// (two lines); the whole row opens the page.
fn hit_row(ui: &mut egui::Ui, h: &BookHit, ws: &theme::WsPalette) -> egui::Response {
    let width = ui.available_width();
    let head = format!("{}  ", place(h));
    let section = h.section.clone();
    let snippet = snippet_job(&h.snippet, 12.0, ws, width - 24.0, 2);
    // (The hover wash goes under the text.)
    let wash = ui.painter().add(egui::Shape::Noop);
    let r = egui::Frame::new().inner_margin(egui::Margin { left: 22, right: 8, top: 4, bottom: 5 }).corner_radius(egui::CornerRadius::same(6)).show(ui, |ui| {
        ui.set_width(width - 30.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(widgets::mono(head, 12.0, ws.accent));
            ui.add(egui::Label::new(RichText::new(section).size(12.0).color(ws.text)).truncate());
        });
        ui.add(egui::Label::new(snippet).selectable(false));
    });
    let resp = ui.interact(r.response.rect, ui.id().with(("hit", &h.book, h.pdf_page)), egui::Sense::click());
    if resp.hovered() {
        ui.painter().set(wash, egui::Shape::rect_filled(r.response.rect, egui::CornerRadius::same(6), ws.selection));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The job against a fresh index: a PDF that is not there fails, the
    /// rest stays; the reader then opens.
    #[test]
    fn the_job_runs() {
        let dir = std::env::temp_dir().join(format!("chummer-books-job-{}", std::process::id()));
        let path = dir.join("books.sqlite");
        let pdfs = vec![Pdf { book: "XB".into(), path: dir.join("missing.pdf"), offset: 0 }];
        let r = update(&path, &pdfs, "{0}/{1}").unwrap();
        assert_eq!((r.read, r.failed), (0, 1));
        assert!(BooksIndex::open(&path).unwrap().books().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
