//! pdfium, the PDF engine of the in-app book viewer: pages as pictures,
//! the text with each character's box (search highlights, selection) and
//! the bookmarks.
//!
//! pdfium is a shared library loaded at run time, never linked: the app
//! runs without it (and opens books in the external viewer instead).
//! It is looked for in `CHUMMER_PDFIUM` (the file or its folder), the
//! resources folder's `pdfium/` (packages and `tools/fetch-pdfium`),
//! beside the program, in a macOS bundle's `Frameworks`, and last where
//! the system keeps its libraries.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use pdfium_render::prelude::*;

/// The library file's name on this system (`libpdfium.so`, `pdfium.dll`,
/// `libpdfium.dylib`).
pub fn library_name() -> std::ffi::OsString {
    Pdfium::pdfium_platform_library_name()
}

/// Where the library would be loaded from (none: not found; the system's
/// own may still load).
pub fn library_path() -> Option<PathBuf> {
    let name = library_name();
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(v) = std::env::var_os("CHUMMER_PDFIUM") {
        let p = PathBuf::from(v);
        cands.push(if p.is_dir() { p.join(&name) } else { p });
    }
    if let Some(r) = crate::data::resource_root() {
        cands.push(r.join("pdfium").join(&name));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        cands.push(dir.join(&name));
        cands.push(dir.join("../Frameworks").join(&name));
        // (A build from the source tree.)
        cands.push(dir.join("../../resources/pdfium").join(&name));
    }
    cands.into_iter().find(|p| p.is_file())
}

static PDFIUM: OnceLock<Result<Pdfium, String>> = OnceLock::new();

/// pdfium, loaded on first use.
pub fn pdfium() -> Result<&'static Pdfium, String> {
    PDFIUM
        .get_or_init(|| {
            let bindings = match library_path() {
                Some(p) => Pdfium::bind_to_library(&p).map_err(|e| format!("{}: {e}", p.display())),
                None => Pdfium::bind_to_system_library().map_err(|_| format!("{} was not found", library_name().to_string_lossy())),
            }?;
            Ok(Pdfium::new(bindings))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Whether the viewer can work (pdfium loads).
pub fn available() -> bool {
    pdfium().is_ok()
}

/// A page as a picture: `width` × `height` pixels, RGBA.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// A character of a page with its box, in points from the page's top
/// left.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub ch: char,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub size: f32,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    /// "#rrggbb".
    pub color: String,
    /// Added by pdfium (a space or line end the page does not draw).
    pub generated: bool,
    /// The baseline, in points from the page's top, and where the
    /// character starts on it (its origin).
    pub baseline: f32,
    pub origin: f32,
}

/// Where a link of the PDF goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A page of the same file (1-based).
    Page(u32),
    Web(String),
}

/// A link on a page: its box in points from the page's top left.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub to: Target,
}

/// An open PDF.
pub struct Doc {
    doc: PdfDocument<'static>,
}

impl Doc {
    pub fn open(path: &Path) -> Result<Doc, String> {
        let p = pdfium()?;
        let doc = p.load_pdf_from_file(path, None).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(Doc { doc })
    }

    pub fn pages(&self) -> u32 {
        self.doc.pages().len().max(0) as u32
    }

    /// Page `n`'s size in points (1-based).
    pub fn size(&self, n: u32) -> Option<(f32, f32)> {
        let r = self.doc.pages().page_size(n as i32 - 1).ok()?;
        Some(((r.right().value - r.left().value).abs(), (r.top().value - r.bottom().value).abs()))
    }

    /// Every page's size in points.
    pub fn sizes(&self) -> Vec<(f32, f32)> {
        self.doc.pages().page_sizes().map(|v| v.iter().map(|r| ((r.right().value - r.left().value).abs(), (r.top().value - r.bottom().value).abs())).collect()).unwrap_or_default()
    }

    /// Page `n` (1-based), `width` pixels wide.
    pub fn render(&self, n: u32, width: u32) -> Result<Picture, String> {
        let page = self.doc.pages().get(n as i32 - 1).map_err(|e| e.to_string())?;
        let cfg = PdfRenderConfig::new().set_target_width(width.max(16) as i32).render_form_data(false).render_annotations(true);
        let bmp = page.render_with_config(&cfg).map_err(|e| e.to_string())?;
        Ok(Picture { width: bmp.width() as usize, height: bmp.height() as usize, rgba: bmp.as_rgba_bytes() })
    }

    /// A part of page `n` as if the page were `width` pixels wide: the
    /// pixels from `(x, y)`, `w` × `h` of them.
    pub fn render_part(&self, n: u32, width: u32, (x, y): (u32, u32), (w, h): (u32, u32)) -> Result<Picture, String> {
        let page = self.doc.pages().get(n as i32 - 1).map_err(|e| e.to_string())?;
        let height = (f64::from(width) * f64::from(page.height().value) / f64::from(page.width().value.max(1.0))).round() as i32;
        // (The page's place in the bitmap needs the way that also draws
        // forms; books have none.)
        let cfg = PdfRenderConfig::new().set_fixed_size(width as i32, height).render_form_data(true).render_annotations(true).set_origin(-(x as i32), -(y as i32));
        let mut bmp = PdfBitmap::empty(w.max(1) as i32, h.max(1) as i32, PdfBitmapFormat::BGRA).map_err(|e| e.to_string())?;
        page.render_into_bitmap_with_config(&mut bmp, &cfg).map_err(|e| e.to_string())?;
        Ok(Picture { width: bmp.width() as usize, height: bmp.height() as usize, rgba: bmp.as_rgba_bytes() })
    }

    /// The links the PDF itself has on page `n` (1-based).
    pub fn links(&self, n: u32) -> Vec<Link> {
        let Ok(page) = self.doc.pages().get(n as i32 - 1) else { return Vec::new() };
        let h = page.height().value;
        let mut out = Vec::new();
        for l in page.links().iter() {
            let Ok(r) = l.rect() else { continue };
            let page_of = |d: PdfDestination<'_>| d.page_index().ok().map(|i| Target::Page(i as u32 + 1));
            let to = l.destination().and_then(page_of).or_else(|| {
                let a = l.action()?;
                a.as_uri_action().and_then(|u| u.uri().ok()).filter(|u| u.starts_with("http://") || u.starts_with("https://")).map(Target::Web).or_else(|| a.as_local_destination_action()?.destination().ok().and_then(page_of))
            });
            if let Some(to) = to {
                out.push(Link { left: r.left().value, top: h - r.top().value, right: r.right().value, bottom: h - r.bottom().value, to });
            }
        }
        out
    }

    /// The characters of page `n` (1-based) in reading order as pdfium
    /// gives them, with their boxes.
    pub fn glyphs(&self, n: u32) -> Vec<Glyph> {
        let Ok(page) = self.doc.pages().get(n as i32 - 1) else { return Vec::new() };
        let h = page.height().value;
        let Ok(text) = page.text() else { return Vec::new() };
        let mut out = Vec::new();
        for c in text.chars().iter() {
            let Some(ch) = c.unicode_char() else { continue };
            // (pdfium gives a hyphen at a line end as U+0002.)
            let ch = if ch == '\u{2}' { '-' } else { ch };
            // Spaces and line ends pdfium adds have no box: an empty one
            // after the character before.
            let Ok(b) = c.loose_bounds() else {
                if let Some(prev) = out.last().cloned() {
                    let prev: Glyph = prev;
                    out.push(Glyph { ch, left: prev.right, right: prev.right, generated: true, ..prev });
                }
                continue;
            };
            let weight = c.font_weight();
            let font = c.font_name();
            let bold = matches!(weight, Some(PdfFontWeight::Weight600 | PdfFontWeight::Weight700Bold | PdfFontWeight::Weight800 | PdfFontWeight::Weight900)) || weight.is_none() && ["bold", "black", "heavy", "semibold", "demi"].iter().any(|w| font.to_ascii_lowercase().contains(w));
            let color = c.fill_color().map(|c| format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue())).unwrap_or_else(|_| "#000000".into());
            out.push(Glyph { ch, left: b.left().value, top: h - b.top().value, right: b.right().value, bottom: h - b.bottom().value, size: c.scaled_font_size().value, italic: c.font_is_italic() || font.to_ascii_lowercase().contains("italic") || font.to_ascii_lowercase().contains("oblique"), bold, font, color, generated: c.is_generated().unwrap_or(false), baseline: c.origin_y().map_or(h - b.bottom().value, |y| h - y.value), origin: c.origin_x().map_or(b.left().value, |x| x.value) });
        }
        out
    }

    /// Page `n`'s text (a line-end hyphen as "-", no other control
    /// characters).
    pub fn text(&self, n: u32) -> String {
        let t = self.doc.pages().get(n as i32 - 1).ok().and_then(|p| p.text().ok().map(|t| t.all())).unwrap_or_default();
        t.chars().filter_map(|c| if c == '\u{2}' { Some('-') } else if c.is_control() && !c.is_whitespace() { None } else { Some(c) }).collect()
    }

    /// The bookmarks: (page, depth, title), in order.
    pub fn outline(&self) -> Vec<(u32, usize, String)> {
        let mut out = Vec::new();
        fn walk(b: Option<PdfBookmark<'_>>, depth: usize, out: &mut Vec<(u32, usize, String)>) {
            let mut cur = b;
            // (Some books' bookmark trees loop; a bound keeps it finite.)
            while let Some(b) = cur {
                if out.len() > 20_000 || depth > 12 {
                    return;
                }
                let page = b.destination().and_then(|d| d.page_index().ok()).map(|i| i as u32 + 1);
                if let (Some(p), Some(t)) = (page, b.title()) {
                    out.push((p, depth, t.trim().to_owned()));
                }
                walk(b.first_child(), depth + 1, out);
                cur = b.next_sibling();
            }
        }
        walk(self.doc.bookmarks().root(), 0, &mut out);
        out
    }
}

/// Pages `first..=last` as the knowledge import reads them (what
/// Poppler's `pdftohtml -xml` gives: lines of one font with their bold
/// and italic runs, at its zoom of 1.5).
pub fn read_pages(path: &Path, first: u32, last: u32) -> Option<Vec<super::pdf::Page>> {
    let doc = Doc::open(path).ok()?;
    let n = doc.pages();
    Some((first.max(1)..=last.min(n)).map(|p| page_of(&doc, p)).collect())
}

/// The bookmarks, flat: (page, title).
pub fn read_outline(path: &Path) -> Vec<(u32, String)> {
    Doc::open(path).map(|d| d.outline().into_iter().map(|(p, _, t)| (p, t)).collect()).unwrap_or_default()
}

const ZOOM: f32 = 1.5;

/// A font's family without its style ("Frutiger-Bold" → "Frutiger").
fn family(name: &str) -> String {
    let styles = ["bold", "italic", "oblique", "black", "heavy", "semibold", "demi", "light", "medium", "regular", "roman", "it", "bd", "bdit", "boldit", "bolditalic"];
    match name.rsplit_once(['-', ',']) {
        Some((base, style)) if styles.iter().any(|s| style.to_ascii_lowercase().starts_with(s)) => base.to_owned(),
        _ => name.to_owned(),
    }
}

fn page_of(doc: &Doc, n: u32) -> super::pdf::Page {
    use super::pdf::{Font, Line, Page, Span};
    use std::sync::Arc;
    let (w, h) = doc.size(n).unwrap_or((612.0, 792.0));
    let mut page = Page { number: n, width: (w * ZOOM).round(), height: (h * ZOOM).round(), lines: Vec::new() };
    let glyphs = doc.glyphs(n);
    let mut fonts: Vec<Arc<Font>> = Vec::new();
    let mut font_of = |g: &Glyph| -> Arc<Font> {
        let f = Font { size: (g.size * ZOOM).round(), family: family(&g.font), color: g.color.clone() };
        if let Some(x) = fonts.iter().find(|x| ***x == f) {
            return x.clone();
        }
        let a = Arc::new(f);
        fonts.push(a.clone());
        a
    };
    // A line: glyphs on one baseline, of one size and colour, with no
    // wide gap.
    let mut cur: Vec<&Glyph> = Vec::new();
    let mut flush = |cur: &mut Vec<&Glyph>, page: &mut Page| {
        let drawn: Vec<&&Glyph> = cur.iter().filter(|g| !g.generated).collect();
        if let (Some(first), false) = (drawn.first(), drawn.iter().all(|g| g.ch.is_whitespace())) {
            let font = font_of(first);
            // Poppler's box of a line: its baseline less the font's
            // ascent (at most 1.05 of the size) and descent (at most 0.4).
            // (From the characters, not the spaces: a space can be in
            // another font.)
            let inked: Vec<&&Glyph> = drawn.iter().copied().filter(|g| !g.ch.is_whitespace()).collect();
            let top_of = |g: &&&Glyph| g.baseline - ((g.baseline - g.top) / g.size.max(0.1)).min(1.05) * g.size;
            let bottom_of = |g: &&&Glyph| g.baseline + ((g.bottom - g.baseline) / g.size.max(0.1)).min(0.4) * g.size;
            // (Poppler starts a line where its first character's origin is.)
            // (The top is the first character's, as Poppler's line takes
            // its first string's.)
            let (l, t) = (drawn.iter().map(|g| g.origin).fold(f32::MAX, f32::min), inked.first().map_or(0.0, top_of));
            let (r, b) = (drawn.iter().map(|g| g.right).fold(f32::MIN, f32::max), inked.iter().map(bottom_of).fold(f32::MIN, f32::max));
            let mut spans: Vec<Span> = Vec::new();
            for g in cur.iter() {
                let ch = if g.generated && (g.ch == '\r' || g.ch == '\n') { continue } else { g.ch };
                // (A space takes the run it is in; at the start, the run
                // after it.)
                let next = || cur.iter().find(|n| !n.ch.is_whitespace()).map_or((false, false), |n| (n.bold, n.italic));
                let (bold, italic) = if ch.is_whitespace() { spans.last().map_or_else(next, |s| (s.bold, s.italic)) } else { (g.bold, g.italic) };
                match spans.last_mut() {
                    Some(s) if s.bold == bold && s.italic == italic => s.text.push(ch),
                    _ => spans.push(Span { text: ch.to_string(), bold, italic }),
                }
            }
            page.lines.push(Line { top: (t * ZOOM).round(), left: (l * ZOOM).round(), width: ((r - l) * ZOOM).round(), height: ((b - t) * ZOOM).round(), font, spans });
        }
        cur.clear();
    };
    for g in &glyphs {
        if g.generated && (g.ch == '\r' || g.ch == '\n') {
            flush(&mut cur, &mut page);
            continue;
        }
        if let Some(prev) = cur.iter().rev().find(|p| !p.generated && !p.ch.is_whitespace()) {
            if !g.generated && !g.ch.is_whitespace() {
                let same_line = (prev.bottom - g.bottom).abs() < prev.size.max(g.size) * 0.4;
                let gap = g.left - prev.right;
                // (As Poppler: a new line at another size or colour; bold
                // and italic stay in the line.)
                let new_font = (prev.size * ZOOM).round() != (g.size * ZOOM).round() || prev.color != g.color || family(&prev.font) != family(&g.font);
                if !same_line || gap > prev.size.max(g.size) * 1.2 || gap < -prev.size * 2.0 || new_font {
                    // Spaces in the new font start the new line (as
                    // Poppler's strings).
                    let mut carry: Vec<&Glyph> = Vec::new();
                    if same_line && new_font {
                        while cur.last().is_some_and(|c| c.ch.is_whitespace() && !c.generated && family(&c.font) == family(&g.font) && c.size == g.size) {
                            carry.insert(0, cur.pop().expect("there"));
                        }
                    }
                    flush(&mut cur, &mut page);
                    cur = carry;
                }
            }
        }
        cur.push(g);
    }
    flush(&mut cur, &mut page);
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_as_poppler_names_them() {
        assert_eq!(family("FrizQuadrataStd-Bold"), "FrizQuadrataStd");
        assert_eq!(family("FrizQuadrataStd-Regular"), "FrizQuadrataStd");
        assert_eq!(family("UniversLTStd-BoldCn"), "UniversLTStd");
        assert_eq!(family("UniversLTStd-Cn"), "UniversLTStd-Cn");
        assert_eq!(family("ArmaduraSolid"), "ArmaduraSolid");
    }
}
