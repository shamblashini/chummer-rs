//! Sourcebook PDFs: link each book code (`SR5`, `CF`, ...) to a PDF file
//! and open it at a rule's page in a native viewer.
//!
//! Chummer5a's model, ported from `CommonFunctions.OpenPdf`: a source like
//! `"CF 54"` names a book code and a printed page. The PDF page is the
//! printed page plus the book's offset, substituted into a viewer command.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::data::{self, DataStore};
use crate::xml::{self, Element};

/// A reference to a printed page, e.g. `SR5 p. 143`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRef {
    pub book: String,
    pub page: i32,
}

impl SourceRef {
    /// From separate `<source>` and `<page>` fields.
    pub fn new(book: &str, page: &str) -> Option<SourceRef> {
        let book = book.trim();
        let page: i32 = page.trim().parse().ok()?;
        (!book.is_empty() && page >= 1).then(|| SourceRef { book: book.to_owned(), page })
    }

    /// From a combined string like `"SR5 143"` or `"CF p. 54"`.
    pub fn parse(s: &str) -> Option<SourceRef> {
        let mut it = s.split_whitespace();
        let book = it.next()?;
        let page = it.find(|t| t.chars().all(|c| c.is_ascii_digit()))?;
        SourceRef::new(book, page)
    }

    /// Source of a data record or saved item (`<source>` + `<page>`).
    pub fn of(e: &Element) -> Option<SourceRef> {
        SourceRef::new(&e.get("source"), &e.get("page"))
    }
}

impl std::fmt::Display for SourceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} p. {}", self.book, self.page)
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sourcebook {
    pub path: Option<PathBuf>,
    /// Added to the printed page to get the PDF page.
    pub offset: i32,
}

/// A PDF viewer command. `{page}` and `{path}` are substituted (Chummer's
/// `{localpath}` and `{absolutepath}` are accepted too).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ViewerPreset {
    pub name: &'static str,
    pub binary: &'static str,
    pub template: &'static str,
}

pub const VIEWERS: &[ViewerPreset] = &[
    ViewerPreset { name: "Zathura", binary: "zathura", template: "zathura --page={page} \"{path}\"" },
    ViewerPreset { name: "Sioyek", binary: "sioyek", template: "sioyek --page {page} \"{path}\"" },
    ViewerPreset { name: "Okular", binary: "okular", template: "okular --page {page} \"{path}\"" },
    ViewerPreset { name: "Evince (GNOME Document Viewer)", binary: "evince", template: "evince --page-index={page} \"{path}\"" },
    ViewerPreset { name: "Papers", binary: "papers", template: "papers --page-index={page} \"{path}\"" },
    ViewerPreset { name: "Atril", binary: "atril", template: "atril --page-index={page} \"{path}\"" },
    ViewerPreset { name: "qpdfview", binary: "qpdfview", template: "qpdfview --unique \"{path}#{page}\"" },
    ViewerPreset { name: "MuPDF", binary: "mupdf", template: "mupdf \"{path}\" {page}" },
    ViewerPreset { name: "Firefox", binary: "firefox", template: "firefox \"file://{path}#page={page}\"" },
    ViewerPreset { name: "Chromium", binary: "chromium", template: "chromium \"file://{path}#page={page}\"" },
    ViewerPreset { name: "System default (no page jump)", binary: "xdg-open", template: "xdg-open \"{path}\"" },
];

pub fn which(binary: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(binary)).find(|p| p.is_file())
}

/// A viewer found on this computer: its name and command template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Viewer {
    pub name: String,
    pub template: String,
}

/// Installed viewers, best first; the system default (an empty command)
/// first of all.
pub fn installed_viewers() -> Vec<Viewer> {
    let mut out = vec![Viewer { name: "System default PDF app".into(), template: String::new() }];
    out.extend(VIEWERS.iter().filter(|v| v.binary != "xdg-open" && which(v.binary).is_some()).map(|v| Viewer { name: v.name.into(), template: v.template.into() }));
    // Browsers on the PATH (Linux, macOS) not in the list above.
    for (name, bin) in [("Waterfox", "waterfox"), ("LibreWolf", "librewolf"), ("Floorp", "floorp"), ("Google Chrome", "google-chrome"), ("Vivaldi", "vivaldi"), ("Vivaldi", "vivaldi-stable"), ("Brave", "brave"), ("Brave", "brave-browser"), ("Microsoft Edge", "microsoft-edge"), ("Opera", "opera")] {
        if which(bin).is_some() && !out.iter().any(|v| v.name == name) {
            out.push(Viewer { name: name.into(), template: format!("{bin} \"{{url}}\"") });
        }
    }
    #[cfg(windows)]
    out.extend(windows::installed());
    out
}

/// Browsers open a PDF at a page from a `file:` URL ending in
/// `#page=N` (`{url}`); these program names are such browsers.
const BROWSERS: &[&str] = &["firefox", "waterfox", "librewolf", "floorp", "zen", "chrome", "google-chrome", "chromium", "chromium-browser", "msedge", "microsoft-edge", "vivaldi", "brave", "brave-browser", "opera", "thorium"];

/// `path` at `page` as a `file:` URL (`#page=N`), for browsers.
pub fn file_url(path: &str, page: &str) -> String {
    let slashed = path.replace('\\', "/");
    let mut enc = String::new();
    for c in slashed.chars() {
        match c {
            ' ' => enc.push_str("%20"),
            '#' => enc.push_str("%23"),
            '%' => enc.push_str("%25"),
            '?' => enc.push_str("%3F"),
            c => enc.push(c),
        }
    }
    // file:///C:/... on Windows, file:///home/... elsewhere.
    let lead = if enc.starts_with('/') { "file://" } else { "file:///" };
    format!("{lead}{enc}#page={page}")
}

/// The command that opens `path` at `page` with program `exe`, when it
/// is one we know how to tell the page (a browser, SumatraPDF, Acrobat,
/// the viewers in [`VIEWERS`]).
pub fn page_command(exe: &Path, path: &str, page: &str) -> Option<Vec<String>> {
    let stem = exe.file_stem()?.to_string_lossy().to_lowercase();
    let stem = stem.strip_suffix("-stable").unwrap_or(&stem).to_owned();
    let exe_s = exe.display().to_string();
    if BROWSERS.contains(&stem.as_str()) {
        return Some(vec![exe_s, file_url(path, page)]);
    }
    match stem.as_str() {
        "sumatrapdf" => Some(vec![exe_s, "-page".into(), page.into(), path.into()]),
        "acrobat" | "acrord32" => Some(vec![exe_s, "/A".into(), format!("page={page}"), path.into()]),
        _ => {
            let v = VIEWERS.iter().find(|v| v.binary == stem && v.binary != "xdg-open")?;
            let mut argv = split_command(v.template);
            argv[0] = exe_s;
            Some(argv.into_iter().map(|a| a.replace("{page}", page).replace("{path}", path)).collect())
        }
    }
}

/// The command that opens `path` in the system's default PDF app, at
/// `page` when that app is one [`page_command`] knows.
pub fn default_command(path: &str, page: &str) -> Vec<String> {
    if let Some(cmd) = default_pdf_app().and_then(|exe| page_command(&exe, path, page)) {
        return cmd;
    }
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    vec![opener.into(), path.into()]
}

/// The program the system opens PDFs with, where it says.
fn default_pdf_app() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        windows::default_pdf_app()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // xdg-mime names a .desktop file; its Exec line names the program.
        let out = Command::new("xdg-mime").args(["query", "default", "application/pdf"]).stderr(Stdio::null()).output().ok()?;
        let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if id.is_empty() {
            return None;
        }
        let home = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
        let dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
        let file = home.into_iter().chain(dirs.split(':').map(PathBuf::from)).map(|d| d.join("applications").join(&id)).find(|p| p.is_file())?;
        let text = std::fs::read_to_string(file).ok()?;
        let exec = text.lines().find_map(|l| l.strip_prefix("Exec="))?;
        let prog = split_command(exec).into_iter().next()?;
        let p = PathBuf::from(&prog);
        if p.is_absolute() { Some(p) } else { which(&prog) }
    }
    #[cfg(target_os = "macos")]
    {
        None
    }
}

#[cfg(windows)]
mod windows {
    use super::Viewer;
    use std::path::PathBuf;

    /// The program Windows opens .pdf files with.
    pub fn default_pdf_app() -> Option<PathBuf> {
        use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_NONE, ASSOCSTR_EXECUTABLE};
        let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
        let (ext, verb) = (wide(".pdf"), wide("open"));
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        // SAFETY: the strings are NUL-terminated; `len` is the buffer's size.
        let hr = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, ext.as_ptr(), verb.as_ptr(), buf.as_mut_ptr(), &mut len) };
        if hr != 0 || len == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]);
        let p = PathBuf::from(s);
        p.is_file().then_some(p)
    }

    /// Browsers and PDF viewers at their usual install places.
    pub fn installed() -> Vec<Viewer> {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        let roots: Vec<PathBuf> = [env("ProgramFiles"), env("ProgramFiles(x86)"), env("LOCALAPPDATA"), env("LOCALAPPDATA").map(|p| p.join("Programs"))].into_iter().flatten().collect();
        let known: [(&str, &str); 12] = [
            ("SumatraPDF", "SumatraPDF\\SumatraPDF.exe"),
            ("Adobe Acrobat", "Adobe\\Acrobat DC\\Acrobat\\Acrobat.exe"),
            ("Adobe Acrobat Reader", "Adobe\\Acrobat Reader DC\\Reader\\AcroRd32.exe"),
            ("Microsoft Edge", "Microsoft\\Edge\\Application\\msedge.exe"),
            ("Google Chrome", "Google\\Chrome\\Application\\chrome.exe"),
            ("Firefox", "Mozilla Firefox\\firefox.exe"),
            ("Waterfox", "Waterfox\\waterfox.exe"),
            ("LibreWolf", "LibreWolf\\librewolf.exe"),
            ("Vivaldi", "Vivaldi\\Application\\vivaldi.exe"),
            ("Brave", "BraveSoftware\\Brave-Browser\\Application\\brave.exe"),
            ("Opera", "Opera\\opera.exe"),
            ("Floorp", "Floorp\\floorp.exe"),
        ];
        let mut out = Vec::new();
        for (name, rel) in known {
            if let Some(exe) = roots.iter().map(|r| r.join(rel)).find(|p| p.is_file()) {
                if let Some(argv) = super::page_command(&exe, "{path}", "{page}") {
                    // As a template: the browser's URL is `{url}`.
                    let args: Vec<String> = argv.into_iter().map(|a| if a.starts_with("file:") { "{url}".into() } else { a }).collect();
                    out.push(Viewer { name: name.into(), template: args.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" ") });
                }
            }
        }
        out
    }
}

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("no PDF is linked for {0}; set it in Settings → Sourcebooks")]
    NotLinked(String),
    #[error("PDF for {book} not found: {path}")]
    Missing { book: String, path: PathBuf },
    #[error("no PDF viewer is configured")]
    NoViewer,
    #[error("cannot start the PDF viewer: {0}")]
    Spawn(std::io::Error),
}

/// Linked PDFs and the viewer to use. Saved as XML in the config dir.
#[derive(Debug, Clone, Default)]
pub struct SourcebookLibrary {
    pub books: BTreeMap<String, Sourcebook>,
    pub viewer: String,
    /// PDFs that are no book of the game data (other editions, errata):
    /// only searched (the books index), never linked to records.
    pub search_only: Vec<PathBuf>,
}

impl SourcebookLibrary {
    pub fn config_path() -> Option<PathBuf> {
        crate::paths::config_root().map(|p| p.join("sourcebooks.xml"))
    }

    /// Load the user's library. No viewer set: the system's PDF app.
    pub fn load() -> SourcebookLibrary {
        Self::config_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| xml::parse(&s).ok()).map(|root| Self::from_xml(&root)).unwrap_or_default()
    }

    pub fn from_xml(root: &Element) -> SourcebookLibrary {
        let mut lib = SourcebookLibrary { viewer: root.get("viewer"), ..Default::default() };
        if let Some(books) = root.child("books") {
            for b in books.children_named("book") {
                let path = b.child_text("path").filter(|p| !p.trim().is_empty()).map(PathBuf::from);
                lib.books.insert(b.get("code"), Sourcebook { path, offset: b.get_i32("offset").unwrap_or(0) });
            }
        }
        if let Some(extra) = root.child("searchonly") {
            lib.search_only = extra.children_named("path").map(|p| PathBuf::from(p.text())).filter(|p| !p.as_os_str().is_empty()).collect();
        }
        lib
    }

    pub fn to_xml(&self) -> Element {
        let mut root = Element::new("sourcebooks");
        root.push(Element::with_text("viewer", self.viewer.clone()));
        let mut books = Element::new("books");
        for (code, b) in &self.books {
            if b.path.is_none() && b.offset == 0 {
                continue;
            }
            let mut e = Element::new("book");
            e.push(Element::with_text("code", code.clone()));
            e.push(Element::with_text("path", b.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default()));
            e.push(Element::with_text("offset", b.offset.to_string()));
            books.push(e);
        }
        root.push(books);
        if !self.search_only.is_empty() {
            let mut extra = Element::new("searchonly");
            for p in &self.search_only {
                extra.push(Element::with_text("path", p.display().to_string()));
            }
            root.push(extra);
        }
        root
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(path) = Self::config_path() else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.to_xml().to_xml_string())
    }

    pub fn is_linked(&self, book: &str) -> bool {
        self.books.get(book).is_some_and(|b| b.path.is_some())
    }

    pub fn linked_count(&self) -> usize {
        self.books.values().filter(|b| b.path.is_some()).count()
    }

    /// The argv that would open `r`.
    pub fn command_for(&self, r: &SourceRef) -> Result<Vec<String>, OpenError> {
        let book = self.books.get(&r.book).and_then(|b| b.path.as_ref().map(|p| (p, b.offset)));
        let Some((path, offset)) = book else { return Err(OpenError::NotLinked(r.book.clone())) };
        if !path.is_file() {
            return Err(OpenError::Missing { book: r.book.clone(), path: path.clone() });
        }
        self.command_for_page(path, (r.page + offset).max(1))
    }

    /// The argv that would open the PDF at `path` at its page `pdf_page`
    /// (counted in the file, not printed).
    pub fn command_for_page(&self, path: &std::path::Path, pdf_page: i32) -> Result<Vec<String>, OpenError> {
        if !path.is_file() {
            return Err(OpenError::Missing { book: String::new(), path: path.to_path_buf() });
        }
        let page = pdf_page.max(1).to_string();
        let path = path.display().to_string();
        // No viewer set: the system's PDF app (at the page, when it is
        // a browser or a viewer we know).
        if self.viewer.trim().is_empty() {
            return Ok(default_command(&path, &page));
        }
        let url = file_url(&path, &page);
        let argv: Vec<String> = split_command(&self.viewer)
            .into_iter()
            .map(|a| a.replace("{url}", &url).replace("{page}", &page).replace("{path}", &path).replace("{localpath}", &path).replace("{absolutepath}", &path))
            .collect();
        if argv.is_empty() {
            return Err(OpenError::NoViewer);
        }
        Ok(argv)
    }

    /// Open the PDF at the referenced page. The viewer runs detached.
    pub fn open(&self, r: &SourceRef) -> Result<(), OpenError> {
        let argv = self.command_for(r)?;
        Self::run(&argv)
    }

    /// Open the PDF at `path` at its page `pdf_page`.
    pub fn open_page(&self, path: &std::path::Path, pdf_page: i32) -> Result<(), OpenError> {
        let argv = self.command_for_page(path, pdf_page)?;
        Self::run(&argv)
    }

    fn run(argv: &[String]) -> Result<(), OpenError> {
        Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
            .map_err(OpenError::Spawn)
    }
}

/// Split a command line on whitespace, honouring double and single quotes.
pub fn split_command(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                has = true;
            }
            (None, c) if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------------------
// Book list, import and discovery
// ---------------------------------------------------------------------------

/// A book from `books.xml`.
#[derive(Debug, Clone)]
pub struct BookInfo {
    pub code: String,
    pub name: String,
    /// (printed page, English text on that page) used to find the offset.
    pub match_text: Option<(i32, String)>,
    /// Always enabled (`<permanent />`: the core rulebook).
    pub permanent: bool,
}

pub fn book_list(store: &DataStore) -> Vec<BookInfo> {
    let Ok(doc) = store.doc("books.xml") else { return Vec::new() };
    data::records(&doc, "books", "book")
        .into_iter()
        .map(|r| {
            let match_text = r.el().child("matches").and_then(|m| {
                m.children_named("match")
                    .find(|x| x.get("language") == "en-us")
                    .and_then(|x| Some((x.get_i32("page")?, x.get("text"))))
            });
            BookInfo { code: r.get("code"), name: r.name(), match_text, permanent: r.el().child("permanent").is_some() }
        })
        .collect()
}

/// Convert a Windows path as Wine sees it to a Linux path.
pub fn wine_path_to_unix(win: &str, prefix: &Path) -> PathBuf {
    let p = win.replace('\\', "/");
    let lower = p.get(..2).map(str::to_ascii_lowercase);
    match lower.as_deref() {
        Some("z:") => PathBuf::from(&p[2..]),
        Some("c:") => prefix.join("drive_c").join(p[2..].trim_start_matches('/')),
        _ => PathBuf::from(p),
    }
}

/// Unescape a value from a Wine `.reg` file (`\\` and `\"`).
fn reg_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Read the sourcebook links Chummer5a saved in a Wine prefix's registry
/// (`HKCU\Software\Chummer5\Sourcebook`, values `"CODE"="path|offset"`).
/// Returns `(code, path, offset)` for every book with a path.
pub fn import_from_wine(prefix: &Path) -> std::io::Result<Vec<(String, PathBuf, i32)>> {
    let reg = std::fs::read_to_string(prefix.join("user.reg"))?;
    let mut out = Vec::new();
    let mut in_section = false;
    for line in reg.lines() {
        if line.starts_with('[') {
            in_section = line.starts_with("[Software\\\\Chummer5\\\\Sourcebook]");
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((k, v)) = line.split_once("\"=\"") else { continue };
        let code = reg_unescape(k.trim_start_matches('"'));
        let value = reg_unescape(v.trim_end_matches('"'));
        let (path, offset) = value.rsplit_once('|').unwrap_or((&value, "0"));
        if path.trim().is_empty() {
            continue;
        }
        out.push((code, wine_path_to_unix(path, prefix), offset.trim().parse().unwrap_or(0)));
    }
    Ok(out)
}

/// Wine prefixes that have Chummer5a settings, for the import button.
pub fn find_wine_prefixes() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let mut candidates = vec![home.join(".wine")];
    if let Ok(rd) = std::fs::read_dir(home.join(".local/share/wineprefixes")) {
        candidates.extend(rd.flatten().map(|e| e.path()));
    }
    // Steam Proton prefixes
    if let Ok(rd) = std::fs::read_dir(home.join(".local/share/Steam/steamapps/compatdata")) {
        candidates.extend(rd.flatten().map(|e| e.path().join("pfx")));
    }
    if let Ok(env) = std::env::var("WINEPREFIX") {
        candidates.insert(0, PathBuf::from(env));
    }
    candidates
        .into_iter()
        .filter(|p| std::fs::read_to_string(p.join("user.reg")).is_ok_and(|r| r.contains("[Software\\\\Chummer5\\\\Sourcebook]")))
        .collect()
}

fn normalize(s: &str) -> String {
    s.replace('&', "and").chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// One book found by [`scan`].
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub code: String,
    pub path: PathBuf,
    /// Page offset, when the book was recognised by its text.
    pub offset: Option<i32>,
    /// Recognised by its text rather than its file name.
    pub by_text: bool,
}

/// Why [`scan`] linked no book to a PDF.
#[derive(Debug, Clone, PartialEq)]
pub enum Unmatched {
    /// The name says another edition (3e, 4e, 6e, Anarchy) and its text
    /// matched no book.
    OtherEdition,
    /// Errata or FAQ without a book of its own in the data.
    Errata,
    /// Another file was already linked to the same book.
    Duplicate(String),
    /// No book in the data has this title or text.
    NoBook,
}

#[derive(Debug, Default)]
pub struct ScanResult {
    pub found: Vec<Found>,
    pub unmatched: Vec<(PathBuf, Unmatched)>,
}

/// Match PDF files in a folder to books by title. Returns `(code, path)`.
pub fn scan_folder(dir: &Path, books: &[BookInfo]) -> Vec<(String, PathBuf)> {
    scan(dir, books, |_, _| None).found.into_iter().map(|f| (f.code, f.path)).collect()
}

/// Match the PDF files in a folder (and three levels below) to books.
///
/// A file matches the book with the longest title contained in its name
/// (the core rulebook also matches "core rulebook"/"core rules"). Books
/// still unlinked after that are looked for by content: `pages(file, n)`
/// returns the text of a file's first `n` pages (see [`pdf_pages`]), and a
/// book whose known text (`match_text`) is on a page near its printed page
/// is linked, with the page offset. That finds books whose file name
/// doesn't carry the title, such as errata (`SG-Errata.pdf`) and books
/// printed in another book's PDF (Data Trails' Dissonant Echoes).
/// Files named for other editions are only linked by content. A short
/// known text only counts when the file name also has the book's title.
pub fn scan(dir: &Path, books: &[BookInfo], mut pages: impl FnMut(&Path, usize) -> Option<Vec<String>>) -> ScanResult {
    let mut files = Vec::new();
    collect_pdfs(dir, 0, &mut files);
    let titles: Vec<(String, &BookInfo)> = books
        .iter()
        .map(|b| (normalize(b.name.trim_start_matches("The ").trim_start_matches("Shadowrun 5th Edition")), b))
        .filter(|(t, _)| t.len() >= 4)
        .collect();
    let mut res = ScanResult::default();
    let mut pending: Vec<(PathBuf, Unmatched)> = Vec::new();
    for f in &files {
        let stem = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let lower = stem.to_lowercase();
        // Data codes are all SR5.
        if ["3e", "4e", "6e", "sr6", "sr4", "anarchy"].iter().any(|e| lower.contains(e)) {
            pending.push((f.clone(), Unmatched::OtherEdition));
            continue;
        }
        if ["errata", "faq"].iter().any(|e| lower.contains(e)) {
            pending.push((f.clone(), Unmatched::Errata));
            continue;
        }
        let n = normalize(&stem);
        let hit = if n.contains("corerulebook") || n.contains("corerules") {
            books.iter().find(|b| b.code == "SR5")
        } else {
            titles.iter().filter(|(t, _)| n.contains(t.as_str())).max_by_key(|(t, _)| t.len()).map(|(_, b)| *b)
        };
        match hit {
            Some(b) if res.found.iter().any(|x| x.code == b.code) => pending.push((f.clone(), Unmatched::Duplicate(b.code.clone()))),
            Some(b) => res.found.push(Found { code: b.code.clone(), path: f.clone(), offset: None, by_text: false }),
            None => pending.push((f.clone(), Unmatched::NoBook)),
        }
    }

    // Content pass: unlinked books with known text, in files not yet linked
    // first, then in linked files (a PDF can hold more than one book).
    let wanted: Vec<(&BookInfo, i32, String)> = books
        .iter()
        .filter(|b| !res.found.iter().any(|f| f.code == b.code))
        .filter_map(|b| {
            let (page, text) = b.match_text.as_ref()?;
            let needle = normalize(text);
            (needle.len() >= 4).then_some((b, *page, needle))
        })
        .collect();
    let title_in_name = |path: &Path, b: &BookInfo| {
        let t = normalize(b.name.trim_start_matches("The "));
        t.len() >= 4 && path.file_stem().is_some_and(|s| normalize(&s.to_string_lossy()).contains(&t))
    };
    if !wanted.is_empty() {
        let depth = wanted.iter().map(|w| w.1).max().unwrap_or(0).max(0) as usize + TEXT_SLACK as usize;
        let linked: Vec<PathBuf> = res.found.iter().map(|f| f.path.clone()).collect();
        let order: Vec<PathBuf> = pending.iter().map(|(p, _)| p.clone()).chain(linked).collect();
        for path in order {
            if wanted.iter().all(|(b, ..)| res.found.iter().any(|f| f.code == b.code)) {
                break;
            }
            let Some(text) = pages(&path, depth) else { continue };
            let text: Vec<String> = text.iter().map(|t| normalize(t)).collect();
            for (b, page, needle) in &wanted {
                // A short text ("KRIME!!!") only counts with the title in the name.
                if res.found.iter().any(|f| f.code == b.code) || (needle.len() < 8 && !title_in_name(&path, b)) {
                    continue;
                }
                if let Some(off) = find_text(&text, *page, needle) {
                    res.found.push(Found { code: b.code.clone(), path: path.clone(), offset: Some(off), by_text: true });
                }
            }
        }
    }
    res.unmatched = pending.into_iter().filter(|(p, _)| !res.found.iter().any(|f| f.path == *p)).collect();
    res
}

/// How far from its printed page a book's known text is looked for.
const TEXT_SLACK: i32 = 12;

/// Offset of the page (1-based in `pages`) near `page` that holds `needle`.
fn find_text(pages: &[String], page: i32, needle: &str) -> Option<i32> {
    let mut tries: Vec<i32> = (0..=TEXT_SLACK).flat_map(|d| [d, -d]).collect();
    tries.dedup();
    tries.into_iter().find(|off| {
        let p = page + off;
        p >= 1 && pages.get(p as usize - 1).is_some_and(|t| t.contains(needle))
    })
}

/// Whether PDFs can be read (pdfium, else Poppler's `pdftotext`).
pub fn can_read_pdfs() -> bool {
    #[cfg(feature = "knowledge")]
    if crate::knowledge::pdfium::available() {
        return true;
    }
    which("pdftotext").is_some()
}

/// Text of PDF pages `first..=last` with pdfium when Poppler's
/// `pdftotext` is not installed (as the import reads); none else.
#[cfg(feature = "knowledge")]
fn pdfium_pages(pdf: &Path, first: usize, last: usize) -> Option<Vec<String>> {
    if which("pdftotext").is_some() || !crate::knowledge::pdfium::available() {
        return None;
    }
    let doc = crate::knowledge::pdfium::Doc::open(pdf).ok()?;
    Some((first.max(1)..=last.min(doc.pages() as usize)).map(|p| doc.text(p as u32)).collect())
}

#[cfg(not(feature = "knowledge"))]
fn pdfium_pages(_: &Path, _: usize, _: usize) -> Option<Vec<String>> {
    None
}

/// Text of a PDF's first `n` pages, one string per page (pdfium, else
/// `pdftotext`). `None` when neither can read it.
pub fn pdf_pages(pdf: &Path, n: usize) -> Option<Vec<String>> {
    if let Some(p) = pdfium_pages(pdf, 1, n) {
        return Some(p);
    }
    which("pdftotext")?;
    let out = Command::new("pdftotext").args(["-q", "-f", "1", "-l", &n.to_string()]).arg(pdf).arg("-").output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).split('\x0c').map(str::to_owned).collect())
}

fn collect_pdfs(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() && depth < 3 {
            collect_pdfs(&p, depth + 1, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            out.push(p);
        }
    }
}

/// Find a book's page offset by locating its known text with `pdftotext`
/// (poppler). Searches PDF pages around the printed page. `None` when
/// `pdftotext` is missing or the text is not found.
pub fn detect_offset(pdf: &Path, book: &BookInfo) -> Option<i32> {
    let (page, text) = book.match_text.as_ref()?;
    if !can_read_pdfs() {
        return None;
    }
    let needle = normalize(text);
    if needle.len() < 8 {
        return None;
    }
    // Most offsets are small; try those first.
    let mut tries: Vec<i32> = (0..=12).flat_map(|d| [d, -d]).collect();
    tries.dedup();
    for off in tries {
        let p = page + off;
        if p < 1 {
            continue;
        }
        let text = match pdfium_pages(pdf, p as usize, p as usize) {
            Some(t) => t.concat(),
            None => {
                let out = Command::new("pdftotext").args(["-q", "-f", &p.to_string(), "-l", &p.to_string()]).arg(pdf).arg("-").output().ok()?;
                String::from_utf8_lossy(&out.stdout).into_owned()
            }
        };
        if normalize(&text).contains(&needle) {
            return Some(off);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_refs() {
        assert_eq!(SourceRef::parse("SR5 143"), Some(SourceRef { book: "SR5".into(), page: 143 }));
        assert_eq!(SourceRef::parse("CF p. 54").unwrap().page, 54);
        assert_eq!(SourceRef::new("SR5", "abc"), None);
        assert_eq!(SourceRef::new("", "3"), None);
        assert_eq!(SourceRef::new("RF", "0"), None);
    }

    #[test]
    fn command_splitting() {
        assert_eq!(split_command(r#"evince --page-index={page} "{path}""#), vec!["evince", "--page-index={page}", "{path}"]);
        assert_eq!(split_command(r#"a "b c" 'd e' """#), vec!["a", "b c", "d e", ""]);
    }

    #[test]
    fn search_only_pdfs_are_kept() {
        let lib = SourcebookLibrary { search_only: vec!["/invented/notes.pdf".into()], ..Default::default() };
        let back = SourcebookLibrary::from_xml(&lib.to_xml());
        assert_eq!(back.search_only, lib.search_only);
    }

    #[test]
    fn command_substitution_and_offset() {
        let dir = std::env::temp_dir().join(format!("chummer-src-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pdf = dir.join("My Book.pdf");
        std::fs::write(&pdf, b"%PDF-1.4").unwrap();
        let mut lib = SourcebookLibrary { viewer: "viewer --page={page} \"{path}\"".into(), ..Default::default() };
        lib.books.insert("CF".into(), Sourcebook { path: Some(pdf.clone()), offset: 1 });
        let argv = lib.command_for(&SourceRef { book: "CF".into(), page: 54 }).unwrap();
        assert_eq!(argv, vec!["viewer".to_owned(), "--page=55".into(), pdf.display().to_string()]);
        assert!(matches!(lib.command_for(&SourceRef { book: "SR5".into(), page: 1 }), Err(OpenError::NotLinked(_))));
        let back = SourcebookLibrary::from_xml(&lib.to_xml());
        assert_eq!(back.books, lib.books);
        assert_eq!(back.viewer, lib.viewer);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn wine_registry_import() {
        let dir = std::env::temp_dir().join(format!("chummer-reg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("user.reg"),
            "[Software\\\\Chummer5] 1\n\"pdfapppath\"=\"x\"\n\n[Software\\\\Chummer5\\\\Sourcebook] 1\n#time=1\n\"2050\"=\"|0\"\n\"CF\"=\"Z:\\\\home\\\\me\\\\Chrome Flesh.pdf|1\"\n\"RG\"=\"C:\\\\books\\\\rg.pdf|-2\"\n\n[Software\\\\Other] 1\n\"X\"=\"Z:\\\\no.pdf|0\"\n",
        )
        .unwrap();
        let got = import_from_wine(&dir).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], ("CF".into(), PathBuf::from("/home/me/Chrome Flesh.pdf"), 1));
        assert_eq!(got[1], ("RG".into(), dir.join("drive_c/books/rg.pdf"), -2));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn scan_dir(files: &[&str]) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("chummer-scan-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        dir
    }

    fn book(code: &str, name: &str, text: Option<(i32, &str)>) -> BookInfo {
        BookInfo { code: code.into(), name: name.into(), match_text: text.map(|(p, t)| (p, t.to_owned())), permanent: false }
    }

    #[test]
    fn folder_scan_matches_titles() {
        let dir = scan_dir(&["Shadowrun 5e - Chrome Flesh.pdf", "Shadowrun 5e - Core Rulebook (2nd Printing).pdf", "Shadowrun 4e - Vice.pdf", "Shadowrun 5e - Run & Gun.pdf", "notes.txt"]);
        let books = vec![
            book("SR5", "Shadowrun 5th Edition", None),
            book("CF", "Chrome Flesh", None),
            book("V", "Vice", None),
            book("RG", "Run and Gun", None),
        ];
        let mut got: Vec<String> = scan_folder(&dir, &books).into_iter().map(|(c, _)| c).collect();
        got.sort();
        assert_eq!(got, vec!["CF", "RG", "SR5"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn folder_scan_by_text() {
        let dir = scan_dir(&[
            "Shadowrun 5e - Data Trails.pdf",
            "E-CAT27003E_SG-Errata.pdf",
            "Shadowrun 6e - Krime Katalog.pdf",
            "Shadowrun 4e - Krime Katalog.pdf",
            "Shadowrun 5e - Coyotes.pdf",
            "Zz Data Trails.pdf",
        ]);
        let books = vec![
            book("DT", "Data Trails", None),
            book("DTD", "Data Trails (Dissonant Echoes)", Some((3, "The Matrix is the vast, wild"))),
            book("SGE", "Street Grimoire Errata", Some((2, "PROTECT VEHICLE SUB-HEADER"))),
            book("KK", "Krime Katalog", Some((2, "KRIME!!!!!!!"))),
            book("X", "Short Text", Some((1, "KRIME"))),
        ];
        // Page texts per file; Data Trails has Dissonant Echoes two pages late.
        let pages = |p: &Path, _n: usize| -> Option<Vec<String>> {
            let name = p.file_name()?.to_string_lossy().to_string();
            let v = |pages: &[&str]| Some(pages.iter().map(|s| s.to_string()).collect());
            match name.as_str() {
                "Shadowrun 5e - Data Trails.pdf" => v(&["cover", "credits", "intro", "", "The Matrix is the vast, wild, and wooly frontier"]),
                "E-CAT27003E_SG-Errata.pdf" => v(&["errata", "PROTECT VEHICLE SUB-HEADER"]),
                "Shadowrun 6e - Krime Katalog.pdf" => v(&["", "KRIME!!!!!!!"]),
                // "Short Text"'s text, but the name doesn't carry the title.
                "Shadowrun 5e - Coyotes.pdf" => v(&["KRIME"]),
                _ => v(&["nothing to see"]),
            }
        };
        let res = scan(&dir, &books, pages);
        let got = |code: &str| res.found.iter().find(|f| f.code == code).cloned();
        assert!(!got("DT").unwrap().by_text);
        let dtd = got("DTD").unwrap();
        assert!(dtd.by_text && dtd.offset == Some(2) && dtd.path.ends_with("Shadowrun 5e - Data Trails.pdf"));
        assert_eq!(got("SGE").unwrap().offset, Some(0));
        assert!(got("KK").unwrap().path.ends_with("Shadowrun 6e - Krime Katalog.pdf"));
        assert!(got("X").is_none(), "short text without the title in the name");
        let why = |f: &str| res.unmatched.iter().find(|(p, _)| p.ends_with(f)).map(|(_, w)| w.clone());
        assert_eq!(why("Shadowrun 4e - Krime Katalog.pdf"), Some(Unmatched::OtherEdition));
        assert_eq!(why("Shadowrun 5e - Coyotes.pdf"), Some(Unmatched::NoBook));
        assert_eq!(why("Zz Data Trails.pdf"), Some(Unmatched::Duplicate("DT".into())));
        std::fs::remove_dir_all(&dir).ok();
    }
}

#[cfg(test)]
mod viewer_tests {
    use super::*;

    #[test]
    fn known_programs_open_at_the_page() {
        let firefox = page_command(Path::new("/usr/bin/firefox"), "/books/Run Faster.pdf", "12").unwrap();
        assert_eq!(firefox, vec!["/usr/bin/firefox".to_string(), "file:///books/Run%20Faster.pdf#page=12".into()]);
        let vivaldi = page_command(Path::new("/usr/bin/vivaldi-stable"), "/b.pdf", "3").unwrap();
        assert_eq!(vivaldi[1], "file:///b.pdf#page=3");
        assert_eq!(file_url("C:\\Books\\SR5 #1.pdf", "7"), "file:///C:/Books/SR5%20%231.pdf#page=7");
        let sumatra = page_command(Path::new("C:/Tools/SumatraPDF.exe"), "C:\\b.pdf", "5").unwrap();
        assert_eq!(sumatra[1..], ["-page".to_string(), "5".into(), "C:\\b.pdf".into()]);
        let zathura = page_command(Path::new("/usr/bin/zathura"), "/b.pdf", "9").unwrap();
        assert_eq!(zathura[1..], ["--page=9".to_string(), "/b.pdf".into()]);
        assert!(page_command(Path::new("/usr/bin/gimp"), "/b.pdf", "1").is_none(), "unknown: no page");
    }
}
