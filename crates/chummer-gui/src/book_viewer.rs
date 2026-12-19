//! The Book pane: a sourcebook PDF beside the current screen, drawn by
//! pdfium (`chummer_core::knowledge::pdfium`).
//!
//! Pages render on a thread of their own at the width shown (the pages
//! in view first, then one either side), into a small cache of textures;
//! while a sharper picture is on its way the one there is scaled, so
//! nothing jumps. The pane has the book's bookmarks, a printed-page box,
//! zoom (fit width, Ctrl+wheel), search in the book (through the books
//! index) with the hits marked on the page from pdfium's character
//! boxes, and text selection: Copy, and "Make an entry from selection"
//! for the knowledge base (or the Gaps queue's record).
//!
//! Without pdfium the app's book links open the external viewer, as
//! before (`pdf_ui::open`).

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use chummer_core::knowledge::pdfium::{self, Glyph, Picture};
use chummer_core::lang::Language;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Stroke};

use crate::knowledge_ui::Find;
use crate::theme;
use crate::workspace::widgets::{self, Look};
use crate::workspace::icons;

/// What to show: a PDF at a page, for a record, with words to mark.
#[derive(Debug, Clone, Default)]
pub struct Show {
    pub path: PathBuf,
    /// The book code ("SR5"; a search-only PDF: "~name"); its page
    /// offset (PDF page = printed + offset).
    pub book: String,
    pub offset: i32,
    pub pdf_page: u32,
    /// Words to find and mark (a search hit).
    pub query: Option<String>,
    /// The record the page was opened for (an entry made from a
    /// selection is its).
    pub find: Option<Find>,
}

thread_local! {
    // (The UI thread's.)
    static PENDING: RefCell<Option<Show>> = const { RefCell::new(None) };
    static CONTEXT: RefCell<Option<Find>> = const { RefCell::new(None) };
}

/// Whether the pointer is over the Book pane (its Back and Forward are
/// then the book's).
pub fn hovered(ctx: &egui::Context) -> bool {
    let r: Option<Rect> = ctx.data(|d| d.get_temp(egui::Id::new(PANE_RECT)));
    r.zip(ctx.pointer_hover_pos()).is_some_and(|(r, p)| r.contains(p))
}

const PANE_RECT: &str = "book_pane_rect";

/// The window's width less the Book pane's: what the page beside it has
/// (for layouts that fold their side parts when narrow).
pub fn room(ctx: &egui::Context) -> f32 {
    let pane: Option<Rect> = ctx.data(|d| d.get_temp(egui::Id::new(PANE_RECT)));
    ctx.content_rect().width() - pane.map_or(0.0, |r| r.width())
}

/// Whether books open in the app (pdfium loads).
pub fn can_view() -> bool {
    pdfium::available()
}

/// The record the next page opened is for (a book link's popup, the
/// Gaps queue).
pub fn set_context(find: Find) {
    CONTEXT.with(|c| *c.borrow_mut() = Some(find));
}

/// Open `show` in the pane (on the next frame).
pub fn request(mut show: Show) {
    if show.find.is_none() {
        show.find = CONTEXT.with(|c| c.borrow_mut().take());
    }
    PENDING.with(|p| *p.borrow_mut() = Some(show));
}

/// A reference ("SR5 p. 168") as a [`Show`]; none when the book is not
/// linked or its PDF is gone.
pub fn show_for(lib: &SourcebookLibrary, r: &SourceRef) -> Option<Show> {
    let b = lib.books.get(&r.book)?;
    let path = b.path.clone().filter(|p| p.is_file())?;
    Some(Show { path, book: r.book.clone(), offset: b.offset, pdf_page: (r.page + b.offset).max(1) as u32, query: None, find: None })
}

// ---- The render thread ----

enum Job {
    Info(PathBuf),
    Render { path: PathBuf, page: u32, width: u32 },
    Glyphs { path: PathBuf, page: u32 },
}

enum Done {
    Info { path: PathBuf, sizes: Vec<(f32, f32)>, outline: Vec<(u32, usize, String)> },
    Failed { path: PathBuf, error: String },
    Picture { path: PathBuf, page: u32, width: u32, image: egui::ColorImage, ms: f64 },
    Glyphs { path: PathBuf, page: u32, glyphs: Vec<Glyph> },
}

/// The jobs waiting (the newest wanted first) and the results.
struct Worker {
    queue: Arc<(Mutex<VecDeque<Job>>, Condvar)>,
    done: Arc<Mutex<Vec<Done>>>,
}

impl Worker {
    fn start(ctx: &egui::Context) -> Worker {
        let queue: Arc<(Mutex<VecDeque<Job>>, Condvar)> = Arc::default();
        let done: Arc<Mutex<Vec<Done>>> = Arc::default();
        let (q, d, ctx) = (queue.clone(), done.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("book pages".into())
            .spawn(move || {
                // The open books (a few).
                let mut docs: Vec<(PathBuf, pdfium::Doc)> = Vec::new();
                loop {
                    let job = {
                        let mut g = q.0.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            if let Some(j) = g.pop_front() {
                                break j;
                            }
                            g = q.1.wait(g).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let path = match &job {
                        Job::Info(p) | Job::Render { path: p, .. } | Job::Glyphs { path: p, .. } => p.clone(),
                    };
                    if !docs.iter().any(|(p, _)| *p == path) {
                        match pdfium::Doc::open(&path) {
                            Ok(doc) => {
                                docs.insert(0, (path.clone(), doc));
                                docs.truncate(3);
                            }
                            Err(error) => {
                                d.lock().unwrap_or_else(|e| e.into_inner()).push(Done::Failed { path, error });
                                ctx.request_repaint();
                                continue;
                            }
                        }
                    }
                    let Some((_, doc)) = docs.iter().find(|(p, _)| *p == path) else { continue };
                    let out = match job {
                        Job::Info(path) => Done::Info { sizes: doc.sizes(), outline: doc.outline(), path },
                        Job::Render { path, page, width } => {
                            let t = std::time::Instant::now();
                            match doc.render(page, width) {
                                // (The image made here, not on the UI thread.)
                                Ok(p) => Done::Picture { path, page, width, image: image_of(&p), ms: t.elapsed().as_secs_f64() * 1000.0 },
                                Err(error) => Done::Failed { path, error },
                            }
                        }
                        Job::Glyphs { path, page } => Done::Glyphs { glyphs: doc.glyphs(page), path, page },
                    };
                    d.lock().unwrap_or_else(|e| e.into_inner()).push(out);
                    ctx.request_repaint();
                }
            })
            .expect("a thread");
        Worker { queue, done }
    }

    fn push(&self, job: Job) {
        self.queue.0.lock().unwrap_or_else(|e| e.into_inner()).push_back(job);
        self.queue.1.notify_one();
    }

    /// The pages wanted now, in order: renders not started that are no
    /// longer wanted are dropped (returned: (page, width)).
    fn want(&self, jobs: Vec<Job>) -> Vec<(u32, u32)> {
        let mut q = self.queue.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut dropped = Vec::new();
        q.retain(|j| match j {
            Job::Render { page, width, .. } => {
                dropped.push((*page, *width));
                false
            }
            _ => true,
        });
        for j in jobs.into_iter().rev() {
            q.push_front(j);
        }
        self.queue.1.notify_one();
        dropped
    }

    fn take(&self) -> Vec<Done> {
        std::mem::take(&mut *self.done.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

// ---- The pane ----

/// A rendered page: its texture and the width it was rendered at.
struct Tex {
    width: u32,
    tex: egui::TextureHandle,
    used: u64,
}

/// Selected characters of a page: the glyph indices, from and to.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Selection {
    page: u32,
    from: usize,
    to: usize,
}

/// gui.ini: the bookmarks shown or folded, as the user left them.
const OUTLINE_KEY: &str = "book_outline";

/// Pages kept as textures, and their pictures' bytes at most.
const TEXTURES: usize = 16;
const TEXTURE_BYTES: usize = 160 << 20;

fn image_of(p: &Picture) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba)
}
/// Room between pages (points).
const GAP: f32 = 10.0;

#[derive(Default)]
pub struct BookViewer {
    pub open: bool,
    show: Show,
    worker: Option<Worker>,
    /// Page sizes in points; the bookmarks.
    sizes: Vec<(f32, f32)>,
    outline: Vec<(u32, usize, String)>,
    error: Option<String>,
    textures: HashMap<u32, Tex>,
    /// Asked for and not back yet: (page, width).
    rendering: Vec<(u32, u32)>,
    glyphs: HashMap<u32, Vec<Glyph>>,
    glyphs_asked: Vec<u32>,
    frame: u64,
    /// 1: the page fills the width.
    zoom: f32,
    show_outline: bool,
    /// The user's choice for the bookmarks (saved); none: shown when the
    /// pane is wide.
    outline_pref: Option<Option<bool>>,
    /// Back and forward: (the book, its PDF page).
    back: Vec<(Show, u32)>,
    forward: Vec<(Show, u32)>,
    /// Jump to this page (PDF page) on the next frame, and the scroll
    /// animation's start.
    jump: Option<u32>,
    scroll: Option<(f32, f32, f64)>,
    page_box: String,
    current: u32,
    /// Search in the book: the text, the pages with it, the one shown.
    search: String,
    hits: Vec<u32>,
    hit: usize,
    searched: String,
    selection: Option<Selection>,
    /// Render timings (ms), for the trace.
    pub timings: Vec<f64>,
    /// The longest a picture took to become a texture (ms).
    upload_ms: f64,
    /// The page jumped to: the current one while it is in view and the
    /// user has not scrolled (the last pages cannot reach the top).
    pinned: Option<u32>,
    /// Where each page shown was drawn, and its points-to-screen scale.
    drawn: HashMap<u32, (Rect, f32)>,
}

impl BookViewer {
    fn open_show(&mut self, ctx: &egui::Context, show: Show) {
        // Where we were, for Back.
        if self.open && !self.show.path.as_os_str().is_empty() {
            self.back.push((self.show.clone(), self.current.max(1)));
            self.forward.clear();
        }
        self.open_place(ctx, show);
    }

    /// Show a place (no history).
    fn open_place(&mut self, ctx: &egui::Context, show: Show) {
        let same = self.show.path == show.path;
        let worker = self.worker.get_or_insert_with(|| Worker::start(ctx));
        if !same {
            worker.push(Job::Info(show.path.clone()));
            self.sizes.clear();
            self.outline.clear();
            self.textures.clear();
            self.rendering.clear();
            self.glyphs.clear();
            self.glyphs_asked.clear();
            self.error = None;
            self.selection = None;
            self.zoom = 1.0;
        }
        self.search = show.query.clone().unwrap_or_default();
        self.searched.clear();
        self.jump = Some(show.pdf_page.max(1));
        self.show = show;
        self.open = true;
    }

    fn take_done(&mut self, ctx: &egui::Context) {
        let Some(w) = &self.worker else { return };
        for d in w.take() {
            match d {
                Done::Info { path, sizes, outline } if path == self.show.path => {
                    self.sizes = sizes;
                    self.outline = outline;
                }
                Done::Failed { path, error } if path == self.show.path => self.error = Some(error),
                Done::Picture { path, page, width, image, ms } if path == self.show.path => {
                    self.rendering.retain(|r| *r != (page, width));
                    self.timings.push(ms);
                    let t = std::time::Instant::now();
                    let tex = ctx.load_texture(format!("book page {page}"), image, egui::TextureOptions::LINEAR);
                    self.upload_ms = self.upload_ms.max(t.elapsed().as_secs_f64() * 1000.0);
                    self.textures.insert(page, Tex { width, tex, used: self.frame });
                    // At most 16 pages and about 160 MB of pictures.
                    let bytes = |t: &HashMap<u32, Tex>| t.values().map(|x| x.tex.size()[0] * x.tex.size()[1] * 4).sum::<usize>();
                    while self.textures.len() > 1 && (self.textures.len() > TEXTURES || bytes(&self.textures) > TEXTURE_BYTES) {
                        let Some(old) = self.textures.iter().filter(|(p, _)| **p != page).min_by_key(|(_, t)| t.used).map(|(p, _)| *p) else { break };
                        self.textures.remove(&old);
                    }
                }
                Done::Glyphs { path, page, glyphs } if path == self.show.path => {
                    self.glyphs.insert(page, glyphs);
                }
                _ => {}
            }
        }
    }

    fn printed(&self, pdf_page: u32) -> i32 {
        pdf_page as i32 - if self.show.book.starts_with('~') { 0 } else { self.show.offset }
    }

    fn label(&self) -> String {
        match self.show.book.strip_prefix('~') {
            Some(name) => name.to_owned(),
            None => self.show.book.clone(),
        }
    }

    /// The pane, at the right of the window (call before the page's own
    /// panels). Returns a page to open in the external viewer.
    pub fn pane(&mut self, ctx: &egui::Context, lang: &Language, lib: &SourcebookLibrary, status: &mut crate::pdf_ui::Status) {
        if let Some(show) = PENDING.with(|p| p.borrow_mut().take()) {
            self.open_show(ctx, show);
        }
        if !self.open {
            ctx.data_mut(|d| d.remove::<Rect>(egui::Id::new(PANE_RECT)));
            return;
        }
        self.frame += 1;
        self.take_done(ctx);
        let ws = theme::current(ctx).ws;
        let screen = ctx.content_rect();
        egui::SidePanel::right("book_pane")
            .default_width((screen.width() * 0.38).clamp(380.0, 720.0))
            .min_width(340.0)
            .max_width((screen.width() - 360.0).max(360.0))
            .resizable(true)
            .frame(egui::Frame::new().fill(ws.chrome).stroke(Stroke::new(1.0_f32, ws.divider)))
            .show(ctx, |ui| {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(PANE_RECT), ui.max_rect()));
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                self.header(ui, lang, lib, status);
                let line = ui.available_rect_before_wrap();
                ui.painter().hline(line.x_range(), line.top(), Stroke::new(1.0_f32, ws.divider));
                if let Some(e) = &self.error {
                    widgets::empty_state(ui, icons::WARNING, &lang.tr("This PDF cannot be shown"), e);
                    return;
                }
                if self.sizes.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(18.0)));
                    return;
                }
                // The bookmarks: the user's choice, else shown when the
                // pane has room for them.
                let pref = *self.outline_pref.get_or_insert_with(|| if cfg!(test) { None } else { crate::theme::load_value(OUTLINE_KEY) }.map(|v| v == "on"));
                self.show_outline = !self.outline.is_empty() && pref.unwrap_or(ui.available_width() >= 620.0);
                ui.horizontal_top(|ui| {
                    if self.show_outline {
                        self.outline_ui(ui, lang);
                    }
                    self.pages_ui(ui, lang, lib);
                });
            });
    }

    fn header(&mut self, ui: &mut egui::Ui, lang: &Language, lib: &SourcebookLibrary, status: &mut crate::pdf_ui::Status) {
        let ws = theme::ws(ui);
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 6, top: 6, bottom: 6 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(icons::icon(icons::BOOK_OPEN, 15.0, ws.accent));
                ui.label(RichText::new(self.label()).font(widgets::bold(13.5)).color(ws.text));
                if let Some(f) = &self.show.find {
                    ui.label(RichText::new(&f.name).size(12.0).color(ws.muted));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, icons::X, 24.0).on_hover_text(lang.tr("Close the book")).clicked() {
                        self.open = false;
                    }
                    let more = widgets::icon_button(ui, icons::DOTS_THREE, 24.0).on_hover_text(lang.tr("More"));
                    egui::Popup::menu(&more).show(|ui| {
                        if ui.button(lang.tr("Open in the PDF viewer")).clicked() {
                            *status = Some(match lib.open_page(&self.show.path, self.current.max(1) as i32) {
                                Ok(()) => (format!("Opening {} p. {}", self.label(), self.printed(self.current)), false),
                                Err(e) => (e.to_string(), true),
                            });
                            ui.close();
                        }
                    });
                });
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                // Back and forward (Alt+←/→).
                // (The mouse's side buttons too, over the pane.)
                let over = hovered(ui.ctx());
                let (alt_l, alt_r) = ui.input_mut(|i| {
                    (
                        (over && i.pointer.button_pressed(egui::PointerButton::Extra1)) || i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft),
                        (over && i.pointer.button_pressed(egui::PointerButton::Extra2)) || i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight),
                    )
                });
                let b = ui.add_enabled_ui(!self.back.is_empty(), |ui| widgets::icon_button(ui, icons::ARROW_LEFT, 24.0)).inner.on_hover_text(lang.tr("Back (Alt+←)"));
                if (b.clicked() || alt_l) && !self.back.is_empty() {
                    self.step(ui.ctx(), true);
                }
                let f = ui.add_enabled_ui(!self.forward.is_empty(), |ui| widgets::icon_button(ui, icons::ARROW_RIGHT, 24.0)).inner.on_hover_text(lang.tr("Forward (Alt+→)"));
                if (f.clicked() || alt_r) && !self.forward.is_empty() {
                    self.step(ui.ctx(), false);
                }
                if widgets::icon_toggle(ui, icons::LIST_BULLETS, self.show_outline, 26.0).on_hover_text(lang.tr("Bookmarks")).clicked() {
                    let on = !self.show_outline;
                    self.outline_pref = Some(Some(on));
                    if !cfg!(test) {
                        let _ = crate::theme::save_value(OUTLINE_KEY, if on { "on" } else { "off" });
                    }
                }
                ui.add_space(4.0);
                // The printed page; Enter goes there.
                ui.label(RichText::new(lang.tr("p.")).size(12.0).color(ws.muted));
                let r = ui.add(egui::TextEdit::singleline(&mut self.page_box).desired_width(38.0).horizontal_align(egui::Align::Center).id(egui::Id::new("book_page_box")));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Ok(p) = self.page_box.trim().parse::<i32>() {
                        let pdf = (p + if self.show.book.starts_with('~') { 0 } else { self.show.offset }).clamp(1, self.sizes.len().max(1) as i32);
                        self.go(pdf as u32);
                    }
                }
                if !r.has_focus() {
                    self.page_box = self.printed(self.current.max(1)).to_string();
                }
                ui.label(RichText::new(lang.tr_fmt("of {0}", &[&self.printed(self.sizes.len() as u32)])).size(12.0).color(ws.muted));
                ui.add_space(6.0);
                if widgets::icon_button(ui, icons::MAGNIFYING_GLASS_MINUS, 24.0).on_hover_text(lang.tr("Zoom out")).clicked() {
                    self.zoom = (self.zoom / 1.25).max(0.4);
                }
                if widgets::button(ui, None, &format!("{:.0}%", self.zoom * 100.0), Look::Ghost, 24.0).on_hover_text(lang.tr("Fit the width")).clicked() {
                    self.zoom = 1.0;
                }
                if widgets::icon_button(ui, icons::MAGNIFYING_GLASS_PLUS, 24.0).on_hover_text(lang.tr("Zoom in (Ctrl+wheel)")).clicked() {
                    self.zoom = (self.zoom * 1.25).min(4.0);
                }
                ui.add_space(6.0);
                // Search in the book (the books index), hits in turn.
                let r = crate::workspace::dialog::search(ui, &mut self.search, &lang.tr("Find in this book"), (ui.available_width() - 90.0).max(80.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if self.search.trim() != self.searched {
                    self.searched = self.search.trim().to_owned();
                    self.hits = crate::books_ui::search(&self.searched, std::slice::from_ref(&self.show.book), 400).into_iter().map(|h| h.pdf_page as u32).collect();
                    self.hits.sort_unstable();
                    self.hits.dedup();
                    // From the page shown on.
                    self.hit = self.hits.iter().position(|p| *p >= self.show.pdf_page.max(self.current)).unwrap_or(0);
                    if enter || self.show.query.is_some() {
                        self.show.query = None;
                    } else if let Some(p) = self.hits.get(self.hit) {
                        if self.searched.chars().count() >= 3 && *p != self.current {
                            self.jump = Some(*p);
                        }
                    }
                }
                let f3 = ui.input(|i| i.key_pressed(egui::Key::F3));
                if !self.hits.is_empty() {
                    if widgets::icon_button(ui, icons::CARET_UP, 22.0).on_hover_text(lang.tr("Previous hit")).clicked() {
                        self.hit = (self.hit + self.hits.len() - 1) % self.hits.len();
                        self.go(self.hits[self.hit]);
                    }
                    if widgets::icon_button(ui, icons::CARET_DOWN, 22.0).on_hover_text(lang.tr("Next hit (F3, Enter)")).clicked() || f3 || enter {
                        self.hit = (self.hit + 1) % self.hits.len();
                        self.go(self.hits[self.hit]);
                    }
                    ui.label(RichText::new(format!("{}/{}", self.hit + 1, self.hits.len())).size(11.5).color(ws.muted));
                } else if self.searched.chars().count() >= 3 {
                    ui.label(RichText::new(lang.tr("none")).size(11.5).color(ws.muted));
                }
            });
        });
    }

    fn outline_ui(&mut self, ui: &mut egui::Ui, lang: &Language) {
        let ws = theme::ws(ui);
        let mut go = None;
        let height = ui.available_height();
        ui.allocate_ui_with_layout(egui::vec2(210.0, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(210.0);
            egui::ScrollArea::vertical().id_salt("book_outline").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.outline.is_empty() {
                    ui.label(RichText::new(lang.tr("This PDF has no bookmarks.")).size(11.5).color(ws.muted));
                }
                // The bookmark the page shown is in.
                let here = self.outline.iter().rposition(|o| o.0 <= self.current);
                for (i, (page, depth, title)) in self.outline.iter().enumerate() {
                    if *depth > 2 {
                        continue;
                    }
                    let on = here == Some(i);
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::click());
                    if resp.hovered() || on {
                        ui.painter().rect_filled(rect, CornerRadius::same(4), if on { ws.selection } else { ws.hover });
                    }
                    let ink = if on { ws.accent } else if *depth == 0 { ws.text } else { ws.muted };
                    let font = if *depth == 0 { widgets::bold(12.0) } else { egui::FontId::proportional(12.0) };
                    let x = rect.left() + 8.0 + *depth as f32 * 12.0;
                    let g = ui.painter().layout_no_wrap(title.clone(), font, ink);
                    ui.painter().with_clip_rect(rect.shrink2(egui::vec2(4.0, 0.0))).galley(egui::pos2(x, rect.center().y - g.size().y / 2.0), g, ink);
                    if resp.on_hover_text(title).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        go = Some(*page);
                    }
                }
            });
        });
        let r = ui.available_rect_before_wrap();
        ui.painter().vline(r.left(), r.y_range(), Stroke::new(1.0_f32, ws.divider));
        if let Some(p) = go {
            self.go(p);
        }
    }

    /// Go to PDF page `p` of this book (Back returns).
    fn go(&mut self, p: u32) {
        if p != self.current {
            self.back.push((self.show.clone(), self.current.max(1)));
            self.forward.clear();
        }
        self.jump = Some(p);
    }

    /// Back (or forward) one place.
    fn step(&mut self, ctx: &egui::Context, back: bool) {
        let (from, to) = if back { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        let Some((show, page)) = from.pop() else { return };
        to.push((self.show.clone(), self.current.max(1)));
        if show.path == self.show.path {
            self.jump = Some(page);
        } else {
            let query = self.show.query.clone();
            self.open_place(ctx, Show { pdf_page: page, query, ..show });
        }
    }

    /// The pages, one under the other.
    fn pages_ui(&mut self, ui: &mut egui::Ui, lang: &Language, lib: &SourcebookLibrary) {
        let ws = theme::ws(ui);
        let avail = ui.available_size();
        let ppp = ui.ctx().pixels_per_point();
        // (Room for the scroll bar.)
        let page_w = ((avail.x - 36.0) * self.zoom).max(120.0);
        let scale = |s: (f32, f32)| page_w / s.0.max(1.0);
        // Where each page starts (points, in the scrolled content).
        let mut tops = Vec::with_capacity(self.sizes.len());
        let mut y = GAP;
        for s in &self.sizes {
            tops.push(y);
            y += s.1 * scale(*s) + GAP;
        }
        let total = y;
        // Ctrl+wheel: zoom.
        let hovered = ui.rect_contains_pointer(Rect::from_min_size(ui.cursor().min, avail));
        if hovered {
            let z = ui.input(|i| i.zoom_delta());
            if z != 1.0 {
                self.zoom = (self.zoom * z).clamp(0.4, 4.0);
            }
        }
        let now = ui.input(|i| i.time);
        let mut area = egui::ScrollArea::both().id_salt(("book_pages", &self.show.path)).auto_shrink([false, false]);
        if let Some(p) = self.jump.take() {
            let to = tops.get(p.saturating_sub(1) as usize).copied().unwrap_or(0.0) - GAP;
            let from = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("book_offset"))).unwrap_or(0.0);
            self.current = p;
            self.pinned = Some(p);
            // A short glide to a page near by; a far one is there at once.
            self.scroll = if (to - from).abs() < avail.y * 6.0 { Some((from, to, now)) } else { Some((to, to, now - 1.0)) };
        }
        if let Some((from, to, at)) = self.scroll {
            let t = ((now - at) / 0.28).clamp(0.0, 1.0) as f32;
            let e = 1.0 - (1.0 - t).powi(3);
            area = area.vertical_scroll_offset(from + (to - from) * e);
            if t < 1.0 {
                ui.ctx().request_repaint();
            } else {
                self.scroll = None;
            }
        }
        let mut wanted: Vec<(u32, u32)> = Vec::new();
        let mut glyphs_wanted: Vec<u32> = Vec::new();
        let marks = self.mark_words();
        let mut copy: Option<String> = None;
        let mut make: Option<String> = None;
        // A "(see p. N)" clicked: (book or none for this one, printed page).
        let mut follow: Option<(Option<String>, i32)> = None;
        let out = area.show_viewport(ui, |ui, vp| {
            ui.set_min_size(egui::vec2(page_w + 24.0, total));
            let origin = ui.max_rect().min;
            let x = 12.0;
            let focus = vp.top() + vp.height() * 0.3;
            for (i, s) in self.sizes.iter().enumerate() {
                let n = i as u32 + 1;
                let top = tops[i];
                let h = s.1 * scale(*s);
                if top <= focus && focus < top + h + GAP {
                    self.current = n;
                }
                // In view, or one either side.
                let near = top + h >= vp.top() - avail.y && top <= vp.bottom() + avail.y;
                if !near {
                    continue;
                }
                let px = ((page_w * ppp) / 128.0).ceil() as u32 * 128;
                let px = px.clamp(256, 3200);
                let visible = top + h >= vp.top() && top <= vp.bottom();
                if self.textures.get(&n).is_none_or(|t| t.width != px) && !self.rendering.contains(&(n, px)) {
                    if visible {
                        wanted.insert(0, (n, px));
                    } else {
                        wanted.push((n, px));
                    }
                }
                if !visible {
                    continue;
                }
                let rect = Rect::from_min_size(origin + egui::vec2(x, top), egui::vec2(page_w, h));
                let painter = ui.painter();
                painter.rect_filled(rect.translate(egui::vec2(0.0, 2.0)).expand(1.0), CornerRadius::same(2), Color32::from_black_alpha(40));
                match self.textures.get_mut(&n) {
                    Some(t) => {
                        t.used = self.frame;
                        painter.image(t.tex.id(), rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(rect, CornerRadius::same(2), Color32::from_gray(250));
                        painter.text(rect.center(), egui::Align2::CENTER_CENTER, format!("{}", self.printed(n)), egui::FontId::proportional(28.0), Color32::from_gray(200));
                    }
                }
                // Marks and selection need the characters (of the pages in
                // view).
                let resp = ui.interact(rect, ui.id().with(("book page", n)), Sense::click_and_drag());
                if !self.glyphs.contains_key(&n) && !self.glyphs_asked.contains(&n) {
                    glyphs_wanted.push(n);
                }
                let k = page_w / s.0.max(1.0);
                self.drawn.insert(n, (rect, k));
                let to_screen = |g: &Glyph| Rect::from_min_max(rect.min + egui::vec2(g.left * k, g.top * k), rect.min + egui::vec2(g.right * k, g.bottom * k));
                if let Some(gs) = self.glyphs.get(&n) {
                    // Page references: a link on hover, a click goes there.
                    let pointer = ui.input(|i| i.pointer.hover_pos());
                    for r in page_refs(gs) {
                        let rects = line_rects(&gs[r.from..r.to], &to_screen);
                        let over = pointer.is_some_and(|p| rects.iter().any(|x| x.expand(1.0).contains(p)));
                        let book_ok = r.book.as_ref().is_none_or(|b| lib.is_linked(b) || *b == self.show.book);
                        if over && book_ok {
                            for x in &rects {
                                ui.painter().hline(x.x_range(), x.bottom(), Stroke::new(1.5_f32, ws.accent));
                            }
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            if resp.clicked() {
                                follow = Some((r.book.clone().filter(|b| *b != self.show.book), r.page));
                            }
                        }
                    }
                    for (a, b) in find_words(gs, &marks) {
                        for r in line_rects(&gs[a..b], &to_screen) {
                            // A marker's yellow: the page stays as printed, so the
                            // mark is the same in both themes.
                            ui.painter().rect_filled(r.expand(1.0), CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 214, 0, 90));
                        }
                    }
                    // Selection: press, drag, release.
                    let at = |pos: egui::Pos2| nearest(gs, (pos - rect.min) / k);
                    if resp.drag_started() {
                        if let Some(p) = resp.interact_pointer_pos().and_then(at) {
                            self.selection = Some(Selection { page: n, from: p, to: p });
                        }
                    } else if resp.dragged() {
                        if let (Some(sel), Some(p)) = (self.selection.as_mut(), resp.interact_pointer_pos().and_then(at)) {
                            if sel.page == n {
                                sel.to = p;
                            }
                        }
                    } else if resp.clicked() && follow.is_none() {
                        self.selection = None;
                    }
                    if resp.hovered() && gs.iter().any(|g| to_screen(g).contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default()))) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                    }
                    if let Some(sel) = self.selection.filter(|s| s.page == n) {
                        let (a, b) = (sel.from.min(sel.to), sel.from.max(sel.to) + 1);
                        let rs = line_rects(&gs[a..b.min(gs.len())], &to_screen);
                        for r in &rs {
                            ui.painter().rect_filled(r.expand(1.0), CornerRadius::ZERO, ws.primary.gamma_multiply(0.3));
                        }
                        // What to do with it, under its end.
                        if !resp.dragged() && b > a + 1 {
                            if let Some(last) = rs.last() {
                                let text = text_of(&gs[a..b.min(gs.len())]);
                                let pos = egui::pos2(last.left().max(rect.left() + 8.0), last.bottom() + 6.0);
                                egui::Area::new(egui::Id::new("book_selection_bar")).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style()).fill(ws.raised).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            if widgets::button(ui, Some(icons::COPY), &lang.tr("Copy"), Look::Ghost, 24.0).clicked() {
                                                copy = Some(text.clone());
                                            }
                                            if widgets::button(ui, Some(icons::NOTE_PENCIL), &lang.tr("Make an entry from selection"), Look::Primary, 24.0).clicked() {
                                                make = Some(text.clone());
                                            }
                                        });
                                    });
                                });
                                if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                                    copy = Some(text);
                                }
                            }
                        }
                    }
                }
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("book_offset"), out.state.offset.y));
        // Scrolled by the user: the page at the top is the current one.
        if hovered && ui.input(|i| i.smooth_scroll_delta.y != 0.0 || i.raw_scroll_delta.y != 0.0) {
            self.pinned = None;
        }
        if let Some(p) = self.pinned {
            let vp = out.inner_rect;
            if self.drawn.get(&p).is_some_and(|(r, _)| r.intersects(vp)) {
                self.current = p;
            }
        }
        if let Some(t) = copy {
            ui.ctx().copy_text(t);
        }
        match follow {
            Some((None, printed)) => {
                let pdf = (printed + if self.show.book.starts_with('~') { 0 } else { self.show.offset }).clamp(1, self.sizes.len().max(1) as i32);
                self.go(pdf as u32);
            }
            Some((Some(book), printed)) => {
                if let Some(show) = show_for(lib, &SourceRef { book, page: printed }) {
                    let ctx = ui.ctx().clone();
                    self.open_show(&ctx, show);
                }
            }
            None => {}
        }
        if let Some(text) = make {
            let source = SourceRef { book: self.show.book.clone(), page: self.printed(self.selection.map_or(self.current, |s| s.page)) };
            crate::knowledge_ui::request(ui.ctx(), crate::knowledge_ui::Request::Selection { find: self.show.find.clone(), source, text });
            self.selection = None;
        }
        // The renders wanted, those in view first.
        if let Some(w) = &self.worker {
            if !wanted.is_empty() || !glyphs_wanted.is_empty() {
                let mut jobs: Vec<Job> = wanted.iter().map(|(p, px)| Job::Render { path: self.show.path.clone(), page: *p, width: *px }).collect();
                for p in &glyphs_wanted {
                    jobs.push(Job::Glyphs { path: self.show.path.clone(), page: *p });
                }
                self.glyphs_asked.extend(glyphs_wanted.iter().copied());
                // (Renders dropped before they started are asked again
                // when their page is wanted.)
                let dropped = w.want(jobs);
                self.rendering.retain(|r| !dropped.contains(r));
                self.rendering.extend(wanted.iter().copied());
            }
        }
    }

    /// The words to mark: the search's (each of three letters or more).
    fn mark_words(&self) -> Vec<String> {
        let q = if self.searched.is_empty() { self.show.query.clone().unwrap_or_default() } else { self.searched.clone() };
        q.split_whitespace().map(|w| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()).filter(|w| w.chars().count() >= 3).collect()
    }
}

/// A page reference in a page's text: "p. 161", "(p. 165, SR5)".
#[derive(Debug, Clone, PartialEq, Eq)]
struct PageRef {
    /// The glyphs it covers.
    from: usize,
    to: usize,
    page: i32,
    book: Option<String>,
}

fn page_refs(gs: &[Glyph]) -> Vec<PageRef> {
    let chars: Vec<char> = gs.iter().map(|g| g.ch).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 3 < chars.len() {
        // "p." or "pp." at a word start.
        let start = i == 0 || !chars[i - 1].is_alphanumeric();
        let pp = chars[i] == 'p' && chars.get(i + 1) == Some(&'p');
        let dot = if pp { i + 2 } else { i + 1 };
        if !(start && chars[i] == 'p' && chars.get(dot) == Some(&'.')) {
            i += 1;
            continue;
        }
        let mut j = dot + 1;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        let digits: String = chars[j..].iter().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() || digits.len() > 4 {
            i += 1;
            continue;
        }
        let mut end = j + digits.len();
        // ", SR5" after it: that book.
        let mut book = None;
        let mut k = end;
        if chars.get(k) == Some(&',') {
            k += 1;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            let code: String = chars[k..].iter().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit()).collect();
            if (2..=6).contains(&code.len()) && code.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                book = Some(code.clone());
                end = k + code.len();
            }
        }
        out.push(PageRef { from: i, to: end, page: digits.parse().unwrap_or(1), book });
        i = end;
    }
    out
}

/// The glyph nearest to `p` (points from the page's top left), if one
/// is close.
fn nearest(gs: &[Glyph], p: egui::Vec2) -> Option<usize> {
    gs.iter()
        .enumerate()
        .filter(|(_, g)| !g.generated)
        .map(|(i, g)| {
            let dx = if p.x < g.left { g.left - p.x } else if p.x > g.right { p.x - g.right } else { 0.0 };
            let dy = if p.y < g.top { g.top - p.y } else if p.y > g.bottom { p.y - g.bottom } else { 0.0 };
            (i, dx + dy * 3.0)
        })
        .filter(|(_, d)| *d < 40.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// The runs of glyphs (start, end) that are the words, as word starts:
/// "stance" marks "stances" too.
fn find_words(gs: &[Glyph], words: &[String]) -> Vec<(usize, usize)> {
    if words.is_empty() {
        return Vec::new();
    }
    let lower: Vec<char> = gs.iter().map(|g| g.ch.to_lowercase().next().unwrap_or(g.ch)).collect();
    let mut out = Vec::new();
    for w in words {
        let w: Vec<char> = w.chars().collect();
        let mut i = 0;
        while i + w.len() <= lower.len() {
            let start = i == 0 || !lower[i - 1].is_alphanumeric();
            if start && lower[i..i + w.len()] == w[..] {
                let mut end = i + w.len();
                while end < lower.len() && lower[end].is_alphanumeric() {
                    end += 1;
                }
                out.push((i, end));
                i = end;
            } else {
                i += 1;
            }
        }
    }
    out
}

/// The glyphs' boxes merged per line.
fn line_rects(gs: &[Glyph], to_screen: &impl Fn(&Glyph) -> Rect) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    for g in gs.iter().filter(|g| !g.generated && !g.ch.is_whitespace()) {
        let r = to_screen(g);
        match out.last_mut() {
            Some(l) if (l.center().y - r.center().y).abs() < l.height().max(r.height()) * 0.5 && r.left() >= l.left() - 2.0 => *l = l.union(r),
            _ => out.push(r),
        }
    }
    out
}

/// The text of a run of glyphs: line ends as spaces, a blank line as a
/// paragraph, a word broken at a line end joined.
pub fn text_of(gs: &[Glyph]) -> String {
    let raw: String = gs.iter().map(|g| g.ch).collect();
    let raw = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    for (i, line) in raw.split('\n').enumerate() {
        let line = line.trim_end();
        if i > 0 {
            if line.is_empty() {
                out.push_str("\n\n");
                continue;
            }
            if out.ends_with('-') && line.chars().next().is_some_and(char::is_lowercase) {
                out.pop();
            } else if !out.ends_with('\n') && !out.is_empty() {
                out.push(' ');
            }
        }
        out.push_str(line.trim_start());
    }
    out.trim().to_owned()
}

/// Open `r` in the pane when pdfium is there, else in the external
/// viewer (with a note why).
pub fn open_ref(lib: &SourcebookLibrary, r: &SourceRef, status: &mut crate::pdf_ui::Status) -> bool {
    if !can_view() {
        return false;
    }
    match show_for(lib, r) {
        Some(show) => {
            request(show);
            *status = None;
            true
        }
        None => false,
    }
}

/// Open a PDF page (a search hit) in the pane; false: pdfium is missing.
pub fn open_page(path: &Path, book: &str, offset: i32, pdf_page: i32, query: &str) -> bool {
    if !can_view() || !path.is_file() {
        return false;
    }
    request(Show { path: path.to_path_buf(), book: book.to_owned(), offset, pdf_page: pdf_page.max(1) as u32, query: Some(query.to_owned()).filter(|q| !q.trim().is_empty()), find: None });
    true
}

#[cfg(test)]
impl BookViewer {
    /// Whether the page's picture and characters are there.
    pub fn ready(&self, page: u32) -> bool {
        self.textures.contains_key(&page) && self.glyphs.contains_key(&page)
    }

    /// Select the first `needle` on `page` (as a drag would).
    pub fn select(&mut self, page: u32, needle: &str) -> bool {
        let Some(gs) = self.glyphs.get(&page) else { return false };
        let text: Vec<char> = gs.iter().map(|g| g.ch).collect();
        let n: Vec<char> = needle.chars().collect();
        let Some(i) = (0..text.len().saturating_sub(n.len() - 1)).find(|&i| text[i..i + n.len()] == n[..]) else { return false };
        self.selection = Some(Selection { page, from: i, to: i + n.len() - 1 });
        true
    }

    /// The bookmarks shown or folded, as the toggle does.
    pub fn set_outline(&mut self, on: bool) {
        self.outline_pref = Some(Some(on));
    }

    pub fn current_page(&self) -> u32 {
        self.current
    }

    /// Where `needle` on `page` is on the screen.
    pub fn screen_rect(&self, page: u32, needle: &str) -> Option<Rect> {
        let (rect, k) = self.drawn.get(&page)?;
        let gs = self.glyphs.get(&page)?;
        let text: Vec<char> = gs.iter().map(|g| g.ch).collect();
        let n: Vec<char> = needle.chars().collect();
        let i = (0..text.len().saturating_sub(n.len() - 1)).find(|&i| text[i..i + n.len()] == n[..])?;
        let g = &gs[i..i + n.len()];
        let r = g.iter().map(|g| Rect::from_min_max(rect.min + egui::vec2(g.left * k, g.top * k), rect.min + egui::vec2(g.right * k, g.bottom * k))).reduce(|a, b| a.union(b))?;
        Some(r)
    }

    pub fn render_stats(&self) -> (usize, f64) {
        (self.timings.len(), self.timings.iter().sum::<f64>() / self.timings.len().max(1) as f64)
    }

    pub fn upload_max(&self) -> f64 {
        self.upload_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(ch: char, x: f32) -> Glyph {
        Glyph { ch, left: x, top: 0.0, right: x + 5.0, bottom: 10.0, size: 10.0, font: String::new(), bold: false, italic: false, color: String::new(), generated: false, baseline: 8.0, origin: x }
    }

    #[test]
    fn page_references() {
        let gs: Vec<Glyph> = "see p. 161 and (p. 165, SR5) or pp. 12-14; top. 3".chars().enumerate().map(|(i, c)| g(c, i as f32 * 5.0)).collect();
        let r = page_refs(&gs);
        assert_eq!(r.iter().map(|r| (r.page, r.book.clone())).collect::<Vec<_>>(), vec![(161, None), (165, Some("SR5".into())), (12, None)]);
        let text: String = gs[r[1].from..r[1].to].iter().map(|g| g.ch).collect();
        assert_eq!(text, "p. 165, SR5");
    }

    #[test]
    fn words_and_text() {
        let gs: Vec<Glyph> = "A stances x\r\nwid-\r\nget".chars().enumerate().map(|(i, c)| g(c, i as f32 * 5.0)).collect();
        assert_eq!(find_words(&gs, &["stance".into()]), vec![(2, 9)]);
        assert_eq!(text_of(&gs), "A stances x widget");
    }
}
