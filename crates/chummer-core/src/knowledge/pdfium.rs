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

    /// The characters of page `n` (1-based) in reading order as pdfium
    /// gives them, with their boxes.
    pub fn glyphs(&self, n: u32) -> Vec<Glyph> {
        let Ok(page) = self.doc.pages().get(n as i32 - 1) else { return Vec::new() };
        let h = page.height().value;
        let Ok(text) = page.text() else { return Vec::new() };
        let mut out = Vec::new();
        for c in text.chars().iter() {
            let Some(ch) = c.unicode_char() else { continue };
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
            out.push(Glyph { ch, left: b.left().value, top: h - b.top().value, right: b.right().value, bottom: h - b.bottom().value, size: c.scaled_font_size().value, italic: c.font_is_italic() || font.to_ascii_lowercase().contains("italic") || font.to_ascii_lowercase().contains("oblique"), bold, font, color, generated: c.is_generated().unwrap_or(false) });
        }
        out
    }

    /// Page `n`'s text.
    pub fn text(&self, n: u32) -> String {
        self.doc.pages().get(n as i32 - 1).ok().and_then(|p| p.text().ok().map(|t| t.all())).unwrap_or_default()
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
