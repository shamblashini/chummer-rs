//! Sourcebook PDF settings window and clickable source references.

use std::path::PathBuf;
use std::sync::mpsc;

use chummer_core::data::DataStore;
use chummer_core::lang::Language;
use chummer_core::sources::{self, BookInfo, SourceRef, Sourcebook, SourcebookLibrary};
use eframe::egui;

use crate::workspace::widgets::{self, Look};
use crate::workspace::{dialog, icons};

pub type Status = Option<(String, bool)>;

/// A small "📖 SR5 p. 143" link. Opens the PDF, or reports why it cannot;
/// with a knowledge-base entry for `find`, shows the entry first.
pub fn source_link(ui: &mut egui::Ui, lib: &SourcebookLibrary, lang: &Language, r: Option<SourceRef>, find: &crate::knowledge_ui::Find, status: &mut Status) {
    let Some(r) = r else { return };
    if let Some(r) = crate::knowledge_ui::book_button(ui, lib, lang, &r, find, 22.0) {
        open(lib, &r, status);
    }
}

pub fn open(lib: &SourcebookLibrary, r: &SourceRef, status: &mut Status) {
    // In the app's Book pane when it can; else the PDF viewer.
    if crate::book_viewer::open_ref(lib, r, status) {
        return;
    }
    *status = Some(match lib.open(r) {
        Ok(()) if lib.is_linked(&r.book) && !crate::book_viewer::can_view() => (format!("Opening {r} in the PDF viewer (the app's own viewer needs pdfium)"), false),
        Ok(()) => (format!("Opening {r}"), false),
        Err(e) => (e.to_string(), true),
    });
}

/// The dialog of [`choose_pdf`].
const LINK_ONE: &str = "dialog:pdf-link";

/// Ask for the PDF of `r`'s book (a book link's card); [`take_chosen`]
/// links it.
pub fn choose_pdf(ctx: &egui::Context, r: &SourceRef) {
    let r = r.clone();
    crate::bg::dialog(ctx, LINK_ONE, move || {
        let path = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_title(format!("The PDF of {}", r.book)).pick_file()?;
        Some((r, path))
    });
}

/// Link the PDF [`choose_pdf`] got, find its page offset, and open it at
/// the page it was asked for. True: the library changed (save it).
pub fn take_chosen(ctx: &egui::Context, store: &DataStore, lib: &mut SourcebookLibrary, status: &mut Status) -> bool {
    const OFFSET: &str = "pdf-link-offset";
    if let Some(Some((r, path))) = crate::bg::take::<Option<(SourceRef, PathBuf)>>(LINK_ONE) {
        let book = sources::book_list(store).into_iter().find(|b| b.code == r.book);
        crate::bg::spawn(ctx, OFFSET, "Looking at the PDF…", move || {
            let offset = book.and_then(|b| sources::detect_offset(&path, &b));
            (r, path, offset)
        });
    }
    let Some((r, path, offset)) = crate::bg::take::<(SourceRef, PathBuf, Option<i32>)>(OFFSET) else { return false };
    let b = lib.books.entry(r.book.clone()).or_default();
    b.path = Some(path);
    if let Some(o) = offset {
        b.offset = o;
    }
    open(lib, &r, status);
    true
}

pub struct SourcesWindow {
    books: Vec<BookInfo>,
    filter: String,
    only_linked: bool,
    prefixes: Vec<PathBuf>,
    detect: Option<mpsc::Receiver<(String, Option<i32>)>>,
    detect_pending: usize,
    /// Folder scan running in the background.
    scan: Option<(PathBuf, mpsc::Receiver<sources::ScanResult>)>,
    /// Files the last scan left unlinked, with the reason.
    unmatched: Vec<(PathBuf, sources::Unmatched)>,
    message: Option<String>,
    /// The book selected in the list (its offset stepper shows).
    selected: Option<String>,
    /// The book whose PDF is being picked (`bg` dialog).
    choosing: Option<String>,
    /// PDF files the running scan has read (progress).
    scan_read: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// The file dialogs of the Sourcebooks window (`bg`).
const PICK_FOLDER: &str = "dialog:pdf-folder";
const PICK_BOOK: &str = "dialog:pdf-book";
const PICK_SEARCH_ONLY: &str = "dialog:pdf-search-only";
/// Importing from a Chummer5a Wine prefix (`bg`).
const IMPORT: &str = "pdf-import";

impl SourcesWindow {
    pub fn new(store: &DataStore) -> Self {
        SourcesWindow {
            books: sources::book_list(store),
            filter: String::new(),
            only_linked: false,
            prefixes: sources::find_wine_prefixes(),
            detect: None,
            detect_pending: 0,
            scan: None,
            unmatched: Vec::new(),
            message: None,
            selected: None,
            choosing: None,
            scan_read: Default::default(),
        }
    }

    /// Returns true when the library changed (so the caller saves it).
    pub fn ui(&mut self, ui: &mut egui::Ui, lib: &mut SourcebookLibrary, lang: &Language) -> bool {
        let mut changed = self.poll(ui, lib);

        ui.horizontal(|ui| {
            crate::workspace::widgets::form_label(ui, &lang.tr("PDF viewer"));
            // The command line, with the viewers found installed as presets.
            // (Looked up once: finding them searches the PATH.)
            let presets: Vec<(String, String)> = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(egui::Id::new("installed_pdf_viewers"), || sources::installed_viewers().iter().map(|v| (v.template.to_owned(), v.name.to_owned())).collect::<Vec<(String, String)>>()).clone()
            });
            changed |= crate::workspace::widgets::preset_input(ui, "viewer_preset", &mut lib.viewer, &presets, &lang.tr("Choose…"), 400.0).changed();
        });
        ui.weak(lang.tr("Empty: your system's PDF app (at the page when it is a browser, SumatraPDF, Acrobat or a viewer listed under Choose…). In a command, {page} and {path} are replaced, and {url} is the book as a link for browsers (with #page)."));
        ui.add_space(8.0);
        ui.label(widgets::overline(&lang.tr("Books of the game"), &crate::theme::ws(ui)));
        self.actions_ui(ui, lib, lang);
        ui.horizontal(|ui| {
            dialog::search(ui, &mut self.filter, &lang.tr("Filter books"), 200.0);
            widgets::check(ui, &mut self.only_linked, &lang.tr("Only linked"));
            ui.weak(lang.tr_fmt("{0} of {1} linked", &[&lib.linked_count(), &self.books.len()]));
        });
        let height = (ui.available_height() - 76.0).max(160.0);
        changed |= self.books_table(ui, lib, lang, height);
        ui.add_space(8.0);
        changed |= search_only_ui(ui, lib, lang);
        changed
    }

    /// The books (filtered): code, name, page offset, PDF; Choose… and
    /// Clear as row actions. Returns true when the library changed.
    fn books_table(&mut self, ui: &mut egui::Ui, lib: &mut SourcebookLibrary, lang: &Language, height: f32) -> bool {
        use crate::workspace::table::{self, Action, Cell, Col, Edit, Event, RowData, States, Tone};
        let cols = [
            Col::name(lang.tr("Book")),
            Col::new("code", lang.tr("Code")).px(60.0).mono(),
            Col::new("offset", lang.tr("Offset")).px(84.0).num(),
            Col::new("pdf", lang.tr("PDF")).px(220.0).prio(40),
            Col::actions(56.0),
        ];
        let needle = self.filter.to_lowercase();
        let offset_tip = lang.tr("PDF page = printed page + offset");
        // (The linked ones first: those are what is worked with.)
        let mut books: Vec<_> = self.books.iter().collect();
        books.sort_by_key(|b| !lib.is_linked(&b.code));
        let rows: Vec<table::Row> = books
            .into_iter()
            .filter(|b| !self.only_linked || lib.is_linked(&b.code))
            .filter(|b| needle.is_empty() || b.name.to_lowercase().contains(&needle) || b.code.to_lowercase().contains(&needle))
            .map(|b| {
                let entry = lib.books.get(&b.code).cloned().unwrap_or_default();
                let pdf = match &entry.path {
                    Some(p) => {
                        let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                        if p.is_file() {
                            Cell::text(name).tip(p.display().to_string())
                        } else {
                            Cell::text(lang.tr_fmt("missing: {0}", &[&name])).tone(Tone::Error).tip(p.display().to_string())
                        }
                    }
                    None => Cell::text("—").tone(Tone::Muted),
                };
                let mut actions = vec![Action::new("choose", icons::FOLDER_OPEN, lang.tr("Choose…"))];
                if entry.path.is_some() {
                    actions.push(Action::new("clear", icons::X, lang.tr("Clear")));
                }
                // (No PDF, no pages to be off by.)
                let offset = if entry.path.is_none() { Cell::text("") } else { Cell::num(entry.offset.to_string(), Some(f64::from(entry.offset))).edit(Edit::Rating { value: entry.offset, min: -50, max: 50 }).tip(offset_tip.clone()) };
                table::Row::new(b.code.clone(), RowData { name: b.name.clone(), cells: vec![Cell::text(b.code.clone()), offset, pdf], selectable: true, actions, ..Default::default() })
            })
            .collect();
        let states = States { selected: self.selected.as_deref(), ..Default::default() };
        let events = table::Table::new("sourcebooks_books", &cols).height(height).flat().show(ui, &rows, &states, lang, |_, _| {});
        let mut changed = false;
        let set_offset = |lib: &mut SourcebookLibrary, code: &str, v: i32| {
            let e = lib.books.entry(code.to_owned()).or_default();
            let v = v.clamp(-50, 50);
            std::mem::replace(&mut e.offset, v) != v
        };
        for e in events {
            match e {
                Event::Select(code) => self.selected = Some(code),
                Event::SetRating(code, v) => changed |= set_offset(lib, &code, v),
                Event::Step(code, d) => {
                    let v = lib.books.get(&code).map_or(0, |b| b.offset) + d;
                    changed |= set_offset(lib, &code, v);
                }
                Event::Action(code, "choose", _) => {
                    if crate::bg::dialog(ui.ctx(), PICK_BOOK, || rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file()) {
                        self.choosing = Some(code);
                    }
                }
                Event::Action(code, "clear", _) => {
                    if let Some(e) = lib.books.get_mut(&code) {
                        if e.path.take().is_some() {
                            changed = true;
                        }
                    }
                }
                _ => {}
            }
        }
        changed
    }

    /// The first-start setup's sourcebooks step: the import and scan
    /// buttons and how many books are linked. Returns true when the
    /// library changed.
    pub fn quick_ui(&mut self, ui: &mut egui::Ui, lib: &mut SourcebookLibrary, lang: &Language) -> bool {
        let changed = self.poll(ui, lib);
        self.actions_ui(ui, lib, lang);
        ui.add_space(4.0);
        ui.label(crate::theme::strong(ui, lang.tr_fmt("{0} of {1} linked", &[&lib.linked_count(), &self.books.len()])));
        changed
    }

    /// Take what the background jobs found.
    fn poll(&mut self, ui: &mut egui::Ui, lib: &mut SourcebookLibrary) -> bool {
        let mut changed = self.poll_detect(lib);
        changed |= self.poll_scan(lib);
        if let Some(Some(dir)) = crate::bg::take::<Option<PathBuf>>(PICK_FOLDER) {
            self.start_scan(dir);
        }
        if let Some(Some(files)) = crate::bg::take::<Option<Vec<PathBuf>>>(PICK_SEARCH_ONLY) {
            for f in files {
                if !lib.search_only.contains(&f) {
                    lib.search_only.push(f);
                    changed = true;
                }
            }
        }
        if let Some(f) = crate::bg::take::<Option<PathBuf>>(PICK_BOOK) {
            if let (Some(code), Some(f)) = (self.choosing.take(), f) {
                lib.books.entry(code).or_default().path = Some(f);
                changed = true;
            }
        }
        if let Some((pfx, r)) = crate::bg::take::<(PathBuf, Result<Vec<(String, PathBuf, i32)>, String>)>(IMPORT) {
            match r {
                Ok(found) => {
                    let n = found.len();
                    for (code, path, offset) in found {
                        lib.books.insert(code, Sourcebook { path: Some(path), offset });
                    }
                    self.message = Some(format!("Imported {n} books from {}", pfx.display()));
                    changed = true;
                }
                Err(e) => self.message = Some(format!("Import failed: {e}")),
            }
        }
        if self.scan.is_some() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
        changed
    }

    /// Import from Chummer5a, scan a folder, detect offsets; progress and
    /// the last result.
    fn actions_ui(&mut self, ui: &mut egui::Ui, lib: &SourcebookLibrary, lang: &Language) {
        ui.horizontal_wrapped(|ui| {
            let importing = crate::bg::busy(IMPORT);
            for pfx in self.prefixes.clone() {
                let label = lang.tr_fmt("Import from Chummer5a ({0})", &[&prefix_label(&pfx)]);
                widgets::wrap_for(ui, widgets::button_width(ui, Some(icons::DOWNLOAD_SIMPLE), &label, 26.0));
                if ui.add_enabled_ui(!importing, |ui| widgets::button(ui, Some(icons::DOWNLOAD_SIMPLE), &label, Look::Secondary, 26.0)).inner.on_hover_text(pfx.display().to_string()).clicked() {
                    // Reading Chummer5a's settings runs on its own thread.
                    crate::bg::spawn(ui.ctx(), IMPORT, lang.tr("Importing sourcebooks…"), move || {
                        let r = sources::import_from_wine(&pfx).map_err(|e| e.to_string());
                        (pfx, r)
                    });
                }
            }
            let scanning = self.scan.is_some();
            let label = if scanning { lang.tr("Scanning…") } else { lang.tr("Scan a Folder for PDF Files…") };
            widgets::wrap_for(ui, widgets::button_width(ui, Some(icons::FOLDER_OPEN), &label, 26.0));
            if ui.add_enabled_ui(!scanning, |ui| widgets::button(ui, Some(icons::FOLDER_OPEN), &label, Look::Secondary, 26.0)).inner.clicked() {
                crate::bg::dialog(ui.ctx(), PICK_FOLDER, || rfd::FileDialog::new().pick_folder());
            }
            let can_detect = sources::can_read_pdfs();
            let busy = self.detect.is_some();
            let label = if busy { lang.tr("Detecting offsets…") } else { lang.tr("Detect page offsets") };
            widgets::wrap_for(ui, widgets::button_width(ui, None, &label, 26.0));
            let r = ui.add_enabled_ui(can_detect && !busy, |ui| widgets::button(ui, None, &label, Look::Secondary, 26.0)).inner;
            let r = if can_detect { r.on_hover_text(lang.tr("Reads each PDF to find where printed page numbers start")) } else { r.on_disabled_hover_text(lang.tr("Reading PDFs needs pdfium (tools/fetch-pdfium) or Poppler (pdftotext)")) };
            if r.clicked() {
                self.start_detect(lib);
            }
        });
        if let Some((dir, _)) = &self.scan {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(lang.tr_fmt("Scanning {0}: {1} PDF files read", &[&dir.display(), &self.scan_read.load(std::sync::atomic::Ordering::Relaxed)]));
            });
        }
        if crate::bg::busy(IMPORT) {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(lang.tr("Importing sourcebooks…"));
            });
        }
        if let Some(m) = &self.message {
            ui.label(m);
        }
        if !self.unmatched.is_empty() {
            egui::CollapsingHeader::new(lang.tr_fmt("{0} PDF files not linked", &[&self.unmatched.len()])).id_salt("scan_unmatched").show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("scan_unmatched_list").max_height(160.0).show(ui, |ui| {
                    for (path, why) in &self.unmatched {
                        ui.horizontal(|ui| {
                            ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                            ui.weak(unmatched_reason(why, lang));
                        });
                    }
                });
            });
        }
        if self.detect.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(lang.tr_fmt("{0} books left", &[&self.detect_pending]));
            });
            ui.ctx().request_repaint();
        }
    }

    fn start_scan(&mut self, dir: PathBuf) {
        let books = self.books.clone();
        let (tx, rx) = mpsc::channel();
        let folder = dir.clone();
        let read = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        self.scan_read = read.clone();
        std::thread::spawn(move || {
            let pages = |p: &std::path::Path, n: usize| {
                read.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                sources::pdf_pages(p, n)
            };
            let _ = tx.send(sources::scan(&folder, &books, pages));
        });
        self.scan = Some((dir, rx));
        self.unmatched.clear();
        self.message = None;
    }

    fn poll_scan(&mut self, lib: &mut SourcebookLibrary) -> bool {
        let Some((dir, rx)) = &self.scan else { return false };
        let res = match rx.try_recv() {
            Ok(res) => res,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => sources::ScanResult::default(),
        };
        let mut added = 0;
        for f in res.found {
            let e = lib.books.entry(f.code).or_default();
            if e.path.is_none() {
                e.path = Some(f.path);
                if let Some(off) = f.offset {
                    e.offset = off;
                }
                added += 1;
            }
        }
        self.message = Some(format!("Linked {added} more books from {}", dir.display()));
        self.unmatched = res.unmatched;
        self.scan = None;
        added > 0
    }

    fn start_detect(&mut self, lib: &SourcebookLibrary) {
        let jobs: Vec<(BookInfo, PathBuf)> = self
            .books
            .iter()
            .filter_map(|b| {
                let p = lib.books.get(&b.code)?.path.clone()?;
                (p.is_file() && b.match_text.is_some()).then(|| (b.clone(), p))
            })
            .collect();
        let (tx, rx) = mpsc::channel();
        self.detect_pending = jobs.len();
        std::thread::spawn(move || {
            for (b, p) in jobs {
                let off = sources::detect_offset(&p, &b);
                if tx.send((b.code, off)).is_err() {
                    return;
                }
            }
        });
        self.detect = Some(rx);
        self.message = None;
    }

    fn poll_detect(&mut self, lib: &mut SourcebookLibrary) -> bool {
        let Some(rx) = &self.detect else { return false };
        let mut changed = false;
        let mut found = 0;
        loop {
            match rx.try_recv() {
                Ok((code, off)) => {
                    self.detect_pending = self.detect_pending.saturating_sub(1);
                    if let (Some(off), Some(e)) = (off, lib.books.get_mut(&code)) {
                        if e.offset != off {
                            e.offset = off;
                            changed = true;
                        }
                        found += 1;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.detect = None;
                    self.message = Some("Offset detection finished.".into());
                    break;
                }
            }
        }
        if found > 0 {
            self.message = Some(format!("Found offsets for {found} more books…"));
        }
        changed
    }
}

/// Short name for a Wine prefix: "Steam 12345" for Proton, else the folder.
/// PDFs that are no book of the game data, only searched (Ctrl+K and
/// the books search): the list, each with its ×, and the button that
/// adds more. Returns true when the library changed.
fn search_only_ui(ui: &mut egui::Ui, lib: &mut SourcebookLibrary, lang: &Language) -> bool {
    let ws = crate::theme::ws(ui);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(widgets::overline(&lang.tr("Other PDFs"), &ws));
        ui.label(egui::RichText::new(lang.tr("Errata, older editions, your own notes: searched with the books, not linked to the game data.")).size(11.5).color(ws.muted));
    });
    let mut gone = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        for (i, p) in lib.search_only.iter().enumerate() {
            let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let ink = if p.is_file() { ws.text } else { ws.error };
            egui::Frame::new().fill(ws.well).stroke(egui::Stroke::new(1.0_f32, ws.control)).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin { left: 10, right: 4, top: 2, bottom: 2 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(icons::icon(icons::FILE_PDF, 13.0, ws.muted));
                    ui.label(egui::RichText::new(name).size(12.0).color(ink)).on_hover_text(p.display().to_string());
                    if widgets::icon_button(ui, icons::X, 22.0).on_hover_text(lang.tr("Stop searching this PDF")).clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if widgets::button(ui, Some(icons::PLUS), &lang.tr("Add PDFs to search…"), Look::Secondary, 26.0).clicked() {
            crate::bg::dialog(ui.ctx(), PICK_SEARCH_ONLY, || rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_files());
        }
    });
    if let Some(i) = gone {
        lib.search_only.remove(i);
        changed = true;
    }
    changed
}

fn prefix_label(p: &std::path::Path) -> String {
    if p.file_name().is_some_and(|f| f == "pfx") {
        if let Some(app) = p.parent().and_then(|a| a.file_name()) {
            return format!("Steam/Proton {}", app.to_string_lossy());
        }
    }
    p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

fn unmatched_reason(why: &sources::Unmatched, lang: &Language) -> String {
    match why {
        sources::Unmatched::OtherEdition => lang.tr("another edition"),
        sources::Unmatched::Errata => lang.tr("errata or FAQ with no book of its own"),
        sources::Unmatched::Duplicate(code) => lang.tr_fmt("another file is already linked to {0}", &[code]),
        sources::Unmatched::NoBook => lang.tr("no book in Chummer's data"),
    }
}
