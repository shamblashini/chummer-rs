//! Japanese and Chinese letters. The app's own font has none, and a font
//! that has them is far too big to ship, so the computer's own is used:
//! looked for only once it is needed (the app's language is one of these,
//! or a list of the languages is shown, with their own names).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, FontData};

/// The font in use, and whether it is one for Chinese.
type Loaded = Option<(bool, Arc<FontData>)>;

/// The font found (`None`: not looked for yet).
static FONT: Mutex<Option<Loaded>> = Mutex::new(None);

/// A font file by name, and its face for Japanese and for Chinese.
/// The best first.
const FILES: [(&str, Option<u32>, Option<u32>); 16] = [
    ("NotoSansCJK-Regular.ttc", Some(0), Some(2)),
    ("SourceHanSans-Regular.ttc", Some(0), Some(2)),
    ("NotoSansCJKjp-Regular.otf", Some(0), None),
    ("NotoSansCJKsc-Regular.otf", None, Some(0)),
    ("SourceHanSansCN-Regular.otf", None, Some(0)),
    ("SourceHanSansJP-Regular.otf", Some(0), None),
    ("YuGothR.ttc", Some(0), None),
    ("meiryo.ttc", Some(0), None),
    ("msgothic.ttc", Some(0), None),
    ("msyh.ttc", None, Some(0)),
    ("simsun.ttc", None, Some(0)),
    ("Hiragino Sans GB.ttc", None, Some(0)),
    ("Arial Unicode.ttf", Some(0), Some(0)),
    ("wqy-microhei.ttc", Some(0), Some(0)),
    ("DroidSansFallbackFull.ttf", Some(0), Some(0)),
    ("ipag.ttf", Some(0), None),
];

/// Whether the language `code` is written with these letters.
pub fn needs(code: &str) -> bool {
    let code = code.to_ascii_lowercase();
    code.starts_with("ja") || code.starts_with("zh")
}

/// The font for the theme's fonts, once one was asked for.
pub fn font() -> Option<Arc<FontData>> {
    let f = FONT.lock().unwrap_or_else(|e| e.into_inner());
    f.as_ref()?.as_ref().map(|(_, d)| d.clone())
}

/// Have these letters on screen, in the shapes the language `code` uses.
/// False when the computer has no font with them.
pub fn want(ctx: &egui::Context, code: &str) -> bool {
    let chinese = code.to_ascii_lowercase().starts_with("zh");
    {
        let mut f = FONT.lock().unwrap_or_else(|e| e.into_inner());
        match &*f {
            Some(None) => return false,
            // Any will do for a list of languages.
            Some(Some((zh, _))) if *zh == chinese || !needs(code) => return true,
            _ => {}
        }
        let found = find(&dirs(), chinese).map(|d| (chinese, Arc::new(d)));
        *f = Some(found);
        if matches!(&*f, Some(None)) {
            return false;
        }
    }
    ctx.set_fonts(crate::theme::current(ctx).fonts());
    true
}

/// Where the system keeps its fonts.
fn dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["/usr/share/fonts", "/usr/local/share/fonts", "/run/host/fonts", "/System/Library/Fonts", "/Library/Fonts"].iter().map(PathBuf::from).collect();
    if let Some(w) = std::env::var_os("WINDIR") {
        out.push(Path::new(&w).join("Fonts"));
    }
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        out.extend([h.join(".local/share/fonts"), h.join(".fonts"), h.join("Library/Fonts")]);
    }
    out
}

/// The best of [`FILES`] in `dirs`: one for the language, else the other's.
fn find(dirs: &[PathBuf], chinese: bool) -> Option<FontData> {
    let mut found: Vec<(usize, PathBuf)> = Vec::new();
    for d in dirs {
        collect(d, 0, &mut found);
    }
    found.sort_by_key(|(i, _)| *i);
    let face = |i: usize, zh: bool| if zh { FILES[i].2 } else { FILES[i].1 };
    for zh in [chinese, !chinese] {
        for (i, path) in &found {
            let Some(index) = face(*i, zh) else { continue };
            // (One that can't be read: the next.)
            if let Ok(bytes) = std::fs::read(path) {
                let mut d = FontData::from_owned(bytes);
                d.index = index;
                return Some(d);
            }
        }
    }
    None
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<(usize, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let path = e.path();
        if path.is_dir() {
            if depth < 4 {
                collect(&path, depth + 1, out);
            }
        } else if let Some(i) = path.file_name().and_then(|n| n.to_str()).and_then(|n| FILES.iter().position(|(f, _, _)| f.eq_ignore_ascii_case(n))) {
            out.push((i, path));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_for_the_language_else_the_other() {
        assert!(needs("ja-jp") && needs("zh-CN") && !needs("de-de"));
        let dir = std::env::temp_dir().join(format!("chummer-cjk-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        assert!(find(std::slice::from_ref(&dir), true).is_none());
        std::fs::write(dir.join("a/b/meiryo.ttc"), b"ja").unwrap();
        assert_eq!(find(std::slice::from_ref(&dir), true).unwrap().font.as_ref(), b"ja", "better than none");
        std::fs::write(dir.join("a/MSYH.TTC"), b"zh").unwrap();
        assert_eq!(find(std::slice::from_ref(&dir), true).unwrap().font.as_ref(), b"zh");
        std::fs::write(dir.join("NotoSansCJK-Regular.ttc"), b"both").unwrap();
        let (ja, zh) = (find(std::slice::from_ref(&dir), false).unwrap(), find(std::slice::from_ref(&dir), true).unwrap());
        assert_eq!((ja.index, zh.index, ja.font.as_ref()), (0, 2, &b"both"[..]));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
