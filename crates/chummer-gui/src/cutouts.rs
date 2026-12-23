//! An entry as the book prints it: pictures of the parts of the pages it
//! is on (`chummer_core::knowledge::cutout`), made on a thread and kept
//! for a while. Nothing is stored: they come from the user's own PDF each
//! time.

use std::cell::RefCell;
use std::path::PathBuf;

use chummer_core::knowledge::cutout::{self, Cut, PageText};
use chummer_core::knowledge::pdfium::{Doc, Picture};
use chummer_core::lang::Language;
use chummer_core::sources::{SourceRef, SourcebookLibrary};
use eframe::egui::{self, CornerRadius, Sense, Stroke, StrokeKind, Ui};

use crate::theme;

/// Entries kept, the last shown first.
const KEPT: usize = 24;
/// Pixels to a point of the page (its text about twice as sharp as
/// printed at 100%).
const SHARP: f32 = 2.2;

#[derive(Clone, PartialEq, Eq)]
struct Key {
    path: PathBuf,
    page: u32,
    title: String,
    text: u64,
}

struct Kept {
    key: Key,
    /// None: still made. The parts, and their width in points.
    parts: Option<Vec<(egui::TextureHandle, f32)>>,
}

thread_local! {
    // (The UI thread's.)
    static CACHE: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

type Made = Vec<(Cut, Picture)>;

fn make(k: &Key, text: Option<&str>) -> Made {
    let Ok(doc) = Doc::open(&k.path) else { return Vec::new() };
    let read = |p: u32| Some(PageText { page: p, size: doc.size(p)?, glyphs: doc.glyphs(p) });
    // Its page first: only an entry not there is looked for beside it.
    let after = if text.is_some_and(|t| t.len() > 1500) { 3 } else { 1 };
    let mut cuts = cutout::cut(&(k.page..=k.page + after).filter_map(read).collect::<Vec<_>>(), &k.title, text);
    if cuts.is_empty() && k.page > 1 {
        cuts = cutout::cut(&read(k.page - 1).into_iter().collect::<Vec<_>>(), &k.title, text);
    }
    cuts.into_iter()
        .filter_map(|c| {
            // (At most 2048 pixels a side, which every graphics card takes.)
            let k = SHARP.min(2000.0 / (c.right - c.left).max(c.bottom - c.top).max(1.0));
            let width = doc.size(c.page)?.0 * k;
            let px = |v: f32| (v * k).round().max(0.0) as u32;
            let pic = doc.render_part(c.page, width.round() as u32, (px(c.left), px(c.top)), (px(c.right - c.left), px(c.bottom - c.top))).ok()?;
            Some((c, pic))
        })
        .collect()
}

/// Whether entries of `r`'s book can be shown as printed.
pub fn can(lib: &SourcebookLibrary, r: &SourceRef) -> bool {
    crate::book_viewer::can_view() && lib.books.get(&r.book).and_then(|b| b.path.as_ref()).is_some_and(|p| p.is_file())
}

/// The entry `title` (with `text`, if it is known) as printed, in the
/// room there is. False: it was not found on its page.
pub fn show(ui: &mut Ui, lang: &Language, lib: &SourcebookLibrary, r: &SourceRef, title: &str, text: Option<&str>) -> bool {
    use std::hash::{Hash as _, Hasher as _};
    let Some(b) = lib.books.get(&r.book) else { return false };
    let Some(path) = b.path.clone() else { return false };
    let mut h = std::hash::DefaultHasher::new();
    text.hash(&mut h);
    let key = Key { path, page: (r.page + b.offset).max(1) as u32, title: title.to_owned(), text: h.finish() };
    let job = format!("cutout:{}:{}:{title}:{}", r.book, r.page, key.text);
    let ws = theme::ws(ui);
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let i = match c.iter().position(|k| k.key == key) {
            Some(i) => i,
            None => {
                let (k, t) = (key.clone(), text.map(str::to_owned));
                crate::bg::spawn(ui.ctx(), job.clone(), "", move || make(&k, t.as_deref()));
                c.push(Kept { key, parts: None });
                c.len() - 1
            }
        };
        let mut kept = c.remove(i);
        if kept.parts.is_none() {
            if let Some(made) = crate::bg::take::<Made>(&job) {
                let load = |(cut, p): (Cut, Picture)| {
                    let img = egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba);
                    (ui.ctx().load_texture("cutout", img, egui::TextureOptions::LINEAR), cut.right - cut.left)
                };
                kept.parts = Some(made.into_iter().map(load).collect());
            } else if !crate::bg::busy(&job) {
                // (It failed.)
                kept.parts = Some(Vec::new());
            }
        }
        let found = match &kept.parts {
            None => {
                ui.vertical_centered(|ui| {
                    ui.add_space(20.0);
                    ui.add(egui::Spinner::new().size(16.0)).on_hover_text(lang.tr("Looking it up in the book…"));
                    ui.add_space(20.0);
                });
                true
            }
            Some(parts) => {
                // One scale for all, so their letters are of one size.
                let widest = parts.iter().map(|p| p.1).fold(1.0, f32::max);
                let k = ((ui.available_width() - 2.0) / widest).min(1.5);
                for (tex, w) in parts {
                    let size = tex.size_vec2() * (w * k / tex.size_vec2().x);
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    if ui.is_rect_visible(rect) {
                        egui::Image::new((tex.id(), size)).corner_radius(CornerRadius::same(4)).paint_at(ui, rect);
                        ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0_f32, ws.divider), StrokeKind::Outside);
                    }
                }
                !parts.is_empty()
            }
        };
        c.insert(0, kept);
        c.truncate(KEPT);
        found
    })
}
