//! Sourcebook PDF settings window and clickable source references.

use std::path::PathBuf;
use std::sync::mpsc;

use chummer_core::data::DataStore;
use chummer_core::lang::Language;
use chummer_core::sources::{self, BookInfo, SourceRef, Sourcebook, SourcebookLibrary};
use eframe::egui::{self, RichText};

pub type Status = Option<(String, bool)>;

/// A small "📖 SR5 p. 143" link. Opens the PDF, or reports why it cannot.
pub fn source_link(ui: &mut egui::Ui, lib: &SourcebookLibrary, lang: &Language, r: Option<SourceRef>, status: &mut Status) {
    let Some(r) = r else { return };
    let linked = lib.is_linked(&r.book);
    let text = RichText::new(format!("{} {r}", crate::theme::glyph(crate::theme::glyph("📖")))).small();
    let text = if linked { text } else { text.weak() };
    let hover = if linked { lang.tr("Open the sourcebook at this page") } else { lang.tr("No PDF linked for this book — Tools → Sourcebooks") };
    if ui.add(egui::Button::new(text).frame(false)).on_hover_text(hover).clicked() {
        open(lib, &r, status);
    }
}

/// Compact icon-only variant for table rows.
pub fn source_icon(ui: &mut egui::Ui, lib: &SourcebookLibrary, r: Option<SourceRef>, status: &mut Status) {
    let Some(r) = r else {
        ui.label("");
        return;
    };
    let linked = lib.is_linked(&r.book);
    let icon = if linked { RichText::new(crate::theme::glyph("📖")) } else { RichText::new(crate::theme::glyph("📖")).weak() };
    if ui.add(egui::Button::new(icon).frame(false)).on_hover_text(format!("{r}")).clicked() {
        open(lib, &r, status);
    }
}

pub fn open(lib: &SourcebookLibrary, r: &SourceRef, status: &mut Status) {
    *status = Some(match lib.open(r) {
        Ok(()) => (format!("Opening {r}"), false),
        Err(e) => (e.to_string(), true),
    });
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
    /// The book whose PDF is being picked (`bg` dialog).
    choosing: Option<String>,
    /// PDF files the running scan has read (progress).
    scan_read: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

/// The file dialogs of the Sourcebooks window (`bg`).
const PICK_FOLDER: &str = "dialog:pdf-folder";
const PICK_BOOK: &str = "dialog:pdf-book";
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
            choosing: None,
            scan_read: Default::default(),
        }
    }

    /// Returns true when the library changed (so the caller saves it).
    pub fn ui(&mut self, ui: &mut egui::Ui, lib: &mut SourcebookLibrary, lang: &Language) -> bool {
        let mut changed = self.poll(ui, lib);

        ui.horizontal(|ui| {
            ui.label(lang.tr("PDF viewer"));
            // The command line, with the viewers found installed as presets.
            // (Looked up once: finding them searches the PATH.)
            let presets: Vec<(String, String)> = ui.data_mut(|d| {
                d.get_temp_mut_or_insert_with(egui::Id::new("installed_pdf_viewers"), || sources::installed_viewers().iter().map(|v| (v.template.to_owned(), v.name.to_owned())).collect::<Vec<(String, String)>>()).clone()
            });
            changed |= crate::workspace::widgets::preset_input(ui, "viewer_preset", &mut lib.viewer, &presets, &lang.tr("Choose…"), 400.0).changed();
        });
        ui.weak(lang.tr("Empty: your system's PDF app (at the page when it is a browser, SumatraPDF, Acrobat or a viewer listed under Choose…). In a command, {page} and {path} are replaced, and {url} is the book as a link for browsers (with #page). Chummer5a's {localpath} also works."));
        ui.separator();
        self.actions_ui(ui, lib, lang);
        ui.separator();

        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(lang.tr("Filter books")).desired_width(200.0));
            ui.checkbox(&mut self.only_linked, lang.tr("Only linked"));
            ui.weak(lang.tr_fmt("{0} of {1} linked", &[&lib.linked_count(), &self.books.len()]));
        });
        let needle = self.filter.to_lowercase();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("books").striped(true).num_columns(5).spacing([12.0, 4.0]).show(ui, |ui| {
                for h in lang.tr_all(["Code", "Book", "Offset", "PDF", ""]) {
                    ui.strong(h);
                }
                ui.end_row();
                for b in &self.books {
                    let linked = lib.is_linked(&b.code);
                    if (self.only_linked && !linked)
                        || (!needle.is_empty() && !b.name.to_lowercase().contains(&needle) && !b.code.to_lowercase().contains(&needle))
                    {
                        continue;
                    }
                    ui.monospace(&b.code);
                    ui.label(&b.name);
                    let entry = lib.books.entry(b.code.clone()).or_default();
                    changed |= ui.add(egui::DragValue::new(&mut entry.offset).range(-50..=50)).on_hover_text(lang.tr("PDF page = printed page + offset")).changed();
                    match &entry.path {
                        Some(p) => {
                            let name = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                            if p.is_file() {
                                ui.label(name).on_hover_text(p.display().to_string());
                            } else {
                                ui.colored_label(ui.visuals().error_fg_color, lang.tr_fmt("missing: {0}", &[&name])).on_hover_text(p.display().to_string());
                            }
                        }
                        None => {
                            ui.weak("—");
                        }
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button(lang.tr("Choose…")).clicked() && crate::bg::dialog(ui.ctx(), PICK_BOOK, || rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file()) {
                            self.choosing = Some(b.code.clone());
                        }
                        if entry.path.is_some()
                            && ui.small_button(lang.tr("Clear")).clicked() {
                                entry.path = None;
                                changed = true;
                            }
                    });
                    ui.end_row();
                }
            });
        });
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
                if ui.add_enabled(!importing, egui::Button::new(lang.tr_fmt("Import from Chummer5a ({0})", &[&prefix_label(&pfx)]))).on_hover_text(pfx.display().to_string()).clicked() {
                    // Reading Chummer5a's settings runs on its own thread.
                    crate::bg::spawn(ui.ctx(), IMPORT, lang.tr("Importing sourcebooks…"), move || {
                        let r = sources::import_from_wine(&pfx).map_err(|e| e.to_string());
                        (pfx, r)
                    });
                }
            }
            let scanning = self.scan.is_some();
            let label = if scanning { lang.tr("Scanning…") } else { lang.tr("Scan a Folder for PDF Files…") };
            if ui.add_enabled(!scanning, egui::Button::new(label)).clicked() {
                crate::bg::dialog(ui.ctx(), PICK_FOLDER, || rfd::FileDialog::new().pick_folder());
            }
            let can_detect = sources::which("pdftotext").is_some();
            let busy = self.detect.is_some();
            let r = ui.add_enabled(can_detect && !busy, egui::Button::new(if busy { lang.tr("Detecting offsets…") } else { lang.tr("Detect page offsets") }));
            let r = if can_detect { r.on_hover_text(lang.tr("Reads each PDF with pdftotext to find where printed page numbers start")) } else { r.on_disabled_hover_text(lang.tr("Install poppler (pdftotext) to detect offsets")) };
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
