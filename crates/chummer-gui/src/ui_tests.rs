//! Headless UI tests: the whole `App` driven through `egui::Context::run`
//! with synthesized input, no window or display. They look for panics
//! (index, unwrap, egui's debug asserts) and check a few interactions:
//!
//! * the render matrix: every Workspace section (including At the table
//!   and History) for the fixtures, at two sizes in both themes, then
//!   every item in the item inspector;
//! * Home, the Master Index and a GM screen with members, the tool
//!   windows and dialogs, the New Character wizard for each preset;
//! * the command palette, the inline catalog, undo and redo, closing a
//!   changed document, switching documents;
//! * seeded random clicks on every page ("monkey"), and windows far
//!   below the minimum size.
//!
//! A panic is caught per (fixture, page) and every one is listed
//! before the test fails. Known GUI bugs are skipped where they would
//! fail a sweep and have an `#[ignore = "GUI BUG: ..."]` repro test.
//!
//! By default a spread of fixtures runs (about a minute in debug). Set
//! `CHUMMER_UI_FULL=1` for every fixture, both themes at each size plus
//! the app's minimum size, more random clicks (also at the narrow size)
//! and every wizard preset: about 15 minutes.
//!
//! Config and data go to a scratch directory (XDG_CONFIG_HOME,
//! XDG_DATA_HOME) and the fixtures are opened from copies, so nothing the
//! app saves touches the user's files or the repository. DISPLAY,
//! WAYLAND_DISPLAY and the session bus are cleared, so a file dialog
//! cannot open on the desktop.

use std::cell::RefCell;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use chummer_core::engine::Engine;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};

use crate::theme::{self, ThemeKind};
use crate::view::{Tab, TABS};
use crate::workspace::Section;
use crate::{App, Home};

// ----- environment -----

/// The scratch directory, set up once: config and data dirs, fixture
/// copies.
fn scratch() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let base = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let root = base.join("chummer-ui-tests");
        // Leftovers of earlier runs whose process is gone.
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let gone = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).is_some_and(|pid| cfg!(target_os = "linux") && !Path::new(&format!("/proc/{pid}")).exists());
            if gone {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let dir = root.join(std::process::id().to_string());
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["config", "data", "fixtures"] {
            std::fs::create_dir_all(dir.join(sub)).expect("scratch dir");
        }
        // Edition 2021: set_var is safe; std's env lock covers std readers.
        std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        // The character library: never the user's own.
        std::env::set_var("CHUMMER_LIBRARY", dir.join("library"));
        // No display and no session bus: a file dialog (rfd: the portal,
        // then zenity) or xdg-open reached by a click fails at once
        // instead of showing up on the desktop.
        std::env::remove_var("DISPLAY");
        std::env::remove_var("WAYLAND_DISPLAY");
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/chummer-ui-tests");
        let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chummer-core/tests");
        for src in [core.join("fixtures"), core.join("chum5lz")] {
            for e in std::fs::read_dir(&src).into_iter().flatten().flatten() {
                let p = e.path();
                if chummer_core::chum5lz::is_character_file(&p) {
                    std::fs::copy(&p, dir.join("fixtures").join(e.file_name())).expect("copy fixture");
                }
            }
        }
        install_panic_hook();
        dir
    })
}

/// Every fixture copy, sorted by name.
fn all_fixtures() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(scratch().join("fixtures")).unwrap().flatten().map(|e| e.path()).collect();
    v.sort();
    assert!(v.len() >= 30, "expected the chummer-core fixtures, found {}", v.len());
    v
}

/// A copy of `path` for this thread only: background jobs are keyed by
/// file path across the process, so two tests opening the same file at
/// once would take each other's results.
fn own_copy(path: &Path) -> PathBuf {
    // A folder of its own for each opening: what a test writes (an
    // imported .chumrs, saves) never reaches another test's copy.
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let tid = format!("{:?}", std::thread::current().id()).replace(['(', ')'], "");
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = scratch().join(format!("own-{tid}-{n}"));
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join(path.file_name().expect("a file"));
    std::fs::copy(path, &p).expect("copy fixture");
    p
}

fn fixture(name: &str) -> PathBuf {
    let p = scratch().join("fixtures").join(name);
    assert!(p.exists(), "no fixture {name}");
    p
}

/// A fixture made an A.I. (Advanced Programs shown): a copy with `<ai>`.
fn ai_fixture(name: &str) -> PathBuf {
    let text = std::fs::read_to_string(fixture(name)).unwrap();
    let text = text.replacen("<created>False</created>", "<created>False</created>\n  <ai>True</ai>", 1);
    let p = scratch().join(format!("ai-{name}"));
    std::fs::write(&p, text).unwrap();
    p
}

/// A spread of fixtures for the default run: creation and career,
/// magician, adept, technomancer, AI, critter, vehicles, compressed.
/// The two career characters (slow pages) land in different shards.
const DEFAULT_FIXTURES: &[&str] = &[
    "Munin_Career.chum5",
    "Munin.chum5",
    "Soma (Career).chum5",
    "Apex Predator.chum5",
    "Rez0luti0n2.0.chum5",
    "Spirit_Warden.chum5",
    "Mittens Chargen.chum5",
    "SCSi.chum5",
    "fixer-chummer.chum5lz",
];

fn full() -> bool {
    std::env::var("CHUMMER_UI_FULL").is_ok_and(|v| !v.is_empty() && v != "0")
}

fn matrix_fixtures() -> Vec<PathBuf> {
    if full() {
        all_fixtures()
    } else {
        DEFAULT_FIXTURES.iter().map(|n| fixture(n)).collect()
    }
}

// ----- panic capture -----

thread_local! {
    /// While set, panics on this thread are recorded here instead of
    /// printed: "message at file:line" plus the chummer frames.
    static CAPTURE: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

fn install_panic_hook() {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let capturing = CAPTURE.with(|c| c.borrow().is_some());
        if !capturing {
            previous(info);
            return;
        }
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "<non-string panic>".into());
        let loc = info.location().map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column())).unwrap_or_default();
        // The app's own frames, innermost first, to name the caller of a
        // panic inside std or egui.
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        if std::env::var_os("UI_TESTS_BT").is_some() {
            eprintln!("{bt}");
        }
        let frames: Vec<String> = bt
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("at ") && (l.starts_with("at ./") || l.contains("chummer-gui/src")) && !l.contains("ui_tests.rs"))
            .take(4)
            .map(|l| l.trim_start_matches("at ").to_owned())
            .collect();
        let text = if frames.is_empty() { format!("{msg} at {loc}") } else { format!("{msg} at {loc} (via {})", frames.join(" <- ")) };
        CAPTURE.with(|c| {
            if let Some(v) = c.borrow_mut().as_mut() {
                v.push(text);
            }
        });
    }));
}

/// Runs `f`; on a panic returns the recorded message.
fn guarded<R>(f: impl FnOnce() -> R) -> Result<R, String> {
    CAPTURE.with(|c| *c.borrow_mut() = Some(Vec::new()));
    let r = panic::catch_unwind(AssertUnwindSafe(f));
    let msgs = CAPTURE.with(|c| c.borrow_mut().take()).unwrap_or_default();
    r.map_err(|_| msgs.first().cloned().unwrap_or_else(|| "panic (no message)".into()))
}

// ----- the harness -----

const WIDE: Vec2 = Vec2::new(1600.0, 1000.0);
const NARROW: Vec2 = Vec2::new(700.0, 900.0);
/// The smallest window the app asks for.
const MIN: Vec2 = Vec2::new(800.0, 500.0);

/// An `App` and its egui context, drawn frame by frame.
struct Harness {
    ctx: egui::Context,
    app: App,
    size: Vec2,
    time: f64,
    /// The last frame's text: (text, rectangle).
    texts: Vec<(String, Rect)>,
    /// Textures and the last frame's meshes, for [`Harness::shot`].
    raster: raster::Raster,
    prims: Vec<egui::epaint::ClippedPrimitive>,
    /// The last frame's shapes, kept when asked for (`keep_shapes`).
    shapes: Vec<egui::epaint::ClippedShape>,
    keep_shapes: bool,
    /// Modifier keys held down (Ctrl, Shift...) for the frames drawn.
    mods: Modifiers,
}

impl Harness {
    fn new(kind: ThemeKind) -> Harness {
        scratch();
        // Dice settled at once: what the tests read does not wait for
        // the animation.
        crate::dice_anim::set_still(true);
        let engine = Engine::load().expect("game data (resources/data) must be present for the UI tests");
        // Its own settings folder: presets other tests made (in this run)
        // are not in its lists or its shots.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = scratch().join("settings").join(N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string());
        std::fs::create_dir_all(&dir).expect("a settings folder");
        let engine = engine.with_settings_dir(Some(dir)).expect("its settings folder");
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let mut app = App::new(&cc, engine, Vec::new(), None, Some(kind), None);
        assert_eq!(app.appearance.kind(), kind);
        // The chat panel starts folded (tests that show it open it): the
        // pages keep the room the other tests expect.
        app.ws.chat_folded = Some(true);
        // Its own device key: parallel tests do not race for one key file.
        app.online.set_secret(chummer_net::SecretKey::generate());
        // Local campaigns run on a server in the app, as the app ships
        // (a folder of its own: `Harness::host`).
        let mut h = Harness { ctx, app, size: WIDE, time: 0.0, texts: Vec::new(), raster: Default::default(), prims: Vec::new(), shapes: Vec::new(), keep_shapes: false, mods: Modifiers::NONE };
        h.host();
        h.frame(Vec::new());
        h
    }

    /// Switch theme without saving it.
    fn set_kind(&mut self, kind: ThemeKind) {
        self.app.appearance = self.app.appearance.with_kind(kind);
        theme::apply(&self.ctx, &theme::Theme::of(kind));
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 30.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            predicted_dt: 1.0 / 30.0,
            focused: true,
            events,
            modifiers: self.mods,
            ..Default::default()
        };
        let app = &mut self.app;
        let out = self.ctx.run(input, |ctx| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::update(app, ctx, &mut frame);
        });
        self.texts.clear();
        for cs in &out.shapes {
            collect_text(&cs.shape, cs.clip_rect, &mut self.texts);
        }
        self.raster.apply(&out.textures_delta);
        if self.keep_shapes {
            self.shapes = out.shapes.clone();
        }
        // Tessellation catches bad geometry (NaN rectangles and the like).
        self.prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
    }

    /// Draw a frame and save it as `name`.png in `$CHUMMER_SHOTS` (or
    /// target/shots).
    fn shot(&mut self, name: &str) {
        self.frames(2);
        let dir = std::env::var_os("CHUMMER_SHOTS").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shots"));
        let bg = theme::current(&self.ctx).palette.panel;
        // (`size` is in points: with a UI size set, the picture is larger.)
        let ppp = self.ctx.pixels_per_point();
        self.raster.render(&self.prims, ppp, [(self.size.x * ppp) as usize, (self.size.y * ppp) as usize], bg, &dir.join(format!("{name}.png")));
    }

    /// A frame where the window is asked to close (the user quits).
    fn frame_close(&mut self) {
        self.time += 1.0 / 30.0;
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.time), predicted_dt: 1.0 / 30.0, focused: true, modifiers: self.mods, ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        let app = &mut self.app;
        let out = self.ctx.run(input, |ctx| {
            let mut frame = eframe::Frame::_new_kittest();
            eframe::App::update(app, ctx, &mut frame);
        });
        self.texts.clear();
        for cs in &out.shapes {
            collect_text(&cs.shape, cs.clip_rect, &mut self.texts);
        }
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        let ev = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.frame(vec![ev(true), ev(false)]);
    }

    fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
    }

    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }

    /// A middle click at `pos`.
    fn middle_click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Middle, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }

    /// Where the last frame drew `text` (exactly, ignoring surrounding
    /// spaces); the last one drawn, which is the topmost.
    fn find_text(&self, text: &str) -> Option<Rect> {
        self.texts.iter().rev().find(|(t, _)| t.trim() == text.trim()).map(|(_, r)| *r)
    }

    /// The topmost text drawn last frame that satisfies `pred`.
    fn find_where(&self, pred: impl Fn(&str) -> bool) -> Option<Rect> {
        self.texts.iter().rev().find(|(t, _)| pred(t)).map(|(_, r)| *r)
    }

    fn count(&self, text: &str) -> usize {
        self.texts.iter().filter(|(t, _)| t.trim() == text.trim()).count()
    }

    fn on_screen(&self) -> Vec<&str> {
        self.texts.iter().map(|(t, _)| t.as_str()).collect()
    }

    /// Frames until `find`'s rect holds still over two frames (a dialog
    /// being placed, a list still sorting, something sliding in), at most
    /// a few; its rect then.
    fn settled(&mut self, find: impl Fn(&Self) -> Option<Rect>) -> Option<Rect> {
        let mut last = find(self);
        let mut still = 0;
        for _ in 0..12 {
            self.frame(Vec::new());
            let now = find(self);
            if now.is_some() && now == last {
                still += 1;
                if still >= 2 {
                    break;
                }
            } else {
                still = 0;
            }
            last = now;
        }
        last
    }

    /// Click the text `label` (e.g. a button or tab caption), once it
    /// holds still.
    fn click_text(&mut self, label: &str) {
        let r = self.settled(|h| h.find_text(label)).unwrap_or_else(|| panic!("no text {label:?} on screen; shown: {:?}", self.on_screen()));
        self.click_at(r.center());
    }

    /// Click the topmost text that satisfies `pred`, once it holds still.
    fn click_where(&mut self, what: &str, pred: impl Fn(&str) -> bool) {
        let r = self.settled(|h| h.find_where(&pred)).unwrap_or_else(|| panic!("no text like {what} on screen; shown: {:?}", self.on_screen()));
        self.click_at(r.center());
    }

    /// Opens a character (it loads on a background thread) and waits for
    /// its tab.
    fn open(&mut self, path: &Path) -> usize {
        let path = own_copy(path);
        let before = self.app.views.len();
        self.app.open(&path);
        self.wait_loaded(before + 1);
        assert_eq!(self.app.views.len(), before + 1, "opening {}: {:?}", path.display(), self.app.status);
        self.app.views.len() - 1
    }

    /// Draws frames until `n` characters are open (loads finish on other
    /// threads) or a minute passed.
    /// Local campaigns run on a server in this app (a folder of its own).
    fn host(&mut self) {
        static HOSTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = scratch().join(format!("host-{}", HOSTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        self.app.online.set_host_dir(Some(dir));
    }

    fn wait_loaded(&mut self, n: usize) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.app.views.len() < n && std::time::Instant::now() < end {
            self.frame(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Close everything a click may have opened, and every character.
    fn reset(&mut self) {
        // A random click may have started loading a file (Recent, Open):
        // let those loads land before closing, or the character appears
        // after the reset and the next open finds it already open.
        crate::bg::wait("load:", std::time::Duration::from_secs(60));
        self.frame(Vec::new());
        self.close_all();
        let a = &mut self.app;
        (a.show_dice, a.show_initiative, a.show_print, a.show_export) = (false, false, false, false);
        a.show_knowledge = false;
        a.ws.settings_part = None;
        a.wizard = None;
        a.critter = None;
        a.home = None;
        a.online.show_settings = false;
        a.online.join = None;
        a.ws.palette.close();
        egui::Popup::close_all(&self.ctx);
        self.frame(Vec::new());
    }

    /// Close the tool windows.
    fn reset_windows(&mut self) {
        let a = &mut self.app;
        (a.show_dice, a.show_initiative, a.show_print, a.show_export) = (false, false, false, false);
        a.show_knowledge = false;
        self.frame(Vec::new());
    }

    /// Close every character tab without asking.
    fn close_all(&mut self) {
        while !self.app.views.is_empty() {
            self.app.close_tab(0, true);
        }
        self.app.pending = None;
    }

    fn palette_pick(&mut self, query: &str) {
        self.key(Key::K, Modifiers::COMMAND);
        assert!(self.app.ws.palette.open, "Ctrl+K opens the palette");
        self.frame(Vec::new());
        self.type_text(query);
        self.frames(2);
        // The game-data entries are built on another thread.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.app.ws.palette.needs_records() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.frame(Vec::new());
        }
        self.frame(Vec::new());
        self.key(Key::Enter, Modifiers::NONE);
        assert!(!self.app.ws.palette.open, "Enter runs the entry and closes the palette");
    }
}

fn collect_text(shape: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, clip, out)),
        egui::Shape::Text(t) => {
            let r = t.galley.rect.translate(t.pos.to_vec2());
            if r.intersects(clip) {
                out.push((t.galley.text().to_owned(), r.intersect(clip)));
            }
        }
        _ => {}
    }
}


// ----- the render matrix -----

/// How one matrix test draws each page.
#[derive(Clone, Copy)]
struct Matrix {
    /// (size, theme) passes per page.
    passes: &'static [(Vec2, ThemeKind)],
}

const FRAMES: usize = 3;
/// The fixtures are split over this many tests, so they run in
/// parallel.
const SHARDS: usize = 4;

const PASSES: &[(Vec2, ThemeKind)] = &[(WIDE, ThemeKind::Dark), (NARROW, ThemeKind::Light)];
const FULL: &[(Vec2, ThemeKind)] = &[(WIDE, ThemeKind::Dark), (NARROW, ThemeKind::Dark), (MIN, ThemeKind::Dark), (WIDE, ThemeKind::Light), (NARROW, ThemeKind::Light)];

impl Matrix {
    fn new() -> Matrix {
        Matrix { passes: if full() { FULL } else { PASSES } }
    }
}

/// Every section of the sidebar for character `i`.
fn pages(h: &Harness, i: usize) -> Vec<Section> {
    h.app.views[i].ws_nav(&h.app.lang).into_iter().flat_map(|g| g.items.into_iter().map(|it| it.section)).collect()
}

/// Workspace: go to Play or History, which only the sidebar and the
/// palette reach. Clicks the sidebar entry when it is on screen.
fn go_special(h: &mut Harness, s: Section) {
    let label = h.app.lang.tr(s.label());
    h.size = WIDE;
    h.frame(Vec::new());
    if let Some(r) = h.find_text(&label) {
        h.click_at(r.center());
        h.frame(Vec::new());
    }
    if h.app.ws_shown_section() != s {
        // Not on screen, or covered by a window.
        h.palette_pick(&label);
        h.frame(Vec::new());
    }
    assert_eq!(h.app.ws_shown_section(), s, "went to {label}; shown: {:?}", h.on_screen());
}

/// Go to `s` on character `i` and draw it in every pass.
fn draw_page(h: &mut Harness, i: usize, s: Section, m: Matrix) {
    match s {
        Section::Page(_) | Section::Gear(_) | Section::Review => h.app.views[i].ws_go(s),
        Section::Play | Section::History => go_special(h, s),
        _ => unreachable!("not a character section: {s:?}"),
    }
    for &(size, kind) in m.passes {
        h.size = size;
        h.set_kind(kind);
        h.frames(FRAMES);
    }
    let want = match s {
        Section::Page(t) => Some(t),
        Section::Gear(_) => Some(Tab::StreetGear),
        _ => None,
    };
    if let Some(want) = want {
        assert_eq!(h.app.views[i].ws_tab(), want, "the page fell back to another tab");
    }
}

/// Known GUI bugs the matrix skips: (fixture or "*", section label,
/// why). Each has an `#[ignore]` repro test below.
const KNOWN: &[(&str, &str, &str)] = &[];

fn known(fixture: &str, s: Section) -> Option<&'static str> {
    KNOWN.iter().find(|(f, sec, _)| (*f == "*" || *f == fixture) && *sec == s.label()).map(|k| k.2)
}

/// Draws every page of every fixture in shard `shard`; one report of
/// all the (fixture, page) pairs that panicked.
fn run_matrix(shard: usize) {
    let m = Matrix::new();
    let fixtures: Vec<PathBuf> = matrix_fixtures().into_iter().enumerate().filter(|(n, _)| n % SHARDS == shard).map(|(_, p)| p).collect();
    let first = m.passes[0].1;
    let mut failures: Vec<String> = Vec::new();
    let mut drawn = 0usize;
    for path in &fixtures {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        // A fresh app per fixture (the engine loads in well under a second).
        let mut h = Harness::new(first);
        let opened = guarded(|| {
            let i = h.open(path);
            h.frames(2);
            i
        });
        let i = match opened {
            Ok(i) => i,
            Err(e) => {
                failures.push(format!("{name} opening: {e}"));
                continue;
            }
        };
        let creating = !h.app.views[i].ch().created;
        for s in pages(&h, i) {
            if let Some(why) = known(&name, s) {
                eprintln!("skipping known GUI bug: {name} {}: {why}", s.label());
                continue;
            }
            let r = guarded(|| {
                draw_page(&mut h, i, s, m);
                // The guide shows while creating.
                if creating && s == Section::Page(Tab::Common) {
                    h.app.views[i].set_guided(true);
                    h.frames(FRAMES);
                    h.app.views[i].set_guided(false);
                    h.frames(1);
                }
            });
            drawn += 1;
            if let Err(e) = r {
                failures.push(format!("{name} {}: {e}", s.label()));
                // The app (and the engine's mutexes) may be poisoned.
                h = Harness::new(first);
                if guarded(|| h.open(path)).is_err() {
                    break;
                }
            }
        }
        // Every item in the item inspector/editor.
        if h.app.views.len() == 1 {
            let items = h.app.views[0].ws_items(&h.app.lang);
            for it in items {
                if it.section == Section::Page(Tab::Skills) && h.app.views[0].ch().created {
                    continue;
                }
                let r = guarded(|| {
                    h.size = WIDE;
                    h.app.views[0].ws_show_item(it.section, &it.guid);
                    h.frames(2);
                });
                if let Err(e) = r {
                    failures.push(format!("{name} item {:?} ({}) in {}: {e}", it.name, it.list, it.section.label()));
                    h = Harness::new(first);
                    if guarded(|| h.open(path)).is_err() {
                        break;
                    }
                }
            }
        }
        if let Err(e) = guarded(|| {
            h.close_all();
            h.frames(1);
        }) {
            failures.push(format!("{name} closing: {e}"));
        }
    }
    eprintln!("shard {shard}: drew {drawn} pages of {} fixtures", fixtures.len());
    assert!(failures.is_empty(), "{} page(s) panicked:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn workspace_pages_shard_0() {
    run_matrix(0);
}
#[test]
fn workspace_pages_shard_1() {
    run_matrix(1);
}
#[test]
fn workspace_pages_shard_2() {
    run_matrix(2);
}
#[test]
fn workspace_pages_shard_3() {
    run_matrix(3);
}

// ----- home, campaign, windows -----

/// A campaign file with two players and an NPC from the fixtures.
fn campaign_file() -> PathBuf {
    use chummer_core::campaign::{Campaign, Encounter, Member, MemberKind};
    use chummer_core::character::Character;
    let path = scratch().join(format!("ui-{:?}.chummercampaign", std::thread::current().id()).replace(['(', ')'], ""));
    let mut c = Campaign::new("UI test");
    c.encounters.push(Encounter::new("Encounter 1"));
    for (f, kind, player) in [("Munin_Career.chum5", MemberKind::Character, "Anna"), ("Soma (Career).chum5", MemberKind::Character, "Ben"), ("Ghile Mear.chum5", MemberKind::Npc, "")] {
        let ch = Character::load(&fixture(f)).unwrap();
        c.add(Member { player: player.into(), ..Member::embedded(kind, &ch) });
    }
    c.save(&path).unwrap();
    path
}

fn sizes(h: &mut Harness, n: usize) {
    for size in [WIDE, NARROW] {
        h.size = size;
        h.frames(n);
    }
}

fn home_and_campaign(kind: ThemeKind) {
    let mut h = Harness::new(kind);
    // Home with nothing open, then with recent files.
    for home in [Home::Roster, Home::MasterIndex] {
        h.app.home = Some(home);
        sizes(&mut h, FRAMES);
    }
    h.app.recent = vec![fixture("Munin.chum5"), scratch().join("missing.chum5")];
    h.app.home = Some(Home::Roster);
    sizes(&mut h, FRAMES);
    // A new, empty campaign; then one with members.
    h.app.new_campaign();
    h.frames(2);
    assert!(h.find_text("Only on this computer").is_some(), "{:?}", h.on_screen());
    h.app.new_campaign_form = None;
    h.app.create_campaign("Test Run", None);
    assert_eq!(h.app.home, Some(Home::Campaign));
    assert!(h.app.gm.as_ref().unwrap().path.is_some(), "saved in the Campaigns folder");
    sizes(&mut h, FRAMES);
    assert!(h.app.close_campaign(true));
    h.app.open_campaign(&campaign_file());
    assert!(h.app.gm.is_some(), "{:?}", h.app.status);
    sizes(&mut h, FRAMES);
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        gm.add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
        gm.roll_initiative(views);
    }
    sizes(&mut h, FRAMES);
    // A member in its own tab, then back to the GM screen.
    let id = h.app.gm.as_ref().unwrap().campaign.members[0].id;
    h.app.open_member(id);
    assert_eq!(h.app.views.len(), 1);
    sizes(&mut h, FRAMES);
    h.app.close_tab(0, false);
    assert!(h.app.views.is_empty());
    assert_eq!(h.app.home, Some(Home::Campaign));
    sizes(&mut h, FRAMES);
    assert!(h.app.close_campaign(true));
    sizes(&mut h, 1);
}

#[test]
fn workspace_home_and_campaign() {
    home_and_campaign(ThemeKind::Dark);
}

/// A joined campaign whose server speaks another version: the start
/// screen says whose app is older, and not to ask for a new invite link.
/// No network: the session points at a closed port and is never synced.
#[test]
fn player_sees_version_refusal() {
    use chummer_net::wire::DenyReason;
    let kind = ThemeKind::Dark;
    let mut h = Harness::new(kind);
    let session = {
        let rt = h.app.online.handle();
        let key = chummer_net::SecretKey::generate();
        let link = chummer_net::invite::InviteLink { server: "http://127.0.0.1:9".parse().unwrap(), campaign: chummer_net::invite::CampaignId::random(), member: None };
        let _g = rt.enter();
        chummer_sync::PlayerSession::new(key, h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).expect("a session")
    };
    let reason = DenyReason::VersionGap { client: 6, server: 7, client_app: "0.7.0".into(), server_app: "0.8.0".into() };
    session.replica().set_denied(Some(reason));
    h.app.online.joined.push(crate::online::JoinedCampaign { key: "versiontest".into(), session, gm: false });
    h.app.home = Some(Home::Roster);
    h.size = WIDE;
    h.frames(FRAMES);
    let text = "Your chummer-rs is older than the campaign's server (version 0.8.0; yours is 0.7.0). Update chummer-rs.";
    assert!(h.find_where(|t| t.contains(text)).is_some(), "{kind:?}: {:?}", h.on_screen());
    assert!(h.find_text("It connects again once you and the GM use the same version of chummer-rs.").is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("Ask your GM for a new invite link, then join with it.").is_none(), "{:?}", h.on_screen());
    sizes(&mut h, FRAMES);
    h.app.online.joined.pop().unwrap().session.close();
}

/// An authority server of its own for a test (its own folder), with this
/// app's device as its admin; returns its address.
fn test_server(h: &mut Harness) -> (chummer_net::invite::ServerUrl, chummer_sync::server::Server) {
    test_server_with(h, false)
}

/// [`test_server`], serving AI assistants (`ai`) as an authority server
/// does.
fn test_server_with(h: &mut Harness, ai: bool) -> (chummer_net::invite::ServerUrl, chummer_sync::server::Server) {
    let dir = scratch().join(format!("server-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::remove_dir_all(&dir);
    let server = chummer_sync::server::Server::open(&dir, h.app.engine.clone(), None).expect("a server");
    if ai {
        server.enable_ai();
    }
    let me = h.app.online.secret().unwrap().public();
    server.add_admin(me, "GM").unwrap();
    let rt = h.app.online.handle();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let url: chummer_net::invite::ServerUrl = format!("http://{}", listener.local_addr().unwrap()).parse().unwrap();
    rt.spawn(server.clone().serve(listener, std::future::pending()));
    (url, server)
}

/// Member `m`'s document once the campaign's server backs it (frames
/// until then, or a minute).
fn member_online(h: &mut Harness, m: chummer_core::campaign::MemberId) -> &mut crate::doc::Doc {
    for _ in 0..1500 {
        h.frames(1);
        let App { gm, views, .. } = &mut h.app;
        if gm.as_mut().unwrap().member_doc_mut(views, m).is_some_and(|d| d.is_online()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    let App { gm, views, .. } = &mut h.app;
    gm.as_mut().unwrap().member_doc_mut(views, m).filter(|d| d.is_online()).expect("the member backed by the server")
}

/// Put the open campaign online at `url` once it has come in here
/// (frames until then, or a minute).
fn put_online(h: &mut Harness, url: chummer_net::invite::ServerUrl) {
    let mut last = String::new();
    for _ in 0..1500 {
        h.frames(1);
        let App { gm, online, engine, views, .. } = &mut h.app;
        match gm.as_mut().unwrap().put_online(online, engine, views, url.clone()) {
            Ok(()) => return,
            Err(e) => last = e,
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    panic!("could not put the campaign online: {last}");
}

/// Frames until `cond` holds (or a minute passed).
fn frames_until(h: &mut Harness, what: &str, cond: impl Fn(&Harness) -> bool) {
    for _ in 0..1500 {
        h.frames(1);
        if cond(h) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    panic!("timed out waiting for {what}: {:?} {:?}", h.app.status, h.on_screen());
}

/// The test campaign, put online on a server of its own; the GM's
/// session connected with its view of the campaign.
fn online_campaign(h: &mut Harness) -> (std::path::PathBuf, chummer_sync::server::Server) {
    online_campaign_with(h, false)
}

/// [`online_campaign`] on a server that serves AI assistants (`ai`).
fn online_campaign_with(h: &mut Harness, ai: bool) -> (std::path::PathBuf, chummer_sync::server::Server) {
    let (url, server) = test_server_with(h, ai);
    let file = campaign_file();
    h.app.open_campaign(&file);
    put_online(h, url);
    frames_until(h, "the campaign online", |h| h.app.gm.as_ref().unwrap().campaign.server.is_some() && h.app.gm.as_ref().unwrap().is_online());
    assert!(h.app.gm.as_ref().unwrap().campaign.server.is_some(), "the file names the server");
    let n = h.app.gm.as_ref().unwrap().campaign.members.len();
    frames_until(h, "the GM's view", |h| gm_session(h).try_replica().is_some_and(|r| r.gm_state().is_some() && r.characters().count() == n));
    (file, server)
}

fn gm_session(h: &Harness) -> chummer_sync::PlayerSession {
    let g = h.app.gm.as_ref().unwrap();
    let key = g.campaign.server.as_ref().or(g.hosted.as_ref()).unwrap().campaign.clone();
    h.app.online.joined.iter().find(|c| c.gm && c.key == key).expect("the GM's session").session.clone()
}

fn invites(h: &Harness) -> Vec<chummer_sync::msg::InviteInfo> {
    gm_session(h).try_replica().and_then(|r| r.gm_state().map(|g| g.invites.clone())).unwrap_or_default()
}

/// The GM puts a campaign online (on a server), then the Players tab: a
/// new invite with its link, a new link, a revoke, each through the
/// panel's own buttons. The members' characters are backed by the server
/// and open as live tabs.
#[test]
fn gm_puts_a_campaign_online_and_invites() {
    for kind in [ThemeKind::Dark, ThemeKind::Light] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let (_file, _server) = online_campaign(&mut h);
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Players;
        h.frames(3);
        assert!(h.find_text("Connected to the campaign's server").is_some(), "{:?}", h.on_screen());
        assert!(h.find_text("No invites yet.").is_some(), "{:?}", h.on_screen());
        h.click_text("New invite…");
        h.frames(2);
        h.click_text("Name, e.g. Anna");
        h.type_text("Anna");
        h.frames(1);
        h.click_text("Create link");
        frames_until(&mut h, "the link", |h| h.find_text("Link for Anna: send it to that player only.").is_some());
        frames_until(&mut h, "the invite in the GM's view", |h| invites(h).len() == 1);
        assert_eq!(invites(&h).iter().map(|i| i.label.as_str()).collect::<Vec<_>>(), ["Anna"]);
        frames_until(&mut h, "its row", |h| h.find_text("waiting for the player").is_some());
        assert!(h.find_text("waiting for the player").is_some(), "{:?}", h.on_screen());
        // A new link (with its confirmation): the key changes.
        let before = invites(&h)[0].member.clone();
        h.click_text("New link");
        h.frames(30);
        assert!(h.find_where(|t| t.starts_with("Give Anna a new link?")).is_some(), "{:?}", h.on_screen());
        h.click_text("New link");
        frames_until(&mut h, "a new key", |h| invites(h).first().is_some_and(|i| i.member != before));
        // Revoke, confirmed.
        frames_until(&mut h, "the Revoke button", |h| h.find_text("Revoke").is_some());
        h.click_text("Revoke");
        h.frames(30);
        assert!(h.find_where(|t| t.starts_with("Revoke Anna?")).is_some(), "{:?}", h.on_screen());
        h.click_text("Revoke");
        frames_until(&mut h, "the revoke", |h| invites(h).first().is_some_and(|i| i.revoked.is_some()));
        frames_until(&mut h, "revoked on screen", |h| h.find_text("revoked").is_some());
        // A member opens as a live tab.
        let first = h.app.gm.as_ref().unwrap().campaign.members[0].id;
        h.app.open_member(first);
        h.frames(2);
        assert!(h.app.views.iter().any(|v| v.campaign_member == Some(first) && v.doc().is_online()), "backed by the server");
        assert!(h.find_text("Live").is_some(), "the tab says so: {:?}", h.on_screen());
        // Two changes, then Undo twice: each takes back the one before
        // (not the revert just made).
        let vi = h.app.views.iter().position(|v| v.campaign_member == Some(first)).unwrap();
        let karma = |h: &Harness| h.app.views[vi].doc().karma;
        let base = karma(&h);
        let gain = |n: f64| chummer_core::command::Command::ManualExpense { karma: true, gain: true, expense: chummer_core::career::ManualExpense { amount: n, reason: "test".into(), ..Default::default() } };
        h.app.views[vi].doc_mut().apply(gain(5.0)).unwrap();
        h.app.views[vi].doc_mut().apply(gain(7.0)).unwrap();
        frames_until(&mut h, "both changes on the server", |h| h.app.views[vi].doc().sync_state().is_some_and(|s| s.pending == 0) && h.app.views[vi].doc().can_undo());
        assert!(h.app.views[vi].doc_mut().undo().is_some());
        frames_until(&mut h, "the first undo", |h| karma(h) == base + 5);
        frames_until(&mut h, "undo again possible", |h| h.app.views[vi].doc().can_undo());
        assert!(h.app.views[vi].doc_mut().undo().is_some());
        frames_until(&mut h, "the second undo", |h| karma(h) == base);
        h.frames(5);
        assert!(!h.app.views[vi].doc().can_undo(), "nothing of mine left to undo (reverts are not undone)");
        sizes(&mut h, FRAMES);
        assert!(h.app.close_campaign(true));
        h.frames(1);
    }
}

/// An online campaign: a player's roll reaches the GM's chat with the
/// player's name; the GM asks her for a roll with /ask (completed by
/// name), she answers, and the GM's request card shows her hits.
#[test]
fn gm_chat_with_a_player_and_a_roll_request() {
    use chummer_core::dice::RollRecord;
    use chummer_sync::msg::{AdminReply, AdminRequest, ChatBody};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let (pc, pc_name) = {
        let m = &h.app.gm.as_ref().unwrap().campaign.members[0];
        (m.id, m.name.clone())
    };
    let c = crate::gm_screen::online::character_id(pc);
    // Anna, invited with the first member.
    let rt = h.app.online.handle();
    let gm = gm_session(&h);
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let anna = {
        let _g = rt.enter();
        chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
    // The GM screen learns who plays it (the server gave it to Anna).
    let anna_id = anna.replica().me().unwrap().to_string();
    frames_until(&mut h, "the owner in the campaign file", |h| h.app.gm.as_ref().unwrap().campaign.member(pc).unwrap().owner.as_deref() == Some(anna_id.as_str()));
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.member(pc).unwrap().player, "Anna");
    frames_until(&mut h, "Anna's character", |_| anna.try_replica().is_some_and(|r| r.character(&c).is_some()));
    // Anna rolls on her Play screen.
    let roll = RollRecord { at: chummer_core::campaign::now_ms(), label: "Longarms + Agility".into(), pool: 6, limit: Some(5), dice: vec![6, 5, 5, 2, 1, 3], ..Default::default() };
    anna.roll_as(Some(c.clone()), None, roll, false, None);
    frames_until(&mut h, "her roll in the GM's chat", |h| h.find_where(|t| t.starts_with("Longarms + Agility")).is_some());
    let got = h.app.gm.as_ref().unwrap().rolls().iter().find(|r| r.rec.label == "Longarms + Agility").cloned().expect("the roll");
    assert_eq!((got.player.as_deref(), got.member), (Some("Anna"), Some(pc)));
    // /ask, completed with Tab.
    h.click_text("Message, or / for commands");
    let first = pc_name.chars().take(3).collect::<String>();
    h.type_text(&format!("/ask @{first}"));
    h.frames(2);
    h.key(Key::Tab, Modifiers::NONE);
    h.type_text("Agil");
    h.frames(2);
    h.key(Key::Tab, Modifiers::NONE);
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    // The GM's request card: the roll type, a row per character asked.
    frames_until(&mut h, "the request card", |h| h.find_text("waiting").is_some() && h.find_text("Agility").is_some());
    frames_until(&mut h, "Anna's request", |_| anna.try_replica().is_some_and(|r| r.chat().iter().any(|l| matches!(l.body, ChatBody::Request(_)))));
    // Anna's app: her character's At the table page has the campaign
    // chat with the GM's request and a Roll button.
    let mut hp = Harness::new(ThemeKind::Dark);
    hp.size = WIDE;
    // (The campaign chat is the character page's chat panel.)
    hp.app.ws.chat_folded = Some(false);
    hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
    hp.app.open_player(0, c.clone());
    let ws_id = hp.app.views.last().expect("her tab").ws_id();
    hp.app.ws_go(crate::workspace::DocKey::Character(ws_id), crate::workspace::Section::Play);
    frames_until(&mut hp, "the Roll button", |hp| hp.find_text("Roll").is_some() && hp.find_text(&pc_name).is_some());
    assert!(hp.find_text("Agility").is_some(), "{:?}", hp.on_screen());
    // The Roll button on her character's row of the request card.
    let names: Vec<Rect> = hp.texts.iter().filter(|(t, _)| t.trim() == pc_name).map(|(_, r)| *r).collect();
    let roll = hp.texts.iter().filter(|(t, _)| t.trim() == "Roll").map(|(_, r)| *r).find(|r| names.iter().any(|n| (n.center().y - r.center().y).abs() < 8.0)).expect("a Roll button on her row");
    hp.click_at(roll.center());
    frames_until(&mut hp, "the roll sent", |_| anna.try_replica().is_some_and(|r| r.table_rolls().iter().any(|t| t.request.is_some())));
    // A command of hers rolls from her sheet, without a name.
    hp.click_text("Message, or / for commands");
    hp.type_text("/r t2 agility");
    hp.key(Key::Enter, Modifiers::NONE);
    frames_until(&mut hp, "her own roll", |_| anna.try_replica().is_some_and(|r| r.table_rolls().iter().any(|t| t.roll.title() == "Agility" && t.roll.threshold() == Some(2) && t.roll.pool > 0)));
    // Her side panel (dice, log, the campaign chat with the cards) keeps
    // the width it was dragged to.
    hp.app.ws.inspector = Some(true);
    hp.frames(3);
    let id = egui::Id::new("ws_inspector");
    // Also on a scaled display (sizes round to physical pixels there).
    for (zoom, narrow) in [(1.0, 250.0), (1.0, 300.0), (1.25, 262.0), (1.5, 281.0)] {
        hp.ctx.set_zoom_factor(zoom);
        hp.frames(2);
        let mut st = egui::containers::panel::PanelState::load(&hp.ctx, id).expect("her side panel");
        st.rect.min.x = st.rect.max.x - narrow;
        hp.ctx.data_mut(|d| d.insert_persisted(id, st));
        hp.frames(2);
        let w0 = egui::containers::panel::PanelState::load(&hp.ctx, id).unwrap().rect.width();
        hp.frames(60);
        let w1 = egui::containers::panel::PanelState::load(&hp.ctx, id).unwrap().rect.width();
        assert!((w1 - w0).abs() < 1.0, "zoom {zoom}: the side panel went from {w0} to {w1} (dragged to {narrow})");
    }
    hp.ctx.set_zoom_factor(1.0);
    frames_until(&mut h, "the answer on the GM's card", |h| h.app.gm.as_ref().unwrap().rolls().iter().any(|r| r.request.is_some()));
    // The row shows the result instead of "waiting".
    frames_until(&mut h, "the answer on the card", |h| h.find_text("waiting").is_none());
    hp.app.online.joined.clear();
    sizes(&mut h, FRAMES);
    anna.close();
    assert!(h.app.close_campaign(true));
}

/// The GM's chat on a campaign of this computer: /r rolls dice with the
/// usual notation or a pool, a sheet's roll goes to the selected
/// character, soak offers its damage, /help opens the window.
#[test]
fn gm_chat_local_rolls() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.click_text("Message, or / for commands");
    h.type_text("/r 2d6 + 3");
    h.key(Key::Enter, Modifiers::NONE);
    frames_until(&mut h, "the expression's card", |h| h.find_text("2d6 + 3").is_some());
    h.click_text("Message, or / for commands");
    h.type_text("/sr 6 Perception");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(h.app.gm.as_ref().unwrap().rolls().first().map(|r| (r.rec.pool, r.rec.label.as_str())), Some((6, "Perception")));
    assert!(h.find_text("6d6").is_some() && h.find_text("Perception").is_some(), "the pool card: {:?}", h.on_screen());
    h.click_text("Message, or / for commands");
    h.type_text("/help");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert!(h.find_text("Chat commands").is_some() && h.find_text("Ask for a roll").is_some(), "{:?}", h.on_screen());
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(2);
    // Nobody selected: a roll from a sheet says so, and stays typed.
    let gm = |h: &Harness| h.app.gm.as_ref().unwrap().rolls().first().cloned().unwrap();
    let send = |h: &mut Harness, text: &str| {
        h.type_text(text);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(2);
    };
    h.app.gm.as_mut().unwrap().selected = None;
    h.click_text("Message, or / for commands");
    send(&mut h, "/r Perception t2");
    assert_eq!(gm(&h).rec.pool, 6, "not rolled");
    assert!(h.find_where(|t| t.starts_with("Pick a character")).is_some(), "{:?}", h.on_screen());
    // The selected character rolls, from its sheet; Edge is spent.
    h.app.gm.as_mut().unwrap().select_member(members[0].0);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let r = gm(&h);
    assert_eq!((r.member, r.rec.title(), r.rec.threshold()), (Some(members[0].0), "Perception", Some(2)));
    let left = |h: &Harness| h.app.gm.as_ref().unwrap().edge_left(members[0].0, &h.app.views).0;
    let before = left(&h);
    send(&mut h, "/r Perception edge");
    assert!(gm(&h).rec.edge.is_some());
    assert_eq!(left(&h), before - 1);
    // Soak: the damage left, applied once.
    let taken = |h: &mut Harness| {
        let App { gm, views, .. } = &mut h.app;
        chummer_core::play::ai::physical_filled(gm.as_mut().unwrap().member_doc_mut(views, members[0].0).unwrap())
    };
    let hurt = taken(&mut h);
    send(&mut h, "/r soak 60P -4");
    let (boxes, physical) = crate::gm_screen::rolls::soak_left(&gm(&h), None).unwrap();
    assert!(physical && boxes > 0);
    frames_until(&mut h, "the damage offered", |h| h.find_text("Apply").is_some());
    h.click_text("Apply");
    h.frames(2);
    assert!(taken(&mut h) > hurt, "{boxes} boxes");
    assert!(h.find_text("Applied").is_some() && h.find_text("Apply").is_none());
    // Initiative goes into the encounter.
    {
        let App { gm, views, .. } = &mut h.app;
        gm.as_mut().unwrap().add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
    }
    h.frames(2);
    h.click_text("Message, or / for commands");
    send(&mut h, "/r initiative");
    let c = h.app.gm.as_ref().unwrap().campaign.encounters.iter().flat_map(|e| e.combatants.clone()).find(|c| c.member == Some(members[0].0)).unwrap();
    assert_eq!((gm(&h).rec.score(), gm(&h).rec.dice), (Some(c.score), c.rolled));
    sizes(&mut h, FRAMES);
    assert!(h.app.close_campaign(true));
}

/// The GM screen's campaign (`campaign_file`), opened; returns the
/// members' ids and names.
fn gm_with_campaign(kind: ThemeKind) -> (Harness, Vec<(chummer_core::campaign::MemberId, String)>) {
    let mut h = Harness::new(kind);
    h.size = WIDE;
    h.app.open_campaign(&campaign_file());
    assert!(h.app.gm.is_some(), "{:?}", h.app.status);
    // The board and the card are on the Encounter tab.
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Encounter;
    h.frames(3);
    let members = h.app.gm.as_ref().unwrap().campaign.members.iter().map(|m| (m.id, m.name.clone())).collect();
    (h, members)
}

/// The campaign's front page: a number rolls that pool where only the GM
/// sees it, a caption rolls it for the party, the award goes to those
/// chosen.
#[test]
fn gm_front_page_rolls_and_awards() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    h.size = Vec2::new(1600.0, 1000.0);
    h.app.home = Some(Home::Campaign);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Table;
    h.frames(6);
    assert!(h.find_text("The party").is_some(), "{:?}", h.on_screen());
    let party: Vec<_> = members.iter().filter(|(id, _)| h.app.gm.as_ref().unwrap().campaign.member(*id).is_some_and(|m| m.is_player())).cloned().collect();
    assert!(party.len() >= 2);
    let rolls = |h: &Harness| h.app.gm.as_ref().unwrap().rolls().iter().map(|r| (r.member, r.rec.label.clone(), r.private)).collect::<Vec<_>>();
    // (Captions are upper case.)
    h.click_text("PERCEPTION");
    h.frames(3);
    let now = rolls(&h);
    assert_eq!(now.len(), party.len(), "{now:?}");
    assert!(now.iter().all(|(m, label, private)| m.is_some() && label == "Perception" && *private), "{now:?}");
    // The award: not for the first one.
    let karma = |h: &Harness, id| h.app.gm.as_ref().unwrap().karma_of(id, &h.app.views);
    let before: Vec<_> = party.iter().map(|(id, _)| karma(&h, *id)).collect();
    let career: Vec<usize> = (0..party.len()).filter(|i| before[*i].0).collect();
    assert!(!career.is_empty());
    h.click_where("the award", |t| t.starts_with("Give to"));
    h.frames(3);
    for (i, (id, name)) in party.iter().enumerate() {
        let want = before[i].1 + if career.contains(&i) { 5 } else { 0 };
        assert_eq!(karma(&h, *id).1, want, "{name}");
    }
}

/// The GM chat's "Only on this computer" is a chip that opens the
/// Players page (the one place with "Put online…").
#[test]
fn gm_online_chip_opens_players() {
    let (mut h, _) = gm_with_campaign(ThemeKind::Dark);
    h.app.home = Some(Home::Campaign);
    h.frames(3);
    assert!(h.find_text("Put online…").is_none(), "not in the chat header: {:?}", h.on_screen());
    // On the server in this app: its own state, no players.
    frames_until(&mut h, "the campaign on the server in the app", |h| h.app.gm.as_ref().unwrap().doc_mode());
    assert!(h.find_where(|t| t.contains("players here")).is_none(), "{:?}", h.on_screen());
    h.click_text("On this computer");
    h.frames(3);
    assert_eq!(h.app.gm.as_ref().unwrap().page, crate::gm_screen::drawer::GmPage::Players);
    assert!(h.find_text("Put online…").is_some(), "on the Players page: {:?}", h.on_screen());
    // No invites (nobody reaches the server in this app): never a link to it.
    h.app.gm.as_mut().unwrap().new_invite(&h.app.online);
    h.frames(2);
    assert!(h.find_where(|t| t.contains("127.0.0.1") || t.starts_with("Link for")).is_none(), "{:?}", h.on_screen());
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("dark-gm-on-this-computer");
    }
}

fn in_encounter(h: &Harness, id: chummer_core::campaign::MemberId) -> bool {
    h.app.gm.as_ref().unwrap().campaign.encounters[0].has_member(id)
}

/// The rightmost text `name` (the character drawer is right of the
/// board).
fn leftmost(h: &Harness, name: &str) -> Rect {
    h.texts.iter().filter(|(t, _)| t.trim() == name).map(|(_, r)| *r).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("{name} on screen: {:?}", h.on_screen()))
}

/// Workspace GM screen: drag an NPC from the roster onto the encounter
/// (the board says what a drop does); add a player with its row's add
/// button; rename on the card's title (Esc cancels, Enter renames, and
/// the encounter row follows); roll a pool and see the result card and
/// the tray.
#[test]
fn workspace_gm_add_rename_and_roll() {
    use crate::workspace::icons;
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    let (player, player_name) = members[0].clone();
    let (npc, npc_name) = members[2].clone();
    // Drag the NPC onto the empty board.
    let from = leftmost(&h, &npc_name).center();
    let to = h.find_where(|t| t.starts_with("Add combatants:")).unwrap_or_else(|| panic!("the empty board: {:?}", h.on_screen())).center();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=8 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
    }
    h.frames(1);
    let hint = format!("Add {npc_name} to the encounter");
    assert!(h.find_where(|t| t.contains(&hint)).is_some(), "the board says what a drop does: {:?}", h.on_screen());
    h.frame(vec![button(to, false)]);
    h.frames(2);
    assert!(in_encounter(&h, npc), "dropped onto the encounter ({:?})", h.app.status);
    // The add (⊕) button on the player's row (shown on hover).
    let row = leftmost(&h, &player_name);
    h.frame(vec![Event::PointerMoved(row.center())]);
    h.frames(1);
    let sword = h.texts.iter().filter(|(t, r)| t == icons::PLUS_CIRCLE && (r.center().y - row.center().y).abs() < 10.0).map(|(_, r)| *r).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("an add button on the row: {:?}", h.on_screen()));
    h.click_at(sword.center());
    h.frames(1);
    assert!(in_encounter(&h, player), "the row's button adds it");
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.encounters[0].combatants.len(), 2);
    // Rename on the card's title (the selected member: the player).
    let title = h.texts.iter().filter(|(t, _)| t.trim() == player_name).map(|(_, r)| *r).max_by(|a, b| a.height().total_cmp(&b.height())).unwrap();
    h.click_at(title.center());
    h.frames(1);
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("Nobody");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(1);
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.member(player).unwrap().name, player_name, "Esc keeps the name");
    let title = h.texts.iter().filter(|(t, _)| t.trim() == player_name).map(|(_, r)| *r).max_by(|a, b| a.height().total_cmp(&b.height())).unwrap();
    h.click_at(title.center());
    h.frames(1);
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("Raven");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let gm = h.app.gm.as_ref().unwrap();
    assert_eq!(gm.campaign.member(player).unwrap().name, "Raven");
    assert!(gm.campaign.encounters[0].combatants.iter().any(|c| c.member == Some(player) && c.name == "Raven"), "the encounter row follows");
    assert!(h.count("Raven") >= 3, "roster, encounter row and card: {:?}", h.on_screen());
    // A roll for the member: its card shows it and the chat too.
    {
        let App { gm, views, .. } = &mut h.app;
        gm.as_mut().unwrap().roll_for(Some(player), "Raven", "Defense", 8, views);
    }
    h.frames(2);
    let gm = h.app.gm.as_ref().unwrap();
    assert_eq!(gm.rolls().len(), 1);
    let hits = gm.rolls()[0].roll.hits.to_string();
    assert!(h.count(&hits) >= 2, "the card under the pools and the chat show the hits: {:?}", h.on_screen());
    assert!(h.find_where(|t| t == "hits" || t == "hit").is_some(), "the card's unit: {:?}", h.on_screen());
    assert!(h.app.close_campaign(true));
}

/// Workspace GM screen: the drawer row's menu renames a member in place
/// and adds it to the encounter; a click opens it as a tab.
#[test]
fn workspace_gm_roster_rename_and_menu() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Light);
    let (npc, npc_name) = members[2].clone();
    // Right click: Rename (a click opens the character as a tab).
    let row = leftmost(&h, &npc_name);
    let rclick = |pressed| Event::PointerButton { pos: row.center(), button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(row.center())]);
    h.frame(vec![rclick(true)]);
    h.frame(vec![rclick(false)]);
    h.frames(1);
    h.click_where("Rename in the menu", |t| t.ends_with("Rename") && t.chars().count() > "Rename".len());
    h.frames(1);
    h.key(Key::A, Modifiers::COMMAND);
    h.type_text("Ganger Boss");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.member(npc).unwrap().name, "Ganger Boss");
    // Right click: Add to encounter.
    let row = leftmost(&h, "Ganger Boss");
    let button = |pressed| Event::PointerButton { pos: row.center(), button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(row.center())]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frames(1);
    h.click_where("Add to encounter in the menu", |t| t.ends_with("Add to encounter") && t.chars().count() > "Add to encounter".len());
    h.frames(1);
    assert!(in_encounter(&h, npc));
    // A click opens it as a tab.
    let row = leftmost(&h, "Ganger Boss");
    h.click_at(row.center());
    h.frames(2);
    assert!(h.app.views.iter().any(|v| v.campaign_member == Some(npc)), "opened as a tab");
    assert!(h.app.close_campaign(true));
}

/// Workspace GM screen: the roster's menu archives a member (it leaves
/// the list, nothing is lost) and deletes one, after asking.
#[test]
fn workspace_gm_roster_archive_and_delete() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Light);
    let (npc, npc_name) = members[2].clone();
    let menu = |h: &mut Harness, name: &str, item: &str| {
        let row = leftmost(h, name);
        let b = |pressed| Event::PointerButton { pos: row.center(), button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
        h.frame(vec![Event::PointerMoved(row.center())]);
        h.frame(vec![b(true)]);
        h.frame(vec![b(false)]);
        h.frames(1);
        let item = item.to_owned();
        h.click_where(&format!("{item} in the menu"), |t| t.ends_with(item.as_str()) && t.chars().count() > item.chars().count());
        h.frames(2);
    };
    menu(&mut h, &npc_name, "Archive");
    assert!(h.app.gm.as_ref().unwrap().campaign.member(npc).unwrap().archived);
    assert!(!h.texts.iter().any(|(t, _)| t.trim() == npc_name), "archived: not in the roster: {:?}", h.on_screen());
    // Delete the player character, after asking.
    let (pc, pc_name) = members[0].clone();
    menu(&mut h, &pc_name, "Delete…");
    h.click_text("Delete");
    h.frames(2);
    assert!(h.app.gm.as_ref().unwrap().campaign.member(pc).is_none(), "deleted");
    assert!(h.app.gm.as_ref().unwrap().campaign.member(npc).is_some(), "the archived one is kept");
    assert!(h.app.close_campaign(true));
}

/// A campaign with one player, an adept with Adrenaline Boost.
fn boost_campaign_file() -> PathBuf {
    use chummer_core::campaign::{Campaign, Encounter, Member, MemberKind};
    use chummer_core::character::Character;
    let path = scratch().join(format!("ui-boost-{:?}.chummercampaign", std::thread::current().id()).replace(['(', ')'], ""));
    let mut c = Campaign::new("UI boosts");
    c.encounters.push(Encounter::new("Encounter 1"));
    c.add(Member { player: "Anna".into(), ..Member::embedded(MemberKind::Character, &Character::load(&fixture("Ocelot2.0.chum5")).unwrap()) });
    c.save(&path).unwrap();
    path
}

/// The encounter board: the adjust menu offers the
/// character's Adrenaline Boost; a click adds it as a chip and raises the
/// score; the chip's × takes it away again.
#[test]
fn gm_board_initiative_adjustments() {
    use crate::workspace::icons;
    let kind = ThemeKind::Dark;
    let mut h = Harness::new(kind);
    h.size = WIDE;
    h.app.open_campaign(&boost_campaign_file());
    assert!(h.app.gm.is_some(), "{:?}", h.app.status);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Encounter;
    h.frames(3);
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        gm.add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
        gm.roll_initiative(views);
    }
    h.frames(3);
    let gm = h.app.gm.as_ref().unwrap();
    let boost = gm.boosts_of(0).iter().find(|s| s.adjust.label.starts_with("Adrenaline Boost")).cloned().expect("the adept's Adrenaline Boost is suggested");
    let before = gm.campaign.encounters[0].combatants[0].score;
    // Open the row's adjust menu.
    h.click_text(icons::LIGHTNING);
    h.frames(2);
    let offer = format!("{}: {} this turn", boost.adjust.label, boost.adjust.effect());
    assert!(h.find_text(&offer).is_some(), "{kind:?}: the suggestion button {offer:?}: {:?}", h.on_screen());
    h.click_text(&offer);
    h.frames(2);
    let c = &h.app.gm.as_ref().unwrap().campaign.encounters[0].combatants[0];
    assert_eq!(c.adjust.len(), 1);
    assert_eq!(c.score, before + boost.adjust.score, "{kind:?}: the score goes up at once");
    let chip = format!("{} {} (this turn)", boost.adjust.label, boost.adjust.effect());
    let at = h.find_text(&chip).unwrap_or_else(|| panic!("{kind:?}: the chip {chip:?}: {:?}", h.on_screen()));
    // Its × is just right of it.
    let x = h.texts.iter().filter(|(t, r)| t == icons::X && (r.center().y - at.center().y).abs() < 8.0 && r.left() >= at.right() - 1.0).map(|(_, r)| *r).min_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("the chip's ×: {:?}", h.on_screen()));
    h.click_at(x.center());
    h.frames(2);
    let c = &h.app.gm.as_ref().unwrap().campaign.encounters[0].combatants[0];
    assert!(c.adjust.is_empty());
    assert_eq!(c.score, before, "{kind:?}: removing takes it back");
    assert!(h.find_text(&chip).is_none());
    assert!(h.app.close_campaign(true));
}

/// The initiative tracker: an open adept joins with its suggested
/// Adrenaline Boost, which adds a chip.
#[test]
fn tracker_suggests_adrenaline_boost() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    h.open(&fixture("Ocelot2.0.chum5"));
    let name = h.app.views[0].ch().display_name();
    h.app.show_initiative = true;
    h.frames(3);
    let row = h.find_text("Add an open character").expect("the open characters").center().y;
    let add = h.texts.iter().find(|(t, r)| t.ends_with(&name) && (r.center().y - row).abs() < 12.0).map(|(_, r)| r.center()).expect("its button");
    h.click_at(add);
    h.frames(1);
    h.click_text("± Adjust");
    h.frames(2);
    let offer = h.find_where(|t| t.starts_with("Adrenaline Boost ") && t.ends_with(" this turn")).unwrap_or_else(|| panic!("the suggestion: {:?}", h.on_screen()));
    h.click_at(offer.center());
    h.frames(2);
    assert!(h.find_where(|t| t.starts_with("Adrenaline Boost ") && t.ends_with("(this turn)")).is_some(), "the chip: {:?}", h.on_screen());
}

/// The tool windows and dialogs over a character.
#[test]
fn tool_windows_and_dialogs() {
    let kind = ThemeKind::Light;
    let mut h = Harness::new(kind);
    h.open(&fixture("Munin_Career.chum5"));
    h.frames(2);
    let a = &mut h.app;
    a.show_dice = true;
    a.show_initiative = true;
    a.show_print = true;
    a.show_export = true;
    sizes(&mut h, FRAMES);
    let a = &mut h.app;
    (a.show_dice, a.show_initiative, a.show_print, a.show_export) = (false, false, false, false);
    // The Settings page, each part.
    for p in crate::settings_page::Part::ALL {
        h.app.open_settings(p);
        sizes(&mut h, FRAMES);
    }
    h.app.ws.settings_part = None;
    let a = &mut h.app;
        a.show_knowledge = false;
    a.online.show_settings = true;
    a.online.join = Some((String::new(), "Tester".into()));
    sizes(&mut h, FRAMES);
    h.app.online.show_settings = false;
    h.app.online.join = None;
    h.app.wizard = Some(crate::wizard::Wizard::new());
    sizes(&mut h, FRAMES);
    h.app.wizard = None;
    h.app.critter = Some(crate::gm_ui::CritterWizard::new());
    sizes(&mut h, FRAMES);
    h.app.critter = None;
    // The unsaved-changes question, for a tab and for quitting.
    h.app.pending = Some(crate::Pending::CloseTab(0));
    sizes(&mut h, 2);
    h.app.pending = Some(crate::Pending::Quit);
    sizes(&mut h, 2);
    h.app.pending = None;
    h.frames(1);
}

// ----- interactions -----

fn gear_count(h: &Harness) -> usize {
    h.app.views[h.app.active].ch().items("gears", "gear").len()
}

/// Workspace: the palette opens with Ctrl+K, filters as you type, runs
/// the entry with Enter and closes with Escape.
#[test]
fn workspace_palette() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.frames(2);
    // Navigate to a section.
    let skills = h.app.lang.tr("Skills");
    h.palette_pick(&skills);
    h.frames(1);
    assert_eq!(h.app.views[i].ws_tab(), Tab::Skills);
    // Escape closes without running anything.
    h.key(Key::K, Modifiers::COMMAND);
    h.frame(Vec::new());
    h.type_text("Limits");
    h.key(Key::Escape, Modifiers::NONE);
    h.frame(Vec::new());
    assert!(!h.app.ws.palette.open);
    assert_eq!(h.app.views[i].ws_tab(), Tab::Skills);
    // Arrow keys move the selection, also past either end.
    h.app.views[i].ws_go(Section::Page(Tab::Limits));
    h.key(Key::K, Modifiers::COMMAND);
    h.frame(Vec::new());
    h.type_text("a");
    for _ in 0..4 {
        h.key(Key::ArrowUp, Modifiers::NONE);
    }
    for _ in 0..6 {
        h.key(Key::ArrowDown, Modifiers::NONE);
    }
    h.type_text("zzzzzz");
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    h.key(Key::Escape, Modifiers::NONE);
    h.frame(Vec::new());
    assert!(!h.app.ws.palette.open);
    // A game-data record: opens the Master Index.
    h.palette_pick("Ruthenium Polymer");
    h.frames(2);
    // A command: the dice roller.
    h.palette_pick(&h.app.lang.tr("Dice Roller"));
    h.frames(1);
    assert!(h.app.show_dice);
    // Switch theme from the palette with a character open.
    h.palette_pick(&h.app.lang.tr("Light"));
    h.frames(1);
    assert_eq!(h.app.appearance.kind(), ThemeKind::Light, "{:?}", h.app.status);
    sizes(&mut h, 2);
}

/// Workspace, career: the palette offers advances bought with karma.
#[test]
fn workspace_palette_buys_an_advance() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin_Career.chum5"));
    // A cheap page behind the palette (see the report on career frames).
    h.app.views[i].ws_go(Section::Page(Tab::Limits));
    h.app.views[i].doc_mut().apply(chummer_core::command::Command::SetKarma { value: 100 }).unwrap();
    h.frames(1);
    let karma = h.app.views[i].ch().karma;
    let body = h.app.lang.tr("Body");
    h.palette_pick(&format!("Raise {body}"));
    // The purchase runs at the end of the next frame.
    h.frames(1);
    assert!(h.app.views[i].ch().karma < karma, "raising Body costs karma ({karma} before; {:?})", h.app.status);
    h.app.undo();
    assert_eq!(h.app.views[i].ch().karma, karma, "undo gives the karma back");
}

/// Workspace: "Add" on the gear page opens the inline catalog; search,
/// arrow to the first match and Enter adds it. Then undo and redo with
/// the keyboard.
#[test]
fn workspace_catalog_add_then_undo_redo() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(2);
    let before = gear_count(&h);
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 0), "gear");
    sizes(&mut h, 2);
    h.size = WIDE;
    h.frames(1);
    h.type_text("Flashlight");
    h.frames(2);
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.frames(2);
    assert!(h.app.views[i].ws_catalog_has_selection(), "ArrowDown selects the first match; shown: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(gear_count(&h), before + 1, "Enter adds the item ({:?})", h.app.status);
    assert!(h.app.views[i].doc().undo_label().is_some());
    // The search field may still have the keyboard; Escape gives it up.
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(1);
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(gear_count(&h), before, "Ctrl+Z removes it");
    h.key(Key::Y, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(gear_count(&h), before + 1, "Ctrl+Y adds it again");
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(1);
    h.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    h.frames(2);
    assert_eq!(gear_count(&h), before + 1, "Ctrl+Shift+Z redoes too");
    // Undo everything there is, then once more.
    for _ in 0..20 {
        h.app.undo();
        h.frames(1);
    }
    assert!(h.app.views[i].doc().undo_label().is_none());
    h.app.redo();
    h.frames(1);
    // Every gear page with the catalog open.
    for g in 0..5 {
        h.app.views[i].ws_go(Section::Gear(g));
        h.frames(1);
        for tag in ["gear", "armor", "weapon", "drug", "lifestyle"] {
            h.app.views[i].ws_open_catalog((Tab::StreetGear, g), tag);
            sizes(&mut h, 2);
        }
    }
    for (tab, tag) in [(Tab::Cyberware, "cyberware"), (Tab::Cyberware, "bioware"), (Tab::Vehicles, "vehicle")] {
        h.app.views[i].ws_go(Section::Page(tab));
        h.app.views[i].ws_open_catalog((tab, 0), tag);
        sizes(&mut h, 2);
        // Select the first row and look at the preview in the inspector.
        h.size = WIDE;
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.frames(2);
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.frames(2);
    }
}

/// A window tall enough for Munin's whole gear list.
const TALL: Vec2 = Vec2::new(1600.0, 1500.0);

/// The guid of a top-level gear item by name.
fn gear_guid(h: &Harness, name: &str) -> String {
    h.app.views[h.app.active].ch().items("gears", "gear").iter().find(|g| g.get("name") == name).map(|g| g.get("guid")).unwrap_or_else(|| panic!("no gear {name}"))
}

/// Whether the inline catalog shows (its panel title).
fn catalog_shown(h: &Harness) -> bool {
    // Its Filters button (the folded strip says "Catalog" too; the key
    // hints go when the row is narrow).
    let f = h.app.lang.tr("Filters");
    h.find_where(|t| t.starts_with(&f)).is_some()
}

/// Type `search` into the catalog's search field (replacing what is
/// there) and select the first match.
fn catalog_search(h: &mut Harness, i: usize, search: &str) {
    h.ctx.memory_mut(|m| m.request_focus(egui::Id::new("ws_catalog_search")));
    h.frames(1);
    h.key(Key::A, Modifiers::COMMAND);
    h.key(Key::Backspace, Modifiers::NONE);
    h.type_text(search);
    h.frames(2);
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.frames(2);
    assert!(h.app.views[i].ws_catalog_has_selection(), "ArrowDown selects the first match for {search:?}; shown: {:?}", h.on_screen());
}

/// Opens the gear page's catalog with `search` typed and the first
/// match selected.
fn gear_catalog_pick(h: &mut Harness, i: usize, search: &str) {
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(2);
    if !catalog_shown(h) {
        // The catalog's strip opens it (it slides out).
        click_catalog_strip(h);
        h.frames(30);
    }
    assert!(catalog_shown(h), "Add gear opens the catalog next to the inventory: {:?}", h.on_screen());
    catalog_search(h, i, search);
}

/// Click the folded catalog's strip (beside or under the inventory).
fn click_catalog_strip(h: &mut Harness) {
    let label = h.app.lang.tr("Catalog");
    let r = h.texts.iter().rev().find(|(t, r)| *t == label && r.left() > 210.0).map(|(_, r)| *r).unwrap_or_else(|| panic!("the catalog's strip: {:?}", h.on_screen()));
    h.click_at(r.center());
}

/// Click the inline Undo of the row showing the "Added" chip: left of
/// the ⋯, at the right end of the actions column (where the footer's
/// note ends).
fn click_inline_undo(h: &mut Harness) {
    let chip = h.find_text(&h.app.lang.tr("Added")).expect("the new row has the Added chip");
    let tail = h.find_text(&h.app.lang.tr("purchase value")).expect("the inventory's footer");
    // ⋯ at the right end, then Undo.
    h.click_at(Pos2::new(tail.right() - (22.0 + 2.0) - 11.0, chip.center().y));
    h.frames(2);
}

/// Workspace inventory: the catalog opens beside the inventory (no view
/// swap); Enter adds, the item shows highlighted ("Added", in the tray)
/// with an inline Undo, and that Undo takes it back. When other changes
/// came after, the inline Undo removes the item and keeps them.
#[test]
fn workspace_inventory_add_then_inline_undo() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    let before = gear_count(&h);
    gear_catalog_pick(&mut h, i, "Flashlight");
    assert!(h.find_text(&h.app.lang.tr("Your gear")).is_some(), "the inventory shows with the catalog: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(gear_count(&h), before + 1, "Enter adds ({:?})", h.app.status);
    let added = h.app.views[i].ws_last_added().map(str::to_owned).expect("the add is recorded");
    assert!(h.app.views[i].ws_added_is_latest(&added), "the add is the latest change");
    assert!(catalog_shown(&h), "the catalog stays open");
    assert!(h.find_text(&h.app.lang.tr_fmt("{0} added on this page", &[&1])).is_some(), "the head counts it: {:?}", h.on_screen());
    click_inline_undo(&mut h);
    assert_eq!(gear_count(&h), before, "the inline Undo removes it");
    assert!(h.app.views[i].doc().can_redo(), "it was an undo");
    assert!(h.app.views[i].ws_last_added().is_none());
    // Not the latest change any more: the inline Undo removes it instead.
    catalog_search(&mut h, i, "Flashlight");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let added = h.app.views[i].ws_last_added().map(str::to_owned).expect("added again");
    let glasses = gear_guid(&h, "Glasses");
    assert!(h.app.views[i].doc_mut().set(chummer_core::command::Command::SetItemText { guid: glasses, field: "notes".into(), value: "later".into() }));
    h.frames(2);
    assert!(!h.app.views[i].ws_added_is_latest(&added));
    click_inline_undo(&mut h);
    assert_eq!(gear_count(&h), before, "the inline Undo removed it");
    let notes = h.app.views[i].ch().items("gears", "gear").iter().find(|g| g.get("name") == "Glasses").map(|g| g.get("notes"));
    assert_eq!(notes.as_deref(), Some("later"), "the later change stays");
}

/// Workspace catalog: a record that asks a question (an autosoft's
/// model) asks it in the purchase card, in a searchable list, before
/// Add; Enter without an answer says what is missing and adds nothing.
#[test]
fn workspace_catalog_card_asks_the_choice() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    let before = gear_count(&h);
    gear_catalog_pick(&mut h, i, "Stealth Autosoft");
    h.frames(2);
    assert!(h.find_text(&h.app.lang.tr("Model").to_uppercase()).is_some(), "the card asks the model: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(gear_count(&h), before, "nothing added without a model");
    let msg = h.app.status.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    assert!(msg.contains("model"), "says what is missing: {msg:?}");
    h.click_text(&h.app.lang.tr("Choose…"));
    h.frames(2);
    h.type_text("Kenchiku");
    h.frames(2);
    h.click_where("the MCT Kenchiku-Kikai entry", |t| t.contains("Kenchiku"));
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(gear_count(&h), before + 1, "added with the model ({:?})", h.app.status);
    let soft = h.app.views[i].ch().items("gears", "gear").iter().find(|g| g.get("name").contains("Stealth")).map(|g| g.get("extra")).unwrap_or_default();
    assert!(soft.contains("Kenchiku"), "the model is stored: {soft:?}");
}

/// Qualities come from the catalog: Add Quality opens it beside the page
/// (the page stays put), the card shows the karma, Enter adds, one undo
/// takes it back.
#[test]
fn qualities_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.frames(3);
    let alias = |h: &Harness| h.find_text(&h.app.lang.tr("Alias")).map(|r| r.min);
    let before = alias(&h);
    h.app.views[i].ws_open_catalog((Tab::Common, 0), "quality");
    h.frames(30);
    assert!(catalog_shown(&h), "the catalog opens");
    assert_eq!(alias(&h), before, "the page stays put");
    let n = h.app.views[i].ch().items("qualities", "quality").len();
    catalog_search(&mut h, i, "Toughness");
    h.frames(4);
    assert!(h.find_text(&h.app.lang.tr("Positive qualities")).is_some(), "the card: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].ch().items("qualities", "quality").len(), n + 1, "{:?}", h.app.status);
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(h.app.views[i].ch().items("qualities", "quality").len(), n, "one undo");
}

/// Adept powers come from the catalog: "Add adept power…" opens it, the
/// card has the level and the power points before → after, Enter adds.
#[test]
fn powers_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&fixture("Harmony.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Adept));
    h.frames(3);
    h.click_where("the Add button", |t| t.starts_with("Add adept power"));
    h.frames(30);
    assert!(catalog_shown(&h), "the catalog opens: {:?}", h.on_screen());
    let n = h.app.views[i].ch().items("powers", "power").len();
    catalog_search(&mut h, i, "Improved Reflexes");
    h.frames(4);
    assert!(h.find_text(&h.app.lang.tr("Level").to_uppercase()).is_some() && h.find_text(&h.app.lang.tr("Power points")).is_some(), "the card: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].ch().items("powers", "power").len(), n + 1, "{:?}", h.app.status);
}

/// Complex forms come from the catalog beside the Technomancer page.
#[test]
fn complex_forms_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&fixture("SCSi.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Technomancer));
    h.frames(3);
    h.click_where("the Add button", |t| t.starts_with("Add complex form"));
    h.frames(30);
    assert!(catalog_shown(&h), "the catalog opens: {:?}", h.on_screen());
    let n = h.app.views[i].ch().items("complexforms", "complexform").len();
    catalog_search(&mut h, i, "Puppeteer");
    h.frames(4);
    assert!(h.find_text(&h.app.lang.tr("Fading")).is_some(), "the card's tiles: {:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].ch().items("complexforms", "complexform").len(), n + 1, "{:?}", h.app.status);
}

/// Spirits come from the summon card: a type, Force, services as pips,
/// Bound; Summon adds it as chosen (one undo each).
#[test]
fn summon_card_adds_a_spirit() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1400.0, 1300.0);
    let i = h.open(&fixture("Miko.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Magician));
    h.frames(3);
    let spirits = |h: &Harness| h.app.views[i].ch().items("spirits", "spirit").iter().map(|s| (s.get("name"), s.get_i32("force").unwrap_or(0), s.get_i32("services").unwrap_or(0), s.get("bound"))).collect::<Vec<_>>();
    assert!(spirits(&h).is_empty());
    h.click_where("Spirit of Water", |t| t.starts_with("Spirit of Water"));
    h.frames(2);
    // Three services: the third pip.
    let svc = h.find_text(&h.app.lang.tr("Services")).expect("the services");
    h.click_at(Pos2::new(svc.right() + 10.0 + 2.0 * 18.0 + 7.0, svc.center().y));
    h.frames(2);
    h.click_text(&h.app.lang.tr("Bound"));
    h.frames(2);
    h.click_where("Summon", |t| t.starts_with("Summon Spirit of Water"));
    h.frames(3);
    let s = spirits(&h);
    assert_eq!(s.len(), 1, "{:?}", h.app.status);
    assert_eq!((s[0].0.as_str(), s[0].2, s[0].3.as_str()), ("Spirit of Water", 3, "False"), "{s:?}");
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert!(spirits(&h).is_empty(), "one undo");
}

/// An A.I.'s programs come from the catalog beside its page.
#[test]
fn ai_programs_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&ai_fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::AdvancedPrograms));
    h.frames(3);
    h.click_where("the Add button", |t| t.starts_with("Add program"));
    h.frames(30);
    assert!(catalog_shown(&h), "the catalog opens: {:?}", h.on_screen());
    let n = h.app.views[i].ch().items("aiprograms", "aiprogram").len();
    catalog_search(&mut h, i, "Browse");
    h.frames(4);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].ch().items("aiprograms", "aiprogram").len(), n + 1, "{:?}", h.app.status);
}

/// A martial art style comes from the catalog beside its page; its
/// techniques are learned in its row there, as before.
#[test]
fn martial_arts_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::MartialArts));
    h.frames(3);
    h.click_where("the Add button", |t| t.starts_with("Add martial art"));
    h.frames(30);
    assert!(catalog_shown(&h), "the catalog opens: {:?}", h.on_screen());
    let n = h.app.views[i].ch().items("martialarts", "martialart").len();
    catalog_search(&mut h, i, "Krav Maga");
    h.frames(4);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].ch().items("martialarts", "martialart").len(), n + 1, "{:?}", h.app.status);
    assert!(h.find_text(&h.app.lang.tr("Technique…")).is_some(), "its techniques in its row: {:?}", h.on_screen());
}

/// Critter powers come from the catalog beside the Critter page.
#[test]
fn critter_powers_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 900.0);
    let i = h.open(&fixture("Mittens Chargen.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Critter));
    h.frames(3);
    h.click_where("the Add button", |t| t.starts_with("Add critter power"));
    h.frames(30);
    assert!(catalog_shown(&h), "the catalog opens: {:?}", h.on_screen());
    let n = h.app.views[i].ch().items("critterpowers", "critterpower").len();
    catalog_search(&mut h, i, "Fear");
    h.frames(4);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(h.app.views[i].ch().items("critterpowers", "critterpower").len(), n + 1, "{:?}", h.app.status);
}

/// Rating 0 is shown as nothing in every table (Gear's earbuds, a
/// critter's Shift), and the spirits section has no stale empty card.
#[test]
fn rating_zero_is_blank_everywhere() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 1300.0);
    let i = h.open(&fixture("Mittens Chargen.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Critter));
    h.frames(3);
    let shift = h.find_where(|t| t.starts_with("Shift")).expect("the Shift row");
    assert!(!h.texts.iter().any(|(t, r)| t == "0" && (r.center().y - shift.center().y).abs() < 4.0), "no 0 on its row");
    let j = h.open(&fixture("Miko.chum5"));
    h.app.active = j;
    h.app.views[j].ws_go(Section::Page(Tab::Magician));
    h.frames(3);
    assert!(h.find_where(|t| t.contains("The Add button above")).is_none(), "{:?}", h.on_screen());
}

/// The attribute radar's vertex of `attr` and a point `steps` whole
/// values further out (from its last frame's geometry).
fn radar_drag_points(h: &Harness, i: usize, attr: &str, steps: i32) -> (Pos2, Pos2) {
    let (c, ring, n): (Pos2, f32, usize) = h.ctx.data(|d| d.get_temp(egui::Id::new("radar_geometry"))).expect("the radar was drawn");
    let sheet = &h.app.views[i].sheet;
    let axes = crate::workspace::radar::axes(h.app.views[i].ch(), sheet, None);
    let k = axes.iter().position(|a| a.name == attr).expect("the axis");
    let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / n as f32;
    let dir = Vec2::new(a.cos(), a.sin());
    let at = |v: i32| c + dir * ring * (v as f32 / axes[k].max as f32);
    (at(axes[k].natural), at(axes[k].natural + steps))
}

/// Creation: dragging a radar vertex out raises the attribute (snapping,
/// within its range), and one undo takes the whole drag back.
#[test]
fn radar_drag_raises_an_attribute() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1500.0, 1000.0);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.frames(30);
    let agi = |h: &Harness| h.app.views[i].sheet.attr_values("AGI").map(|v| v.value).unwrap();
    let before = agi(&h);
    let (from, to) = radar_drag_points(&h, i, "AGI", 2);
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=8 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
    }
    h.frame(vec![button(to, false)]);
    h.frames(3);
    assert_eq!(agi(&h), before + 2, "{:?}", h.app.status);
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(3);
    assert_eq!(agi(&h), before, "one undo for the drag");
}

/// Item pages: opening the catalog (beside or under the inventory)
/// moves none of the inventory's rows; a lifestyle's editor is in its
/// details.
#[test]
fn item_pages_hold_still() {
    for w in [1000.0, 1500.0] {
        let mut h = Harness::new(ThemeKind::Dark);
        h.size = Vec2::new(w, 900.0);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Gear(0));
        h.frames(3);
        let row = |h: &Harness| h.texts.iter().find(|(t, r)| t == "Nixdorf Sekretar w/ Liebesekretar" && r.left() > 210.0).map(|(_, r)| r.min).expect("the first row");
        let before = row(&h);
        click_catalog_strip(&mut h);
        h.frames(30);
        assert!(catalog_shown(&h), "{w}: the strip opens the catalog");
        assert_eq!(row(&h), before, "{w}: the rows stay put");
        h.app.views[i].ws_go(Section::Gear(4));
        h.frames(3);
        h.click_at(inventory_row(&h, "Coalfield Bellevue apartment").center());
        h.frames(3);
        assert!(h.find_text(&h.app.lang.tr("Percentage paid").to_uppercase()).is_some() || w < 1200.0, "{w}: the lifestyle's editor in its details: {:?}", h.on_screen());
    }
}

/// Workspace inventory: a narrow page stacks the catalog under the
/// inventory, with the inspector folded into the details strip; a wide
/// one puts it to the inventory's right.
#[test]
fn workspace_inventory_narrow_stacks() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    gear_catalog_pick(&mut h, i, "Flashlight");
    let (cat, inv) = (h.app.lang.tr("Catalog"), h.app.lang.tr("Your gear"));
    let c = h.find_text(&cat).unwrap();
    let v = h.find_text(&inv).unwrap();
    assert!(v.right() < c.left() && (c.center().y - v.center().y).abs() < 4.0, "side by side at {:?}: {c:?} {v:?}", h.size);
    assert!(!h.app.views[i].ws_inspector_folded(h.size.x), "the inspector shows when wide");
    h.size = Vec2::new(1000.0, 900.0);
    h.frames(3);
    let c = h.find_text(&cat).unwrap();
    let v = h.find_text(&inv).unwrap();
    assert!(v.bottom() < c.top(), "stacked at {:?}: {c:?} {v:?}", h.size);
    // Below 1180 the inspector folds away; the purchase card under the
    // selected row is there at every width.
    let strip = h.app.lang.tr("Availability");
    assert!(h.find_text(&strip).is_some(), "purchase card: {:?}", h.on_screen());
    assert!(h.app.views[i].ws_inspector_folded(h.size.x), "the inspector is folded");
    h.size = NARROW;
    h.frames(3);
    assert!(h.find_text(&inv).unwrap().bottom() < h.find_text(&cat).unwrap().top());
}

/// Workspace inventory: selecting an inventory row that takes other
/// items makes it the catalog's target at once (its Target chip),
/// whatever record is selected; what does not fit it is refused with
/// the reason. Add puts the item inside; leaving the
/// target adds at the top level again. The inspector has no "Install in" choice.
#[test]
fn workspace_inventory_adds_into_the_target() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    gear_catalog_pick(&mut h, i, "Flashlight");
    assert!(h.find_text(&h.app.lang.tr("Install in")).is_none(), "no Install in choice: {:?}", h.on_screen());
    let glasses = gear_guid(&h, "Glasses");
    // A click on the glasses: the catalog adds into them, listing what
    // they take.
    let row = inventory_row(&h, "Glasses");
    h.click_at(row.center());
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(glasses.as_str()), "the selected container is the target");
    assert!(h.find_where(|t| t.starts_with("Buying into")).is_none(), "no second line about it in the inventory: {:?}", h.on_screen());
    // Munin's glasses (rating 2) are full: a vision enhancement is
    // refused with the reason.
    catalog_search(&mut h, i, "Vision Magnification");
    h.frames(1);
    assert!(h.find_where(|t| t.contains("Glasses is full (2/2 capacity used")).is_some(), "{:?}", h.on_screen());
    let kids = |h: &Harness| chummer_core::items::edit::children(h.app.views[i].ch(), &glasses).len();
    let before = kids(&h);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(kids(&h), before, "refused, not bought at the top level either");
    // Rating 4 has room.
    assert!(h.app.views[i].doc_mut().set(chummer_core::command::Command::SetItemRating { guid: glasses.clone(), rating: 4 }));
    catalog_search(&mut h, i, "Vision Magnification");
    h.frames(1);
    assert!(h.find_text(&h.app.lang.tr("Adding into")).is_none() && h.find_where(|t| t.contains(&h.app.lang.tr("Target"))).is_some(), "{:?}", h.on_screen());
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    assert_eq!(kids(&h), before + 1, "Add puts it into the glasses ({:?})", h.app.status);
    assert!(h.find_text(&h.app.lang.tr("Install in")).is_none());
    // Add at the top level instead.
    clear_target(&mut h);
    h.frames(2);
    assert!(h.app.views[i].ws_catalog_target_guid().is_none(), "the target is gone: {:?}", h.on_screen());
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["gear"], Some("gear")));
}

/// Buy an item of kind `tag` with a command (no catalog); returns the
/// new item's guid.
fn buy_item(h: &mut Harness, i: usize, tag: &str, name: &str, parent: Option<&str>, answer: Option<&str>) -> String {
    use chummer_core::command::{Command, RecordRef};
    fn guids(e: &chummer_core::xml::Element, out: &mut Vec<String>) {
        if chummer_core::items::edit::is_item(e) {
            out.push(e.get("guid"));
        }
        for c in e.elements() {
            guids(c, out);
        }
    }
    let mut before = Vec::new();
    guids(&h.app.views[i].ch().doc, &mut before);
    let purchase = chummer_core::items::Purchase { qty: 1.0, parent: parent.map(str::to_owned), answer: answer.map(str::to_owned), cost_multiplier: 1.0, ..Default::default() };
    h.app.views[i].doc_mut().apply(Command::AddItem { tag: tag.into(), record: RecordRef { id: String::new(), name: name.into() }, purchase }).unwrap_or_else(|e| panic!("{name}: {}", e.reason));
    h.frames(2);
    let mut after = Vec::new();
    guids(&h.app.views[i].ch().doc, &mut after);
    let new: Vec<String> = after.into_iter().filter(|g| !before.contains(g)).collect();
    let ch = h.app.views[i].ch();
    new.iter().find(|g| chummer_core::items::edit::parent(ch, g).is_none_or(|p| !new.contains(&p.get("guid")))).cloned().unwrap()
}

fn parent_guid(h: &Harness, i: usize, g: &str) -> Option<String> {
    chummer_core::items::edit::parent(h.app.views[i].ch(), g).map(|p| p.get("guid"))
}

/// Click the catalog's kind switch segment `label` (right of the filter
/// chips: the rightmost such text in the catalog's half, the right one).
fn click_into_kind(h: &mut Harness, label: &str) {
    let mid = h.size.x / 2.0;
    let r = h.texts.iter().filter(|(t, r)| t == label && r.left() > mid).map(|(_, r)| *r).max_by(|a, b| a.left().total_cmp(&b.left())).unwrap_or_else(|| panic!("{label} in the kind switch: {:?}", h.on_screen()));
    h.click_at(r.center());
    h.frames(2);
}

/// Workspace, Vehicles & Drones: with the catalog closed, a vehicle
/// selected says what it takes, and "Add into" opens the catalog adding
/// into it, on its mods. The switch shows mods, weapon mounts and gear;
/// a mount and a mod bought land on the vehicle, a weapon bought with
/// the mount selected lands in the mount, a mod dragged onto the vehicle
/// too. × returns to the page's own kinds; the kind chosen last for a
/// vehicle comes back the next time.
#[test]
fn workspace_vehicle_selected_adds_into_it() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    let car = buy_item(&mut h, i, "vehicle", "Ford Americar (Sedan)", None, None);
    h.frames(2);
    h.click_at(inventory_row(&h, "Ford Americar (Sedan)").center());
    h.frames(2);
    assert!(!catalog_shown(&h));
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    // The details dock's head offers what it takes.
    h.click_text("Vehicle mod…");
    h.frames(2);
    assert!(catalog_shown(&h));
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["mod", "weaponmount", "gear"], Some("mod")), "mods first");
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(car.as_str()));
    assert!(h.find_text(&h.app.lang.tr("Mods")).is_some(), "the kind switch: {:?}", h.on_screen());
    h.shot("dark-catalog-adding-into");
    // A weapon mount.
    click_into_kind(&mut h, "Weapon mounts");
    assert_eq!(h.app.views[i].ws_catalog_kinds().1, Some("weaponmount"));
    catalog_search(&mut h, i, "Standard");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let mount = h.app.views[i].ws_last_added().map(str::to_owned).unwrap_or_else(|| panic!("a mount was bought: {:?}", h.app.status));
    assert_eq!(chummer_core::items::edit::find(h.app.views[i].ch(), &mount).map(|e| e.name.clone()).as_deref(), Some("weaponmount"));
    assert_eq!(parent_guid(&h, i, &mount).as_deref(), Some(car.as_str()), "on the vehicle");
    let options = |h: &Harness, g: &str| -> Vec<String> {
        chummer_core::items::edit::find(h.app.views[i].ch(), g).and_then(|m| m.child("weaponmountoptions")).map(|o| o.elements().map(|x| x.get("name")).collect()).unwrap_or_default()
    };
    assert_eq!(options(&h, &mount).len(), 3, "the default options");
    // The details pick them (this character's books have the core
    // book's mounts only, one option each; Rigger 5.0 picks are tested in
    // chummer-core's vehicles tests).
    for t in ["Flexibility", "Flexible [SR5]", "Control", "Remote [SR5]", "Visibility", "External [SR5]"] {
        assert!(h.find_text(t).is_some(), "{t}: {:?}", h.on_screen());
    }
    // A mod.
    click_into_kind(&mut h, "Mods");
    catalog_search(&mut h, i, "Rigger Interface");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let iface = h.app.views[i].ws_last_added().map(str::to_owned).expect("a mod was bought");
    assert_eq!(parent_guid(&h, i, &iface).as_deref(), Some(car.as_str()), "the mod is on the vehicle ({:?})", h.app.status);
    // Dragged onto the vehicle.
    catalog_search(&mut h, i, "Manual Operation");
    let from = catalog_row(&h, "Manual Operation").center();
    let to = inventory_row(&h, "Ford Americar (Sedan)").center();
    drag(&mut h, from, to);
    let tips = h.app.views[i].ws_last_added().map(str::to_owned).expect("dropped and bought");
    assert_eq!(parent_guid(&h, i, &tips).as_deref(), Some(car.as_str()), "dropped onto the vehicle ({:?})", h.app.status);
    // The mount takes weapons.
    let mount_name = chummer_core::items::edit::find(h.app.views[i].ch(), &mount).map(|e| e.get("name")).unwrap();
    h.app.views[i].ws_select_item((Tab::Vehicles, 0), &mount);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["weapon"], Some("weapon")), "a mount takes weapons ({mount_name})");
    catalog_search(&mut h, i, "Ares Predator V");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let gun = h.app.views[i].ws_last_added().map(str::to_owned).expect("a weapon was bought");
    assert_eq!(parent_guid(&h, i, &gun).as_deref(), Some(mount.as_str()), "in the mount ({:?})", h.app.status);
    // × returns to the page's kinds.
    h.app.views[i].ws_select_item((Tab::Vehicles, 0), &car);
    h.frames(2);
    clear_target(&mut h);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["vehicle", "mod"], Some("vehicle")), "back to Vehicles");
    assert!(h.app.views[i].ws_catalog_target_guid().is_none());
    // The kind chosen last for a vehicle (weapon mounts, then mods):
    // mods again.
    h.app.views[i].ws_select_item((Tab::Vehicles, 0), &car);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds().1, Some("mod"));
    click_into_kind(&mut h, "Gear");
    assert_eq!(h.app.views[i].ws_catalog_kinds().1, Some("gear"), "the switch: {:?}", h.on_screen());
    h.app.views[i].ws_select_item((Tab::Vehicles, 0), &gun);
    h.frames(1);
    h.app.views[i].ws_select_item((Tab::Vehicles, 0), &car);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds().1, Some("gear"), "remembered for the session");
}

/// Workspace, Cyberware: ware with room for gear (a commlink implant)
/// selected: the catalog sells gear of its categories and the purchase
/// lands inside; × returns to Cyberware & Bioware. The inspector's
/// "+ Gear…" does the same.
#[test]
fn workspace_cyberware_selected_adds_gear_into_it() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.frames(2);
    let implant = buy_item(&mut h, i, "cyberware", "Commlink", None, None);
    h.app.views[i].ws_open_catalog((Tab::Cyberware, 0), "cyberware");
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["cyberware", "bioware"], Some("cyberware")));
    h.click_at(inventory_row(&h, "Commlink").center());
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["gear"], Some("gear")), "{:?}", h.on_screen());
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(implant.as_str()));
    catalog_search(&mut h, i, "Hermes Ikon");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let link = h.app.views[i].ws_last_added().map(str::to_owned).expect("bought");
    assert_eq!(parent_guid(&h, i, &link).as_deref(), Some(implant.as_str()), "inside the implant ({:?})", h.app.status);
    // A row that takes nothing: the top level, the page's own kinds.
    h.click_at(inventory_row(&h, "Perfect Eyes").center());
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["cyberware", "bioware"], Some("cyberware")));
    assert!(h.app.views[i].ws_catalog_target_guid().is_none());
    h.click_at(inventory_row(&h, "Commlink").center());
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["gear"], Some("gear")));
    // ×: back to the page's kinds.
    clear_target(&mut h);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["cyberware", "bioware"], Some("cyberware")));
    // The dock's "+ Gear…" (a double click selects, as one click).
    h.frames(12);
    let row = inventory_row(&h, "Commlink").center();
    h.click_at(row);
    h.click_at(row);
    h.frames(2);
    let gear = format!("{}…", h.app.lang.tr("Gear"));
    h.click_text(&gear);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["gear"], Some("gear")), "the inspector's button switches the catalog");
    assert_eq!(h.app.views[i].ws_catalog_target_guid().as_deref(), Some(implant.as_str()));
}

/// Workspace, Weapons: a weapon selected adds accessories into it (and
/// an underbarrel weapon when it has the slot); × returns to Weapons.
#[test]
fn workspace_weapon_selected_adds_accessories() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(2));
    h.frames(2);
    let rifle = buy_item(&mut h, i, "weapon", "FN HAR", None, None);
    h.app.views[i].ws_open_catalog((Tab::StreetGear, 2), "weapon");
    h.frames(2);
    h.click_at(inventory_row(&h, "FN HAR").center());
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["accessory", "weapon"], Some("accessory")));
    assert!(h.find_text(&h.app.lang.tr("Underbarrel weapons")).is_some(), "the switch: {:?}", h.on_screen());
    catalog_search(&mut h, i, "Gas-Vent 2 System");
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
    let vent = h.app.views[i].ws_last_added().map(str::to_owned).expect("bought");
    assert_eq!(parent_guid(&h, i, &vent).as_deref(), Some(rifle.as_str()), "on the rifle ({:?})", h.app.status);
    clear_target(&mut h);
    h.frames(2);
    assert_eq!(h.app.views[i].ws_catalog_kinds(), (vec!["weapon", "accessory"], Some("weapon")));
}

/// Stop adding into the selected item: a click on its row (on its
/// Target chip) lets it go, and the catalog adds at the top level.
fn clear_target(h: &mut Harness) {
    let target = h.app.lang.tr("Target");
    // Apart from any click just before (two quick clicks are a double
    // click).
    h.frames(12);
    // (In little room it is its icon only, beside the name.)
    let icon = |h: &Harness| h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::ARROW_BEND_DOWN_RIGHT && r.left() > 210.0).map(|(_, r)| *r).min_by(|a, b| a.left().total_cmp(&b.left()));
    let chip = h.find_where(|t| t.ends_with(&target)).or_else(|| icon(h)).unwrap_or_else(|| panic!("the Target chip: {:?}", h.on_screen()));
    h.click_at(chip.center());
    // A click on the selected row lets it go once no second click can
    // follow (the double-click window, 0.3 s).
    h.frames(12);
}

/// The catalog's Source cell takes the click (no other cell over it):
/// with no PDF linked, opening the book says so.
#[test]
fn catalog_source_cell_opens_the_book() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let i = h.open(&fixture("Munin.chum5"));
    gear_catalog_pick(&mut h, i, "Flashlight");
    let row = catalog_row(&h, "Flashlight");
    let src = h.texts.iter().filter(|(t, r)| t.starts_with("SR5 ") && (r.center().y - row.center().y).abs() < 12.0 && r.left() > row.right()).map(|(_, r)| *r).next().unwrap_or_else(|| panic!("the Source cell: {:?}", h.on_screen()));
    h.app.status = None;
    h.click_at(src.center());
    h.frames(3);
    let msg = h.app.status.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
    let popup = h.find_text(&h.app.lang.tr("Open the PDF")).is_some();
    assert!(msg.contains("PDF") || popup, "the click opened the book (or its entry): {msg:?} {:?}", h.on_screen());
}

/// The inventory's row of `name`: the leftmost text in the page (the
/// catalog's rows are right of the inventory).
fn inventory_row(h: &Harness, name: &str) -> Rect {
    // The inventory is the leftmost list (past the sidebar); the details
    // dock under it names the selected item too, so the topmost of those.
    let all: Vec<Rect> = h.texts.iter().filter(|(t, r)| t == name && r.left() > 210.0).map(|(_, r)| *r).collect();
    let left = all.iter().map(|r| r.left()).fold(f32::MAX, f32::min);
    all.into_iter().filter(|r| r.left() < left + 40.0).min_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("{name} in the inventory: {:?}", h.on_screen()))
}

/// The catalog's row of `name`: in the right half, below the search
/// field (the lowest such text).
fn catalog_row(h: &Harness, name: &str) -> Rect {
    let mid = h.size.x / 2.0;
    h.texts.iter().filter(|(t, r)| t == name && r.left() > mid).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("{name} in the catalog: {:?}", h.on_screen()))
}

/// Drag with the primary button from `from` to `to` in small steps.
fn drag(h: &mut Harness, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=8 {
        let t = k as f32 / 8.0;
        h.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
    }
    h.frame(vec![Event::PointerMoved(to)]);
    h.frame(vec![button(to, false)]);
    h.frames(2);
}

/// Buy gear with a command (no catalog); returns its guid.
fn buy_gear(h: &mut Harness, i: usize, name: &str, rating: i32, parent: Option<&str>) -> String {
    use chummer_core::command::{Command, RecordRef};
    let before: Vec<String> = h.app.views[i].ch().items("gears", "gear").iter().map(|g| g.get("guid")).collect();
    let purchase = chummer_core::items::Purchase { rating, qty: 1.0, parent: parent.map(str::to_owned), cost_multiplier: 1.0, ..Default::default() };
    h.app.views[i].doc_mut().apply(Command::AddItem { tag: "gear".into(), record: RecordRef { id: String::new(), name: name.into() }, purchase }).unwrap();
    h.frames(2);
    h.app.views[i].ch().items("gears", "gear").iter().map(|g| g.get("guid")).find(|g| !before.contains(g)).unwrap_or_default()
}

/// Workspace inventory: the ⋯ menu of a row that is not selected opens
/// with a click on the ⋯ (always there, muted), with a right-click on
/// the row and with Shift+F10 on the selected row, and stays open while
/// the pointer goes elsewhere; its entries work.
#[test]
fn workspace_inventory_row_menu_is_reachable() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(3);
    let remove = h.app.lang.tr("Remove…");
    let menu_open = |h: &Harness| h.find_where(|t| t.contains(&remove)).is_some();
    assert!(!menu_open(&h));
    // The ⋯ of the Trode Patch row (not selected, not hovered): at the
    // right end of the actions column, where the footer's note ends.
    let row = inventory_row(&h, "Trode Patch");
    let tail = h.find_text(&h.app.lang.tr("purchase value")).expect("the inventory's footer");
    let dots = Pos2::new(tail.right() - 11.0, row.center().y);
    h.click_at(dots);
    h.frames(1);
    assert!(menu_open(&h), "the ⋯ opens the row's menu: {:?}", h.on_screen());
    // The pointer leaves for another row and the empty page: still open.
    let other = inventory_row(&h, "Psyche");
    h.frame(vec![Event::PointerMoved(other.center())]);
    h.frame(vec![Event::PointerMoved(Pos2::new(row.left(), row.center().y + 400.0))]);
    h.frames(2);
    assert!(menu_open(&h), "the menu stays open while the pointer moves away");
    // Escape closes it.
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(1);
    assert!(!menu_open(&h), "Escape closes it");
    // Right-click on the row opens the same menu.
    let pos = row.center();
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(pos)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frames(2);
    assert!(menu_open(&h), "right-click opens it: {:?}", h.on_screen());
    // The right-click also selected the row (its details open).
    let trode = gear_guid(&h, "Trode Patch");
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(trode.as_str()), "right-click selected the item");
    assert!(h.find_where(|t| t.ends_with("  Edit")).is_none(), "no Edit entry: a click on the row opens it");
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(1);
    assert!(!menu_open(&h));
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(trode.as_str()), "Esc closed the menu only");
    // Shift+F10 opens it for the selected row.
    h.frame(vec![Event::PointerMoved(Pos2::new(5.0, 5.0))]);
    h.key(Key::F10, Modifiers::SHIFT);
    h.frames(2);
    assert!(menu_open(&h), "Shift+F10 opens it: {:?}", h.on_screen());
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(1);
}

/// Workspace inventory: drag an owned row onto a container: it moves in
/// (MoveItem; one undo step); a drop where it cannot go does nothing and
/// the dragged chip says why.
#[test]
fn workspace_inventory_drag_into_a_container() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(2);
    let goggles = buy_gear(&mut h, i, "Goggles", 3, None);
    h.frames(2);
    let flare = {
        let ch = h.app.views[i].ch();
        let glasses = ch.items("gears", "gear").into_iter().find(|g| g.get("name") == "Glasses").unwrap();
        glasses.child("children").unwrap().children_named("gear").find(|g| g.get("name") == "Flare Compensation").unwrap().get("guid")
    };
    let from = inventory_row(&h, "Flare Compensation").center();
    let to = inventory_row(&h, "Goggles").center();
    drag(&mut h, from, to);
    let parent = chummer_core::items::edit::parent(h.app.views[i].ch(), &flare).map(|p| p.get("guid"));
    assert_eq!(parent.as_deref(), Some(goggles.as_str()), "dropped into the goggles ({:?})", h.app.status);
    assert!(h.app.views[i].doc().undo_label().unwrap_or_default().contains("Moved Flare Compensation into Goggles"));
    // Onto the drug (no container): refused, it stays.
    let from = inventory_row(&h, "Flare Compensation").center();
    let to = inventory_row(&h, "Psyche").center();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(from)]);
    h.frame(vec![button(from, true)]);
    for k in 1..=8 {
        h.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / 8.0))]);
    }
    h.frames(1);
    assert!(h.find_where(|t| t.contains("Psyche only takes")).is_some(), "the chip says why: {:?}", h.on_screen());
    // Escape cancels the drag.
    h.key(Key::Escape, Modifiers::NONE);
    h.frame(vec![button(to, false)]);
    h.frames(2);
    let parent = chummer_core::items::edit::parent(h.app.views[i].ch(), &flare).map(|p| p.get("guid"));
    assert_eq!(parent.as_deref(), Some(goggles.as_str()), "still in the goggles");
}

/// Workspace inventory: drag a catalog record onto a location header:
/// bought into that location; onto a container: bought into it.
#[test]
fn workspace_catalog_drag_onto_a_location_and_a_container() {
    use chummer_core::command::Command;
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    let psyche = gear_guid(&h, "Psyche");
    assert!(h.app.views[i].doc_mut().set(Command::AddItemLocation { guid: psyche, name: "Car".into() }));
    gear_catalog_pick(&mut h, i, "Flashlight");
    let car = chummer_core::items::edit::locations(h.app.views[i].ch(), &gear_guid(&h, "Psyche"))[0].0.clone();
    let count = gear_count(&h);
    let from = catalog_row(&h, "Flashlight").center();
    // (Group rows are overlines: upper case.)
    let to = inventory_row(&h, "CAR").center();
    drag(&mut h, from, to);
    assert_eq!(gear_count(&h), count + 1, "bought ({:?})", h.app.status);
    let new = h.app.views[i].ch().items("gears", "gear").into_iter().rev().find(|g| g.get("name") == "Flashlight").unwrap().get("location");
    assert_eq!(new, car, "in the Car location");
    assert!(h.app.views[i].doc().undo_label().unwrap_or_default().starts_with("Added Flashlight"), "one command: {:?}", h.app.views[i].doc().undo_label());
    h.app.undo();
    h.frames(2);
    assert_eq!(gear_count(&h), count, "one undo takes it back");
    h.app.redo();
    h.frames(2);
    // A vision enhancement dropped on the glasses (with room at rating
    // 4) goes inside.
    let glasses = gear_guid(&h, "Glasses");
    assert!(h.app.views[i].doc_mut().set(Command::SetItemRating { guid: glasses.clone(), rating: 4 }));
    catalog_search(&mut h, i, "Thermographic Vision");
    let kids = |h: &Harness| chummer_core::items::edit::children(h.app.views[i].ch(), &glasses).len();
    let before = kids(&h);
    let from = catalog_row(&h, "Thermographic Vision").center();
    let to = inventory_row(&h, "Glasses").center();
    drag(&mut h, from, to);
    assert_eq!(kids(&h), before + 1, "bought into the glasses ({:?})", h.app.status);
}

/// Workspace inventory: "Group by" category and none; remembered.
#[test]
fn workspace_inventory_group_by() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(2);
    // No "Selected Gear" group: the items at the top level.
    let selected = h.app.lang.tr("Selected Gear");
    assert!(h.find_text(&selected).is_none() && h.find_text("Glasses").is_some(), "{:?}", h.on_screen());
    let id = crate::view::ws_inventory::table_id((Tab::StreetGear, 0));
    crate::workspace::table::set_group(&h.ctx, id, crate::workspace::table::GroupBy::Category);
    h.frames(2);
    assert!(h.find_text(&selected).is_none());
    // (Group rows are overlines: upper case.)
    assert!(h.find_text("VISION DEVICES").is_some() && h.find_text("COMMLINKS").is_some(), "category groups: {:?}", h.on_screen());
    assert!(h.find_text("Flare Compensation").is_some(), "children stay with their parent");
    crate::workspace::table::set_group(&h.ctx, id, crate::workspace::table::GroupBy::None);
    h.frames(2);
    assert!(h.find_text("VISION DEVICES").is_none() && h.find_text("Glasses").is_some());
    assert_eq!(crate::workspace::table::group_of(&h.ctx, id), crate::workspace::table::GroupBy::None);
}

/// Workspace: the budget strip never runs off the edge; at a narrow
/// width the less important chips go behind "+N".
#[test]
fn workspace_budget_strip_fits() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    for w in [1024.0, 800.0, 640.0] {
        h.size = Vec2::new(w, 768.0);
        h.frames(3);
        let karma = h.app.lang.tr("Karma").to_uppercase();
        let k = h.find_text(&karma).unwrap_or_else(|| panic!("the Karma chip at {w}: {:?}", h.on_screen()));
        for (t, r) in &h.texts {
            if (r.center().y - k.center().y).abs() < 12.0 {
                assert!(r.right() <= w + 0.5, "{t:?} runs off the edge at {w}: {r:?}");
            }
        }
        if w <= 800.0 {
            assert!(h.find_where(|t| t.starts_with('+') && t[1..].parse::<u32>().is_ok()).is_some(), "+N at {w}: {:?}", h.on_screen());
        }
    }
}

/// A pick's "before → after" in the budget strip moves no chip (R34).
#[test]
fn budget_strip_preview_moves_nothing() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.size = WIDE;
    h.app.views[i].ws_go(Section::Page(Tab::Cyberware));
    h.app.views[i].ws_open_catalog((Tab::Cyberware, 0), "cyberware");
    h.frames(4);
    let y = h.find_text("ESSENCE").expect("the strip").center().y;
    let captions = |h: &Harness| -> Vec<(String, Rect)> { h.texts.iter().filter(|(_, r)| (r.center().y - y).abs() < 3.0 && r.left() > 200.0).cloned().collect() };
    let before = captions(&h);
    let arrows = |h: &Harness| h.texts.iter().filter(|(t, r)| t.contains(crate::workspace::icons::ARROW_RIGHT) && (r.center().y - y).abs() < 30.0).count();
    assert_eq!(arrows(&h), 0);
    h.shot("dark-strip-before");
    for _ in 0..6 {
        h.key(Key::ArrowDown, Modifiers::NONE);
        h.frames(2);
        if arrows(&h) > 0 {
            break;
        }
    }
    assert!(arrows(&h) > 0, "a preview in the strip: {:?}", h.on_screen());
    assert_eq!(captions(&h), before);
    h.shot("dark-strip-after");
}

/// Characters added while the campaign's file is still going up to the
/// server in the app are not refused for being there already.
#[test]
fn characters_added_while_the_campaign_starts() {
    let mut h = shots::roster_harness(ThemeKind::Dark);
    let n = h.app.gm.as_ref().unwrap().campaign.members.len();
    // Every frame until all of them are there, and a little after: no error.
    let mut there = 0;
    for _ in 0..1500 {
        h.frames(1);
        if let Some((text, true)) = &h.app.status {
            panic!("an error: {text}");
        }
        let done = h.app.gm.as_ref().unwrap().doc_mode() && gm_session(&h).try_replica().is_some_and(|r| r.characters().count() == n);
        there += usize::from(done);
        if there > 40 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    panic!("timed out: {:?}", h.app.status);
}

/// What is changed on a character while the campaign's file goes up to
/// the server in the app is still there once the server's copy is used.
#[test]
fn changes_made_while_the_campaign_starts_stay() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    let gm = h.app.gm.as_mut().unwrap();
    let mut ch = gm.campaign.member(members[2].0).unwrap().load_character(None).unwrap();
    ch.set_field("alias", "Ganger");
    let id = gm.add_numbered(chummer_core::campaign::MemberKind::Npc, ch, &h.app.engine, &mut h.app.views, &mut h.app.status);
    let n = gm.campaign.members.len();
    // One change to a character here, every few frames until the server's
    // copy is used: some fall after it was sent.
    let mut made = Vec::new();
    let mut settled = 0;
    for k in 0..1500 {
        let gm = h.app.gm.as_mut().unwrap();
        let online = gm.test_doc_mut(id).is_some_and(|d| d.is_online());
        if !online {
            if let Some(d) = gm.test_doc_mut(id) {
                let text = format!("note {k}");
                assert!(d.set(chummer_core::command::Command::SetField { key: "gamenotes".into(), value: text.clone() }));
                made.push(text);
            }
        }
        h.frames(1);
        let done = online && h.app.gm.as_ref().unwrap().doc_mode() && gm_session(&h).try_replica().is_some_and(|r| r.characters().count() == n);
        settled += usize::from(done);
        if settled > 20 {
            let doc = h.app.gm.as_mut().unwrap().test_doc_mut(id).unwrap();
            assert!(made.len() > 1, "nothing was changed on the way up");
            assert_eq!(&doc.field("gamenotes"), made.last().unwrap(), "{} changes were made", made.len());
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    panic!("timed out: {:?}", h.app.status);
}

/// Workspace inventory: a header click sorts (high to low first for
/// numbers), again the other way, a third time back to the file's order.
#[test]
fn workspace_inventory_sorts_by_column() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Apex Predator.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(3);
    let id = crate::view::ws_inventory::table_id((Tab::StreetGear, 0));
    let cost = h.app.lang.tr("Cost").to_uppercase();
    let costs = |h: &Harness| -> Vec<String> {
        let mut v: Vec<(f32, String)> = h.texts.iter().filter(|(t, _)| t.ends_with('¥')).map(|(t, r)| (r.top(), t.clone())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|(_, t)| t).collect()
    };
    let unsorted = costs(&h);
    h.click_text(&cost);
    h.frames(2);
    assert_eq!(crate::workspace::table::sort_of(&h.ctx, id), Some(("cost".into(), false)), "first click: high to low");
    let down = costs(&h);
    assert_ne!(down, unsorted, "the order changed");
    h.click_text(&cost);
    h.frames(2);
    assert_eq!(crate::workspace::table::sort_of(&h.ctx, id), Some(("cost".into(), true)));
    assert_ne!(costs(&h), down);
    h.click_text(&cost);
    h.frames(2);
    assert_eq!(crate::workspace::table::sort_of(&h.ctx, id), None, "third click: the file's order");
    assert_eq!(costs(&h), unsorted);
}

/// Spells come from the catalog: "Add Spell…" opens it beside the page
/// (Escape folds it), the card has the spell's options (Limited, the
/// preparation) and the free spells before → after; Enter learns it,
/// Limited as picked; one undo.
#[test]
fn workspace_spells_from_the_catalog() {
    let mut h = Harness::new(ThemeKind::Light);
    let i = h.open(&fixture("Harmony.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Magician));
    h.size = WIDE;
    h.frames(2);
    let spells = |h: &Harness| h.app.views[i].doc().items("spells", "spell").len();
    let before = spells(&h);
    h.click_text("Add spell…");
    h.frames(30);
    assert!(catalog_shown(&h), "{:?}", h.on_screen());
    h.key(Key::Escape, Modifiers::NONE);
    h.frames(30);
    assert!(!catalog_shown(&h), "Escape folds it: {:?}", h.on_screen());
    h.click_text("Add spell…");
    h.frames(30);
    catalog_search(&mut h, i, "Stunbolt");
    h.frames(2);
    h.click_text(&h.app.lang.tr("Limited"));
    h.frames(2);
    sizes(&mut h, 2);
    h.size = WIDE;
    h.frames(2);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(spells(&h), before + 1, "{:?}", h.app.status);
    let limited = h.app.views[i].doc().items("spells", "spell").iter().find(|s| s.get("name") == "Stunbolt").map(|s| s.get("limited"));
    assert_eq!(limited.as_deref(), Some("True"), "Limited as picked");
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(spells(&h), before, "one undo");
}

/// Click the + of the Workspace stepper nearest `label` on its line: the
/// first one right of it (`after`) or the last one left of it.
fn click_stepper_plus(h: &mut Harness, label: &str, after: bool) {
    let l = h.find_text(label).unwrap_or_else(|| panic!("no {label:?}; shown: {:?}", h.on_screen()));
    let plus = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::PLUS && (r.center().y - l.center().y).abs() < 8.0);
    let p = if after {
        plus.filter(|(_, r)| r.left() > l.right()).min_by(|a, b| a.1.left().total_cmp(&b.1.left()))
    } else {
        plus.filter(|(_, r)| r.right() < l.left()).max_by(|a, b| a.1.right().total_cmp(&b.1.right()))
    };
    let p = p.map(|(_, r)| *r).unwrap_or_else(|| panic!("no stepper by {label:?}"));
    h.click_at(p.center());
}

/// Workspace, creation: "Add Quality…" shows a Level stepper for a
/// quality with levels (Focused Concentration, limit 6) and its karma, not
/// for one without (Ambidextrous); Add at level 3 adds three levels, which
/// the Qualities table shows as one row "Focused Concentration 3" whose
/// stepper raises it to 4.
#[test]
fn workspace_quality_level_stepper() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Harmony.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    // Tall enough for the Qualities table below the attributes.
    h.size = Vec2::new(1600.0, 2600.0);
    h.frames(2);
    let fc = |h: &Harness| h.app.views[i].doc().items("qualities", "quality").iter().filter(|q| q.get("name") == "Focused Concentration").count();
    assert_eq!(fc(&h), 0);
    // A mystic adept without the second-MAG house rule: one Magic row.
    assert!(h.find_text("MAG").is_some() && h.find_text("MAGAdept").is_none(), "shown: {:?}", h.on_screen());
    let level = h.app.lang.tr("Level").to_uppercase();
    // From the catalog beside the page.
    h.click_text(&h.app.lang.tr("Add Quality…"));
    h.frames(30);
    catalog_search(&mut h, i, "Ambidextrous");
    h.frames(2);
    assert!(h.find_text(&level).is_none(), "no Level for a quality without levels; shown: {:?}", h.on_screen());
    catalog_search(&mut h, i, "Focused Concentration");
    h.frames(2);
    assert!(h.find_text(&level).is_some(), "a Level stepper; shown: {:?}", h.on_screen());
    let karma = h.app.lang.tr("Karma");
    assert!(h.find_text(&karma).is_some(), "the card says the karma; shown: {:?}", h.on_screen());
    // (Its stepper is under the label.)
    for _ in 0..2 {
        let l = h.find_text(&level).unwrap();
        let below = |r: &Rect| r.top() > l.center().y && r.top() < l.bottom() + 24.0 && r.left() > l.left();
        let p = h.texts.iter().filter(|(t, r)| t == crate::workspace::icons::PLUS && below(r)).min_by(|a, b| a.1.left().total_cmp(&b.1.left())).map(|(_, r)| r.center()).expect("the Level stepper");
        h.click_at(p);
        h.frames(1);
    }
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(3);
    assert_eq!(fc(&h), 3, "three levels ({:?})", h.app.status);
    h.app.views[i].ws_gear_close_catalog();
    h.frames(30);
    // One row, with the level after the name.
    assert_eq!(h.count("Focused Concentration 3"), 1, "shown: {:?}", h.on_screen());
    click_stepper_plus(&mut h, "Focused Concentration 3", false);
    h.frames(3);
    assert_eq!(fc(&h), 4, "the row's stepper raised it ({:?})", h.app.status);
    assert!(h.find_text("Focused Concentration 4").is_some(), "shown: {:?}", h.on_screen());
}

/// Closing a changed character writes its change first (no question:
/// nothing is lost), with Ctrl+W.
#[test]
fn close_changed_document_writes_it_first() {
    use chummer_core::command::Command;
    let mut h = Harness::new(ThemeKind::Dark);
    h.open(&fixture("Munin.chum5"));
    h.open(&fixture("Soma.chum5"));
    let path = h.app.views[0].path().unwrap();
    h.app.select(crate::Mdi::Character(0));
    h.frames(1);
    h.app.views[0].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Ghost".into() }).unwrap();
    h.key(Key::W, Modifiers::COMMAND);
    h.frames(2);
    assert!(h.app.pending.is_none(), "no question");
    assert_eq!(h.app.views.len(), 1, "closed");
    assert_eq!(chummer_core::chumrs::load_any(&path).unwrap().0.field("alias"), "Ghost", "written");
    h.key(Key::W, Modifiers::COMMAND);
    h.frames(2);
    assert!(h.app.views.is_empty());
    assert_eq!(h.app.home, Some(Home::Roster));
    sizes(&mut h, 2);
}

/// Draws frames until character `i` is saved (not modified) or 30 s
/// passed.
fn wait_saved(h: &mut Harness, i: usize) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.app.views[i].ch().dirty && std::time::Instant::now() < end {
        h.frame(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!h.app.views[i].ch().dirty, "saved: {:?}", h.app.status);
}

/// A Chummer5a file is imported when opened: a .chumrs next to it, the
/// .chum5 left as it is; opening the .chum5 again opens that .chumrs. A
/// .chumrs saves with its history: the earlier sessions' changes and
/// this one's, which the History panel lists.
#[test]
fn chum5_is_imported_and_chumrs_keeps_history() {
    use chummer_core::chumrs::{self, Extras, HistoryItem};
    use chummer_core::command::Command;
    let mut h = Harness::new(ThemeKind::Dark);
    let src = own_copy(&fixture("Munin.chum5"));
    let original = std::fs::read(&src).unwrap();
    let before = h.app.views.len();
    h.app.open(&src);
    h.wait_loaded(before + 1);
    let i = h.app.views.len() - 1;
    let path = h.app.views[i].path().unwrap();
    assert_eq!(path, src.with_extension("chumrs"), "imported next to it");
    assert!(path.is_file());
    assert!(h.find_where(|t| t.starts_with("Imported Munin.chum5")).is_some() || h.app.status.as_ref().is_some_and(|(s, _)| s.starts_with("Imported")), "{:?}", h.app.status);
    h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Ghost".into() }).unwrap();
    h.key(Key::S, Modifiers::COMMAND);
    wait_saved(&mut h, i);
    assert_eq!(std::fs::read(&src).unwrap(), original, "the .chum5 stays as it is");
    assert_eq!(chumrs::load_any(&path).unwrap().0.field("alias"), "Ghost");
    h.close_all();
    // Opened again: its .chumrs, no second import.
    let before = h.app.views.len();
    h.app.open(&src);
    h.wait_loaded(before + 1);
    let i = h.app.views.len() - 1;
    assert_eq!(h.app.views[i].path().unwrap(), path);
    assert_eq!(h.app.views[i].ch().field("alias"), "Ghost");
    assert!(!src.with_file_name("Munin (2).chumrs").exists());
    h.close_all();

    // A .chumrs with history from an earlier session.
    let ch = chummer_core::character::Character::load(&fixture("Munin.chum5")).unwrap();
    let rs = scratch().join(format!("history-{:?}.chumrs", std::thread::current().id()).replace(['(', ')'], ""));
    let earlier = vec![HistoryItem { at: 1_700_000_000_000, author: String::new(), description: "Raised Pistols to 5".into() }];
    chumrs::write(&rs, &ch, &Extras { history: earlier.clone(), ..Default::default() }).unwrap();
    let before = h.app.views.len();
    h.app.open(&rs);
    h.wait_loaded(before + 1);
    let i = h.app.views.len() - 1;
    assert_eq!(h.app.views[i].doc().earlier_history(), &earlier[..]);
    h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Ghost".into() }).unwrap();
    let id = h.app.views[i].ws_id();
    h.app.ws_go(crate::workspace::DocKey::Character(id), Section::History);
    h.frames(2);
    assert!(h.find_text(&h.app.lang.tr("Earlier sessions")).is_some(), "shown: {:?}", h.on_screen());
    assert!(h.find_text("Raised Pistols to 5").is_some());
    h.key(Key::S, Modifiers::COMMAND);
    h.frames(1);
    wait_saved(&mut h, i);
    let (back, extras) = chumrs::load_any(&rs).unwrap();
    assert_eq!(back.field("alias"), "Ghost");
    assert_eq!(extras.history.len(), 2, "{:?}", extras.history);
    assert_eq!(extras.history[0], earlier[0]);
    h.close_all();
    let _ = std::fs::remove_file(&rs);
}

/// Several characters open: switch between them, close the one in
/// front and the ones behind it.
#[test]
fn switching_and_closing_documents() {
    let kind = ThemeKind::Light;
    let mut h = Harness::new(kind);
    for f in ["Munin.chum5", "Munin_Career.chum5", "Rez0luti0n2.0.chum5", "fixer-chummer.chum5lz"] {
        h.open(&fixture(f));
        h.frames(1);
    }
    // Opening an open file brings it to the front instead: its .chumrs,
    // or the Chummer5a file it was imported from.
    let first = h.app.views[0].path().unwrap();
    h.app.open(&first.with_extension("chum5"));
    assert_eq!((h.app.views.len(), h.app.active), (4, 0));
    h.app.active = 3;
    h.app.open(&first);
    assert_eq!((h.app.views.len(), h.app.active), (4, 0));
    for k in [3, 1, 2, 0] {
        h.app.select(crate::Mdi::Character(k));
        h.frames(2);
    }
    h.app.select(crate::Mdi::Home(Home::MasterIndex));
    h.frames(2);
    h.app.select(crate::Mdi::Character(3));
    h.frames(1);
    // Close the front tab (the last), then one behind the front.
    h.app.close_tab(3, false);
    h.frames(2);
    h.app.close_tab(0, false);
    h.frames(2);
    assert_eq!(h.app.views.len(), 2);
    assert!(h.app.active < 2);
    h.close_all();
    h.frames(2);
}

/// The harness itself: a panic in a frame is caught and named.
#[test]
fn harness_reports_panics() {
    scratch();
    let r = guarded(|| {
        let v: Vec<u8> = Vec::new();
        v[std::hint::black_box(3)]
    });
    let e = r.unwrap_err();
    assert!(e.contains("index out of bounds") && e.contains("ui_tests.rs"), "{e}");
}

/// New Character with each rules preset: pick it in the wizard,
/// Create, then draw every page of the new (empty) character.
#[test]
fn new_character_from_each_preset() {
    let mut h = Harness::new(ThemeKind::Dark);
    let presets: Vec<(String, String)> = chummer_core::chargen::creation_presets(&h.app.engine).iter().map(|p| (p.name(), format!("{} ({})", p.name(), crate::settings_ui::build_method_label(&p.build_method(), &h.app.lang)))).collect();
    assert!(!presets.is_empty());
    let mut failures = Vec::new();
    for (k, (name, item)) in presets.iter().enumerate() {
        // By default: the first few and those with unusual priorities.
        let unusual = ["Street Scum", "High Life", "Improved"].iter().any(|u| name.contains(u));
        if !full() && k > 3 && !unusual {
            continue;
        }
        let kind = ThemeKind::Dark;
        let r = guarded(|| {
            h.set_kind(kind);
            h.size = WIDE;
            h.key(Key::N, Modifiers::COMMAND);
            h.frames(2);
            assert!(h.app.wizard.is_some(), "Ctrl+N opens the wizard");
            // The preset combo shows the current preset's name; open
            // it, type the preset's name and take the first match.
            let current = presets[0].0.clone();
            h.click_text(&current);
            h.frames(2);
            h.type_text(item);
            h.frames(1);
            h.key(Key::Enter, Modifiers::NONE);
            h.frames(2);
            assert!(h.find_text(&presets[k].0).is_some(), "picked {item}; shown: {:?}", h.on_screen());
            h.click_text(&h.app.lang.tr("Create character"));
            h.frames(2);
            // Every preset's default priorities are valid: Create works.
            assert!(h.app.wizard.is_none(), "preset {item}: Create did nothing; shown: {:?}", h.on_screen());
            let i = h.app.active;
            let passes: &'static [(Vec2, ThemeKind)] = &[(WIDE, ThemeKind::Dark)];
            for s in pages(&h, i) {
                draw_page(&mut h, i, s, Matrix { passes });
            }
            h.close_all();
            h.frames(1);
        });
        if let Err(e) = r {
            failures.push(format!("preset {item}: {e}"));
            h = Harness::new(ThemeKind::Dark);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Frame times of the heaviest pages, for the record (debug builds are
/// much slower than release; compare fixtures, not absolute numbers).
/// Run with `cargo test -p chummer-gui frame_times -- --ignored --nocapture`.
#[test]
#[ignore = "timing report, run by hand"]
fn frame_times() {
    for f in ["Munin.chum5", "Munin_Career.chum5"] {
        let mut h = Harness::new(ThemeKind::Dark);
        let i = h.open(&fixture(f));
        for s in [Section::Page(Tab::Limits), Section::Page(Tab::Skills), Section::Page(Tab::Common), Section::Gear(0)] {
            h.app.views[i].ws_go(s);
            h.frames(2);
            let t = std::time::Instant::now();
            h.frames(3);
            eprintln!("{f} {}: {:?} per frame", s.label(), t.elapsed() / 3);
        }
        h.app.views[i].ws_go(Section::Page(Tab::Limits));
        h.key(Key::K, Modifiers::COMMAND);
        let t = std::time::Instant::now();
        h.frames(3);
        eprintln!("{f} Limits with the palette open: {:?} per frame", t.elapsed() / 3);
    }
    // Every page of the career characters, slowest first.
    let mut all = Vec::new();
    for f in ["Munin_Career.chum5", "Soma (Career).chum5", "Apex Predator.chum5"] {
        let mut h = Harness::new(ThemeKind::Dark);
        let i = h.open(&fixture(f));
        let secs: Vec<Section> = h.app.views[i].ws_nav(&h.app.lang).into_iter().flat_map(|g| g.items.into_iter().map(|it| it.section)).collect();
        for s in secs {
            if !matches!(s, Section::Page(_) | Section::Gear(_)) {
                continue;
            }
            h.app.views[i].ws_go(s);
            h.frames(2);
            let t = std::time::Instant::now();
            h.frames(3);
            all.push((t.elapsed() / 3, format!("{f} {}", s.label())));
        }
    }
    all.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (d, what) in all.iter().take(8) {
        eprintln!("slowest: {what}: {d:?} per frame");
    }
}

// ----- monkey: random clicks on every page -----

/// xorshift64*, seeded per (fixture, page) so a failure repeats.
struct Rng(u64);

impl Rng {
    fn new(seed: &str) -> Rng {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in seed.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        }
        Rng(h | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n.max(1)
    }
}

/// Texts the monkey never clicks: file dialogs, saving, printing,
/// opening files or URLs, going online.
const NO_CLICK: &[&str] = &["open", "save", "export", "print", "sheet", "pdf", "folder", "browse", "import", "link", "file", "sourcebook", "exit", "quit", "join", "host", "invite", "online", "relay", "http", "www.", "github", "settings…", "load", " p. "];

fn clickable(t: &str) -> bool {
    let t = t.trim();
    let lower = t.to_lowercase();
    // Icon-only buttons are skipped: their meaning is not readable here.
    !t.is_empty() && t.chars().any(|c| !('\u{e000}'..='\u{f8ff}').contains(&c)) && !NO_CLICK.iter().any(|w| lower.contains(w))
}

/// Where the page is (not the menus, top bar, sidebar or status bar).
fn page_region(h: &Harness) -> Rect {
    let s = h.size;
    Rect::from_min_max(Pos2::new(210.0, 100.0), Pos2::new(s.x, s.y - 30.0))
}

/// `steps` random clicks on texts in the page and a few keys; the
/// actions taken, for a failure report.
fn monkey(h: &mut Harness, steps: usize, rng: &mut Rng, log: &mut Vec<String>) {
    let keys = [Key::Enter, Key::Escape, Key::Tab, Key::ArrowDown, Key::Delete];
    for step in 0..steps {
        // Keep off career Skills pages (seconds per debug frame).
        if let Some(i) = h.app.current() {
            if h.app.views[i].ch().created && h.app.views[i].ws_tab() == Tab::Skills {
                h.app.views[i].ws_go(Section::Page(Tab::Limits));
            }
        }
        h.frame(Vec::new());
        if step % 5 == 4 {
            let k = keys[rng.below(keys.len())];
            log.push(format!("key {k:?}"));
            h.key(k, Modifiers::NONE);
            continue;
        }
        let region = page_region(h);
        let candidates: Vec<(String, Rect)> = h.texts.iter().filter(|(t, r)| clickable(t) && region.contains(r.center())).cloned().collect();
        if candidates.is_empty() {
            continue;
        }
        let (t, r) = &candidates[rng.below(candidates.len())];
        log.push(format!("click {t:?}"));
        h.click_at(r.center());
        if step % 3 == 2 {
            log.push("type 2".into());
            h.type_text("2");
        }
    }
    h.frames(1);
}

fn run_monkey(fixtures: &[&str], steps: usize) {
    let t0 = std::time::Instant::now();
    let kind = ThemeKind::Dark;
    let mut failures = Vec::new();
    for f in fixtures {
        let path = fixture(f);
        let mut h = Harness::new(kind);
        let i = h.open(&path);
        let career = h.app.views[i].ch().created;
        for (n, s) in pages(&h, i).into_iter().enumerate() {
            // Career Skills pages take seconds per debug frame.
            if career && s == Section::Page(Tab::Skills) {
                continue;
            }
            let mut log = Vec::new();
            // (The seeds still name the layout, as when there were two.)
            let mut rng = Rng::new(&format!("{f}/Workspace/{}", s.label()));
            let r = guarded(|| {
                // Each page starts from the file, so a failure repeats
                // from its seed alone.
                h.reset();
                let i = h.open(&path);
                h.size = WIDE;
                draw_page(&mut h, i, s, Matrix { passes: &[] });
                // The full run clicks every other page at the narrow size.
                if full() && n % 2 == 1 {
                    h.size = NARROW;
                }
                monkey(&mut h, steps, &mut rng, &mut log);
            });
            if let Err(e) = r {
                failures.push(format!("{f} {} after {}: {e}", s.label(), log.join(", ")));
                h = Harness::new(kind);
            }
        }
    }
    eprintln!("monkey: {} fixtures in {:?}", fixtures.len(), t0.elapsed());
    assert!(failures.is_empty(), "{} page(s) panicked under random clicks:\n{}", failures.len(), failures.join("\n\n"));
}

const MONKEY_FIXTURES: &[&str] = &["Munin.chum5", "Apex Predator.chum5", "Rez0luti0n2.0.chum5", "Soma (Career).chum5"];

/// Fixture names of monkey shard `shard`.
fn monkey_fixtures(shard: usize) -> Vec<String> {
    let all: Vec<String> = if full() { all_fixtures().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect() } else { MONKEY_FIXTURES.iter().map(|s| s.to_string()).collect() };
    all.into_iter().enumerate().filter(|(n, _)| n % SHARDS == shard).map(|(_, f)| f).collect()
}

fn monkey_shard(shard: usize) {
    let f = monkey_fixtures(shard);
    run_monkey(&f.iter().map(String::as_str).collect::<Vec<_>>(), if full() { 30 } else { 10 });
}

#[test]
fn workspace_random_clicks_0() {
    monkey_shard(0);
}
#[test]
fn workspace_random_clicks_1() {
    monkey_shard(1);
}
#[test]
fn workspace_random_clicks_2() {
    monkey_shard(2);
}
#[test]
fn workspace_random_clicks_3() {
    monkey_shard(3);
}

/// Random clicks on the Master Index and on a GM screen with members
/// in an encounter.
#[test]
fn home_and_campaign_random_clicks() {
    let steps = if full() { 120 } else { 30 };
    let mut failures = Vec::new();
    let kind = ThemeKind::Dark;
    let mut h = Harness::new(kind);
    for what in ["Master Index", "GM screen"] {
        let mut log = Vec::new();
        // (The seed keeps the theme's old name.)
        let mut rng = Rng::new(&format!("{what}/WorkspaceDark"));
        let r = guarded(|| {
            h.reset();
            h.size = WIDE;
            if what == "Master Index" {
                h.app.home = Some(Home::MasterIndex);
            } else {
                h.app.open_campaign(&campaign_file());
                let App { gm, views, .. } = &mut h.app;
                let gm = gm.as_mut().expect("campaign opened");
                gm.add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
                gm.roll_initiative(views);
            }
            h.frames(2);
            monkey(&mut h, steps, &mut rng, &mut log);
            if h.app.gm.is_some() {
                h.app.close_campaign(true);
                h.frames(1);
            }
        });
        if let Err(e) = r {
            failures.push(format!("{what} after {}: {e}", log.join(", ")));
            h = Harness::new(kind);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Windows far below the minimum size the app asks for (tiling window
/// managers may not honour it): every page, the palette and the tool
/// windows still draw.
#[test]
fn tiny_windows() {
    const TINY: &[(Vec2, ThemeKind)] = &[(Vec2::new(420.0, 300.0), ThemeKind::Dark), (Vec2::new(120.0, 90.0), ThemeKind::Light)];
    let mut failures = Vec::new();
    let (kind, passes) = (ThemeKind::Dark, TINY);
    for f in ["Munin.chum5", "Soma (Career).chum5"] {
        let mut h = Harness::new(kind);
        let i = h.open(&fixture(f));
        for s in pages(&h, i) {
            if h.app.views[i].ch().created && s == Section::Page(Tab::Skills) {
                continue;
            }
            let r = guarded(|| draw_page(&mut h, i, s, Matrix { passes }));
            if let Err(e) = r {
                failures.push(format!("{f} [{:?}] {}: {e}", kind, s.label()));
                h = Harness::new(kind);
                h.open(&fixture(f));
            }
        }
        let r = guarded(|| {
            for &(size, _) in passes {
                h.size = size;
                let a = &mut h.app;
                (a.show_dice, a.show_initiative, a.show_print, a.show_export) = (true, true, true, true);
                h.frames(2);
                h.app.wizard = Some(crate::wizard::Wizard::new());
                h.frames(2);
                h.reset();
                h.open(&fixture(f));
                h.key(Key::K, Modifiers::COMMAND);
                h.type_text("ar");
                h.frames(2);
                h.key(Key::Escape, Modifiers::NONE);
            }
        });
        if let Err(e) = r {
            failures.push(format!("{f} [{:?}] windows: {e}", kind));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}


/// GUI BUG: Workspace → Relationships in a window about 320 px tall or less
/// panics in debug builds: `workspace/story.rs` (`ws_relationships`)
/// calls `ui.set_min_height(available_height - 26.0)`, negative once the
/// page has under 26 px, and egui's `Ui::set_min_height` debug-asserts
/// "Negative height makes no sense". Release builds don't panic. The app
/// asks for a 500 px minimum, which tiling window managers may ignore.
/// Fix: `.max(0.0)`.
#[test]
fn workspace_relationships_short_window() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Relationships));
    h.size = Vec2::new(1600.0, 300.0);
    h.frames(3);
}

/// Creation, priority build: a click in the priority grid gives a row a
/// letter (the row that had it takes the old one), and undo takes it back; "Change Priority Selection…" opens the dialog, and a new
/// metatype there is applied.
#[test]
fn priority_swap_and_change_metatype() {
    let kind = ThemeKind::Light;
    let mut h = Harness::new(kind);
    let i = h.open(&fixture("Miko.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Common));
    h.size = WIDE;
    h.frames(3);
    let letters = |h: &Harness| {
        let d = h.app.views[i].doc();
        (d.field("priorityattributes").chars().next(), d.field("priorityskills").chars().next())
    };
    assert_eq!(letters(&h), (Some('B'), Some('C')));
    // The grid: Attributes' C cell (Skills has C, and takes the B).
    h.click_where("Attributes at C", |t| t == "16 points");
    h.frames(30);
    assert_eq!(letters(&h), (Some('C'), Some('B')), "{:?}", h.app.status);
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(letters(&h), (Some('B'), Some('C')), "one undo step");
    let label = crate::metatype_ui::change_label(&h.app.lang, "Priority");
    h.click_text(&label);
    h.frames(3);
    let title = label.trim_end_matches('…').to_owned();
    assert!(h.find_text(&title).is_some(), "{title}: {:?}", h.on_screen());
    sizes(&mut h, 2);
    h.size = WIDE;
    h.frames(2);
    // Human instead of Elf (both at Heritage D), then Change.
    h.click_where("Human", |t| t == "Human" || t.starts_with("Human "));
    h.frames(2);
    h.click_text(&h.app.lang.tr("Change"));
    h.frames(3);
    assert_eq!(h.app.views[i].doc().field("metatype"), "Human", "{:?}; {:?}", h.app.status, h.on_screen());
    assert!(h.find_text(&title).is_none(), "the dialog closed");
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(h.app.views[i].doc().field("metatype"), "Elf");
}

/// The priority grid by keyboard: Tab reaches its first cell, the arrows
/// move, Enter gives the row the letter.
#[test]
fn priority_grid_keyboard() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1400.0, 1000.0);
    let engine = h.app.engine.clone();
    h.app.wizard = Some(crate::wizard::Wizard::with_preset(&engine, chummer_core::settings::STANDARD_ID, None, false));
    h.frames(4);
    // Tab to the first cell (Metatype at A, the row above Attributes at A).
    let cell = h.find_where(|t| t == "24 points").expect("the cell");
    let first = cell.center() - Vec2::new(0.0, 46.0);
    let mut reached = false;
    for _ in 0..40 {
        h.key(Key::Tab, Modifiers::NONE);
        h.frames(1);
        let on = h.ctx.memory(|m| m.focused()).and_then(|id| h.ctx.read_response(id));
        if on.is_some_and(|r| r.rect.contains(first) && r.rect.width() < 300.0) {
            reached = true;
            break;
        }
    }
    assert!(reached, "Tab reaches the cell");
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.frames(1);
    h.key(Key::ArrowRight, Modifiers::NONE);
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(20);
    // Attributes now B; Skills (which had B) took the A.
    assert!(h.find_where(|t| t == "20 points").is_some());
    let p = h.app.wizard.as_ref().unwrap().priorities();
    assert_eq!((p[2], p[3]), ('B', 'A'), "{p:?}");
}

/// Relationships: Sort → By Name and By Connection reorder the contacts
/// with one undoable command.
#[test]
fn relationships_sort() {
    for by in ["By Name", "By Connection"] {
        let mut h = Harness::new(ThemeKind::Dark);
        let i = h.open(&fixture("Munin.chum5"));
        h.app.views[i].ws_go(Section::Page(Tab::Relationships));
        h.size = WIDE;
        h.frames(3);
        let names = |h: &Harness| h.app.views[i].doc().items("contacts", "contact").iter().filter(|c| c.get("type") != "Enemy" && c.get("type") != "Pet").map(|c| (c.get("name").to_lowercase(), c.get_i32("connection").unwrap_or(0))).collect::<Vec<_>>();
        let before = names(&h);
        h.click_text("Sort");
        h.frames(2);
        h.click_text(by);
        h.frames(2);
        let after = names(&h);
        let mut want = before.clone();
        if by == "By Connection" {
            want.sort_by_key(|(_, c)| std::cmp::Reverse(*c));
        } else {
            want.sort_by(|a, b| (a.0.is_empty(), &a.0).cmp(&(b.0.is_empty(), &b.0)));
        }
        assert_eq!(after, want, "{:?}", h.app.status);
        if after != before {
            h.key(Key::Z, Modifiers::COMMAND);
            h.frames(2);
            assert_eq!(names(&h), before, "one undo step");
        }
    }
}

/// The command line: `--tab` and `--theme` names, and starting with
/// files on a tab.
#[test]
fn command_line_tab_and_theme() {
    let names = "common|skills|limits|martial|spells|adept|complex|critter|initiation|cyberware|street|vehicles|character|karma|calendar|game|improvements|relationships";
    for n in names.split('|') {
        assert!(Tab::parse(n).is_some(), "--tab {n}");
    }
    // Full labels parse too, with or without their "&".
    for (t, label) in TABS {
        assert_eq!(Tab::parse(label), Some(*t), "--tab {label:?}");
        let arg = label.replace('&', "");
        assert_eq!(Tab::parse(&arg), Some(*t), "--tab {arg:?}");
    }
    for k in ThemeKind::ALL {
        assert_eq!(ThemeKind::parse(k.as_str()), Some(k));
    }
    assert_eq!(ThemeKind::parse("workspace-dark"), Some(ThemeKind::Dark));
    scratch();
    let kind = ThemeKind::Dark;
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let files = vec![own_copy(&fixture("Munin.chum5")), own_copy(&fixture("fixer-chummer.chum5lz"))];
    let app = App::new(&cc, Engine::load().unwrap(), files, Tab::parse("skills"), Some(kind), None);
    let mut h = Harness { ctx, app, size: WIDE, time: 0.0, texts: Vec::new(), raster: Default::default(), prims: Vec::new(), shapes: Vec::new(), keep_shapes: false, mods: Modifiers::NONE };
    h.wait_loaded(2);
    assert_eq!(h.app.appearance.kind(), kind, "--theme");
    assert_eq!(h.app.views.len(), 2);
    h.frames(2);
    assert!(h.app.views.iter().all(|v| v.ws_tab() == Tab::Skills));
    assert_eq!(h.app.current(), Some(1), "the last file is in front");
}

/// GUI BUG: closing a tab *before* the one in front changes which
/// character is in front. `App::close_tab` (main.rs) removes the view
/// but only clamps `active` when it runs past the end: with tabs A B C
/// and B in front, closing A leaves `active` = 1, which is now C.
#[test]
fn closing_a_background_tab_keeps_the_front_one() {
    let mut h = Harness::new(ThemeKind::Dark);
    for f in ["Munin.chum5", "Soma.chum5", "Rez0luti0n2.0.chum5"] {
        h.open(&fixture(f));
    }
    h.app.select(crate::Mdi::Character(1));
    h.frames(1);
    let front = h.app.views[1].ws_id();
    h.app.close_tab(0, false);
    h.frames(1);
    assert_eq!(h.app.views[h.app.active].ws_id(), front, "the character in front stays in front");
}

/// Closing a campaign drops its member tabs; the plain character in front
/// stays in front, and closing a member tab before it does not move it.
#[test]
fn closing_member_tabs_and_the_campaign_keeps_the_front_one() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.app.open_campaign(&campaign_file());
    let ids: Vec<_> = h.app.gm.as_ref().unwrap().campaign.members.iter().map(|m| m.id).take(2).collect();
    h.app.open_member(ids[0]);
    h.open(&fixture("Munin.chum5"));
    h.app.open_member(ids[1]);
    h.open(&fixture("Soma.chum5"));
    // Tabs: member0, Munin, member1, Soma. Munin in front.
    h.app.select(crate::Mdi::Character(1));
    h.frames(1);
    let munin = h.app.views[1].ws_id();
    h.app.close_tab(0, false);
    assert_eq!(h.app.views[h.app.active].ws_id(), munin, "closing a member tab before it");
    h.app.home = None;
    h.frames(1);
    assert!(h.app.close_campaign(true));
    assert_eq!(h.app.views.len(), 2);
    assert_eq!(h.app.views[h.app.active].ws_id(), munin, "closing the campaign");
    h.frames(1);
}

// ----- the Character Settings window -----

/// The window's rectangle (from egui's memory of its area).
fn window_rect(h: &Harness, id: &str) -> Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::new(id))).unwrap_or_else(|| panic!("no window {id}"))
}

/// Whether `inner` lies within `outer` (a point of slack for rounding).
fn inside(inner: Rect, outer: Rect) -> bool {
    outer.expand(1.0).contains_rect(inner)
}

/// A preset name no other test uses (they share the settings folder).
fn unique_preset(tag: &str) -> String {
    format!("UI {tag} {}", chummer_core::items::new_guid().get(..8).unwrap_or("x"))
}

/// In a small app window the Settings page's House rules fit, their
/// footer with Save is on screen, and a duplicate, an edit and a save are
/// usable at once: no restart.
#[test]
fn settings_window_fits_and_presets_apply_at_once() {
    let kind = ThemeKind::Dark;
    let mut h = Harness::new(kind);
    h.size = Vec2::new(900.0, 600.0);
    let screen = Rect::from_min_size(Pos2::ZERO, h.size);
    h.app.open_settings(crate::settings_page::Part::HouseRules);
    h.frames(12);
    let export = h.find_text("Export…").expect("the footer is drawn");
    assert!(inside(export, screen), "{kind:?}: the footer {export:?} is visible");
    // Built-in presets are read-only: no Save, one way to make a copy.
    assert!(h.find_text("Save house rules").is_none(), "{kind:?}: {:?}", h.on_screen());
    assert!(h.find_text("Duplicate to edit…").is_some(), "{kind:?}: {:?}", h.on_screen());

    // Duplicate: the copy is shown at once and is usable everywhere.
    let name = unique_preset("dup");
    h.click_text("Duplicate to edit…");
    h.frames(1);
    h.app.settings_editor.dup_name = Some(name.clone());
    h.frames(1);
    h.click_text("Create copy");
    h.frames(2);
    let key = h.app.settings_editor.current.clone().expect("a preset is shown");
    let lib = h.app.engine.settings();
    let copy = lib.find(&key).expect("the duplicate is in the library without a restart");
    assert_eq!(copy.name(), name);
    assert!(copy.file.is_some());
    assert!(chummer_core::chargen::creation_presets(&h.app.engine).iter().any(|p| p.key() == key), "the wizard lists the copy");
    assert!(h.find_where(|t| t.contains("Could not") || t.contains("restart")).is_none(), "{kind:?}: no reload error: {:?}", h.on_screen());
    assert!(h.find_text(&name).is_some(), "{kind:?}: the copy is shown");

    // Edit an option: marked unsaved; Save writes and reloads it.
    let flag = "allowinitiationincreatemode";
    let before = copy.flag(flag);
    h.click_text("Options");
    h.frames(1);
    h.click_text("Allow initiation in creation");
    h.frames(1);
    assert!(h.app.settings_editor.dirty, "{kind:?}: the edit is unsaved");
    assert!(h.find_where(|t| t.contains("Unsaved changes")).is_some(), "{kind:?}: {:?}", h.on_screen());
    let save = h.find_text("Save house rules").unwrap();
    assert!(inside(save, screen));
    h.click_at(save.center());
    h.frames(2);
    assert!(!h.app.settings_editor.dirty);
    assert_eq!(h.app.engine.settings().find(&key).unwrap().flag(flag), !before, "{kind:?}: the saved edit applies at once");
    // The app window made very small (a 1000 x 650 pixel window at a
    // scale of 1.8): the window shrinks with it and Save stays visible.
    h.size = Vec2::new(560.0, 360.0);
    h.frames(4);
    let tiny = Rect::from_min_size(Pos2::ZERO, h.size);
    assert!(h.find_text("Save house rules").is_some_and(|r| inside(r, tiny)), "{kind:?}: Save is on screen at {tiny:?}: {:?}", h.on_screen());
    h.reset();
}

/// Switching presets with unsaved edits asks first; leaving the page
/// keeps the draft.
#[test]
fn settings_unsaved_changes_prompt() {
    let mut h = Harness::new(ThemeKind::Light);
    h.size = Vec2::new(1000.0, 650.0);
    let name = unique_preset("prompt");
    let dir = h.app.engine.settings_dir().unwrap();
    let standard = h.app.engine.settings().find("Standard").unwrap().clone();
    let path = chummer_core::settings::duplicate(&standard, &name, &dir).unwrap();
    h.app.engine.reload_settings().unwrap();
    let key = path.file_name().unwrap().to_string_lossy().into_owned();
    h.app.settings_editor.current = Some(key.clone());
    h.app.open_settings(crate::settings_page::Part::HouseRules);
    h.frames(12);
    h.click_text("Options");
    h.frames(1);
    h.click_text("Allow initiation in creation");
    h.frames(1);
    assert!(h.app.settings_editor.dirty);

    // Another preset: the prompt; Cancel stays.
    h.click_text("Street Level");
    h.frames(2);
    assert!(h.find_text("Unsaved Changes").is_some(), "the prompt is shown: {:?}", h.on_screen());
    h.click_text("Cancel");
    h.frames(2);
    assert_eq!(h.app.settings_editor.current.as_deref(), Some(key.as_str()));
    assert!(h.app.settings_editor.dirty, "Cancel keeps the edit");
    // Don't save: drops the edit and switches.
    h.click_text("Street Level");
    h.frames(2);
    h.click_text("Don't save");
    h.frames(2);
    assert_ne!(h.app.settings_editor.current.as_deref(), Some(key.as_str()));
    assert!(!h.app.settings_editor.dirty);
    assert_eq!(h.app.engine.settings().find(&key).unwrap().flag("allowinitiationincreatemode"), standard.flag("allowinitiationincreatemode"), "nothing was written");

    // Another part of the page and back: the draft is still there; Save
    // writes it.
    h.app.settings_editor.current = Some(key.clone());
    h.frames(2);
    h.click_text("Allow initiation in creation");
    h.frames(1);
    assert!(h.app.settings_editor.dirty);
    h.app.open_settings(crate::settings_page::Part::Appearance);
    h.frames(4);
    h.app.open_settings(crate::settings_page::Part::HouseRules);
    h.frames(12);
    assert!(h.app.settings_editor.dirty, "the draft stayed");
    h.click_text("Save house rules");
    h.frames(3);
    assert!(!h.app.settings_editor.dirty);
    assert_ne!(h.app.engine.settings().find(&key).unwrap().flag("allowinitiationincreatemode"), standard.flag("allowinitiationincreatemode"), "saved");
}

/// The Books page filters by code or name and counts the enabled books.
#[test]
fn settings_book_search_filters() {
    let books = chummer_core::sources::book_list(&chummer_core::data::DataStore::discover().unwrap());
    let codes = |q: &str| crate::settings_ui::filter_books(&books, q).iter().map(|b| b.code.clone()).collect::<Vec<_>>();
    assert_eq!(codes("").len(), books.len());
    assert!(codes("grimoire").iter().any(|c| c == "SG"), "{:?}", codes("grimoire"));
    assert!(codes("SG").contains(&"SG".to_owned()));
    assert!(!codes("grimoire").contains(&"SR5".to_owned()));
    assert!(codes("street grim").iter().all(|c| c.starts_with("SG")), "{:?}", codes("street grim"));
    assert!(codes("no such book").is_empty());

    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1000.0, 650.0);
    h.app.open_settings(crate::settings_page::Part::HouseRules);
    h.app.settings_editor.current = Some(chummer_core::settings::STANDARD_ID.into());
    h.frames(12);
    h.click_text("Books");
    h.frames(2);
    assert!(h.find_where(|t| t.ends_with(&format!("of {} enabled", books.len()))).is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("Run and Gun").is_some());
    h.app.settings_editor.book_filter = "grimoire".into();
    h.frames(2);
    assert!(h.find_text("Street Grimoire").is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("Run and Gun").is_none(), "filtered out");
}

/// The first-start setup in a short app window: its buttons stay on
/// screen and work, and Escape skips it.
#[test]
fn setup_buttons_reachable_in_a_short_window() {
    // 560 x 360 points: a 1000 x 650 pixel window at a scale of 1.8.
    for (kind, size) in [(ThemeKind::Dark, Vec2::new(560.0, 360.0)), (ThemeKind::Dark, Vec2::new(1000.0, 600.0)), (ThemeKind::Light, MIN)] {
        let mut h = Harness::new(kind);
        h.size = size;
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        h.app.open_setup();
        h.frames(3);
        for label in ["Next", "Skip setup"] {
            let r = h.find_text(label).unwrap_or_else(|| panic!("{kind:?}: no {label}: {:?}", h.on_screen()));
            assert!(inside(r, screen), "{kind:?} {size:?}: {label} at {r:?} is on screen");
        }
        h.click_text("Next");
        h.frames(2);
        assert_eq!(h.app.ux.setup.as_ref().map(|s| s.step.index()), Some(1), "{kind:?}: Next goes on");
        let back = h.find_text("Back").expect("Back");
        assert!(inside(back, screen));
        h.key(Key::Escape, Modifiers::NONE);
        h.frames(2);
        assert!(h.app.ux.setup.is_none(), "{kind:?}: Escape skips the setup");
    }
}

/// The print window lists the sheets at once, with its button on screen.
#[test]
fn print_window_lists_every_sheet() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = Vec2::new(1000.0, 650.0);
    let screen = Rect::from_min_size(Pos2::ZERO, h.size);
    h.open(&fixture("Munin_Career.chum5"));
    h.app.show_print = true;
    h.frames(4);
    let win = window_rect(&h, "character_sheet");
    assert!(inside(win, screen), "{win:?}");
    assert!(inside(h.find_text("Open sheet").expect("Open sheet"), win), "the button is in the window");
    let names: Vec<String> = chummer_core::print::available_sheets(&h.app.lang.code).into_iter().map(|(n, _)| n).collect();
    // (It was named by its file, was not in the list, and "Calendar" opened.)
    assert!(h.app.print_sheet.starts_with("Shadowrun 5") && names.contains(&h.app.print_sheet), "the default is a listed sheet: {}", h.app.print_sheet);
    assert!(h.find_text(&h.app.print_sheet.clone()).is_some(), "and it is in view");
    let rows = names.iter().filter(|n| h.find_text(n).is_some()).count();
    assert!(rows >= 10.min(names.len()), "the sheets are listed: {:?}", h.on_screen());
    let other = names.iter().find(|n| **n != h.app.print_sheet && h.find_text(n).is_some()).unwrap().clone();
    h.click_text(&other);
    assert_eq!(h.app.print_sheet, other);
    h.reset();
}

/// Workspace Play screen: a shotgun's choke selector (not on a pistol),
/// its tooltips, the DV and note it shows, the note on the roll, and
/// undo.
#[test]
fn workspace_play_shotgun_choke() {
    use chummer_core::play::choke::{self, Choke};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin_Career.chum5"));
    let shotgun = buy_item(&mut h, i, "weapon", "Remington 990", None, None);
    buy_item(&mut h, i, "weapon", "Ares Predator V", None, None);
    let with_choke = h.app.views[i].ch().items("weapons", "weapon").into_iter().filter(|w| choke::has_choke(w)).count();
    assert_eq!(with_choke, 1, "only the shotgun has a choke");
    go_special(&mut h, Section::Play);
    h.frames(2);
    assert!(h.find_text("Remington 990").is_some() && h.find_text("Ares Predator V").is_some(), "{:?}", h.on_screen());
    assert_eq!(h.count("Choke"), 1, "one selector, for the shotgun: {:?}", h.on_screen());
    let card = h.find_text("Remington 990").unwrap();
    let narrow = h.find_text("Narrow").expect("Narrow");
    assert!(narrow.top() > card.top() && narrow.top() - card.top() < 80.0, "on the shotgun's card");
    assert!(h.find_where(|t| t.starts_with("11P")).is_some(), "no choke: the weapon's own DV");

    // Medium spread: saved, the DV drops at short range, the note.
    h.click_text("Medium");
    h.frames(2);
    let get = |h: &Harness| choke::choke(chummer_core::items::edit::find(h.app.views[i].ch(), &shotgun).unwrap());
    assert_eq!(get(&h), Some(Choke::Medium));
    assert!(h.find_where(|t| t.starts_with("10P")).is_some(), "DV −1 at short range: {:?}", h.on_screen());
    let note = "Medium spread, Short: DV −1, up to 2 targets within 2 m; defender −3";
    assert!(h.find_text(note).is_some(), "the note: {:?}", h.on_screen());
    // Long range: DV −5 and Accuracy −1.
    h.click_text("L");
    h.frames(2);
    assert!(h.find_text("Medium spread, Long: DV −5, Accuracy −1, up to 4 targets within 6 m; defender −3").is_some(), "{:?}", h.on_screen());
    assert!(h.find_where(|t| t.starts_with("6P")).is_some(), "{:?}", h.on_screen());

    // Roll the shotgun: the note goes with the roll.
    let card = h.find_text("Remington 990").unwrap();
    let r = h.texts.iter().rev().find(|(t, r)| t.starts_with("Roll ") && (r.center().y - card.center().y).abs() < 12.0).map(|(_, r)| *r).expect("the shotgun's Roll");
    h.click_at(r.center());
    h.frames(2);
    let label = h.app.views[i].ws_last_roll_label().unwrap_or_default();
    assert!(label.contains("Remington 990") && label.ends_with("Medium spread, Long: DV −5, Accuracy −1, up to 4 targets within 6 m; defender −3"), "{label}");
    assert!(h.find_where(|t| t.contains("Remington 990 (Longarms), Medium spread, Long")).is_some(), "the roll card: {:?}", h.on_screen());

    // The tooltip of Wide: the defender's modifier and each band.
    let wide = h.find_text("Wide").unwrap();
    h.frame(vec![Event::PointerMoved(wide.center())]);
    h.frames(40);
    let tip = ["Wide spread", "Defender −5 at every range. No Called Shots.", "Short (0-15 m): DV −3, up to 2 targets within 3 m", "Extreme (46-60 m): DV −9, Accuracy −1, up to 6 targets within 12 m"];
    for line in tip {
        assert!(h.find_where(|t| t.contains(line)).is_some(), "tooltip line {line:?}: {:?}", h.on_screen());
    }

    // Clicking the setting again clears it; undo brings it back.
    h.click_text("Medium");
    h.frames(2);
    assert_eq!(get(&h), None);
    assert!(h.app.views[i].doc_mut().undo().is_some());
    h.frames(2);
    assert_eq!(get(&h), Some(Choke::Medium));
}

/// Workspace GM screen: a member's shotgun has the choke selector on its
/// card (N / M / W), the note under it, and the note on the GM's roll.
#[test]
fn workspace_gm_shotgun_choke() {
    use chummer_core::command::{Command, RecordRef};
    use chummer_core::play::choke::{self, Choke};
    let (mut h, members) = gm_with_campaign(ThemeKind::Dark);
    // Tall enough for the whole card.
    h.size = Vec2::new(1600.0, 1400.0);
    // Munin: the card lists the first five weapons, and Munin has two.
    let (member, _) = members[0].clone();
    h.app.gm.as_mut().unwrap().select_member(member);
    h.frames(3);
    let purchase = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, ..Default::default() };
    let doc = h.app.gm.as_mut().unwrap().test_doc_mut(member).expect("the member's character");
    doc.apply(Command::AddItem { tag: "weapon".into(), record: RecordRef { id: String::new(), name: "Remington 990".into() }, purchase }).unwrap();
    h.frames(3);
    let row = h.find_text("Remington 990").unwrap_or_else(|| panic!("the card's weapons: {:?}", h.on_screen()));
    let near = |h: &Harness, text: &str| h.texts.iter().rev().find(|(t, r)| t.trim() == text && (r.center().y - row.center().y).abs() < 12.0).map(|(_, r)| *r);
    for code in ["N", "M", "W"] {
        assert!(near(&h, code).is_some(), "{code} on the shotgun's row: {:?}", h.on_screen());
    }
    // The layout holds still (a panel that grew every frame moved the
    // buttons under the pointer).
    let before = near(&h, "M").unwrap();
    h.frames(3);
    assert_eq!(near(&h, "M"), Some(before), "the card does not move by itself");
    h.click_at(near(&h, "M").unwrap().center());
    h.frames(2);
    let doc = h.app.gm.as_mut().unwrap().test_doc_mut(member).unwrap();
    let w = doc.items("weapons", "weapon").into_iter().find(|w| w.get("name") == "Remington 990").unwrap().clone();
    assert_eq!(choke::choke(&w), Some(Choke::Medium));
    let note = "Medium spread: defender −3, DV −1/−3/−5/−7 by range";
    assert!(h.find_text(note).is_some(), "the note on the card: {:?}", h.on_screen());
    let roll = h.texts.iter().rev().find(|(t, r)| t.starts_with("Roll ") && (r.center().y - row.center().y).abs() < 12.0).map(|(_, r)| *r).expect("the shotgun's Roll");
    h.click_at(roll.center());
    h.frames(2);
    let gm = h.app.gm.as_ref().unwrap();
    let label = gm.rolls().first().map(|r| r.rec.label.clone()).unwrap_or_default();
    assert_eq!(label, format!("Remington 990 ({note})"));
    assert!(h.app.close_campaign(true));
}

/// A player's campaign character whose settings file the GM shared: no
/// "Cannot Find Settings File" (but a note about the custom data it lacks),
/// and in the Character Settings window the preset is listed as the
/// campaign's and is read-only, while the player's own preset of the same
/// file name stays theirs. Duplicating it makes an editable copy.
#[test]
fn campaign_preset_resolves_and_is_read_only() {
    use chummer_core::settings::{self, CampaignSource, CharacterSettings};
    let kind = ThemeKind::Dark;
    let mut h = Harness::new(kind);
    let engine = h.app.engine.clone();
    let tag = unique_preset("campaign");
    let key = format!("{}.xml", settings::file_stem_for(&tag));
    let standard = engine.settings().find(settings::STANDARD_ID).unwrap().clone();
    // The player's own preset under the GM's file name.
    let dir = engine.settings_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let mut mine = standard.raw.clone();
    mine.set_child_text("name", format!("{tag} mine"));
    std::fs::write(dir.join(&key), settings::export_string(&mine)).unwrap();
    let own_before = std::fs::read(dir.join(&key)).unwrap();
    engine.reload_settings().unwrap();
    // The GM's, as a campaign shared it, with custom data this app lacks.
    let mut gm = standard.raw.clone();
    gm.set_child_text("name", "Seattle House");
    gm.child_or_insert("karmacost").set_child_text("karmaattribute", "7");
    let mut entry = chummer_core::xml::Element::new("customdatadirectoryname");
    entry.set_child_text("directoryname", "GM Secret Data");
    entry.set_child_text("order", "0");
    entry.set_child_text("enabled", "True");
    gm.child_or_insert("customdatadirectorynames").push(entry);
    let scope = format!("ui-test/{tag}");
    let hash = CharacterSettings { raw: gm.clone(), file: None, campaign: None }.content_hash();
    let shared = CharacterSettings { raw: gm, file: None, campaign: Some(std::sync::Arc::new(CampaignSource { scope: scope.clone(), campaign: "Seattle Nights".into(), key: key.clone(), hash })) };
    assert!(engine.set_campaign_presets(&scope, vec![shared.clone()]));

    let mut ch = chummer_core::character::Character::load(&fixture("Munin_Career.chum5")).unwrap();
    ch.set_field("settings", &key);
    // (Other tests write presets into the same folder at the same time:
    // the copy is checked by name, not by counting the files.)
    // Outside the campaign the key names the player's own file; a key
    // nobody has shows the warning (the control).
    let mut nowhere = ch.clone();
    nowhere.set_field("settings", "Nobody Has This.xml");
    h.app.views.push(crate::view::CharacterView::new(nowhere, &engine));
    h.app.active = h.app.views.len() - 1;
    h.app.home = None;
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("Settings file “") && t.ends_with("not found")).is_some(), "{kind:?}: the control shows the warning: {:?}", h.on_screen());
    h.app.views.pop();
    h.app.active = 0;

    ch.settings_scope = Some(scope.clone());
    assert_eq!(engine.settings().find_for(&ch).and_then(|p| p.campaign.as_ref()).map(|c| c.campaign.as_str()), Some("Seattle Nights"));
    h.app.views.push(crate::view::CharacterView::new(ch, &engine));
    h.app.active = h.app.views.len() - 1;
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("Settings file “") && t.ends_with("not found")).is_none(), "{kind:?}: no warning: {:?}", h.on_screen());
    assert!(h.find_where(|t| t.contains("Custom data this settings file uses is not installed: GM Secret Data")).is_some(), "{kind:?}: the missing custom data is named: {:?}", h.on_screen());

    // The Settings page's House rules.
    h.app.settings_editor.current = Some(crate::settings_ui::ui_key(&shared));
    h.app.open_settings(crate::settings_page::Part::HouseRules);
    h.frames(12);
    // (The Workspace draws list captions in capitals.)
    assert!(h.find_where(|t| t.trim().eq_ignore_ascii_case("From campaign Seattle Nights (read-only)")).is_some(), "{kind:?}: listed as the campaign's: {:?}", h.on_screen());
    assert!(h.find_where(|t| t.contains("from campaign Seattle Nights, read-only")).is_some(), "{kind:?}: {:?}", h.on_screen());
    assert!(h.find_where(|t| t.contains("Custom data not installed here: GM Secret Data")).is_some(), "{kind:?}: {:?}", h.on_screen());
    assert!(h.find_where(|t| t.trim().eq_ignore_ascii_case("Your presets")).is_some(), "{kind:?}: {:?}", h.on_screen());
    h.click_text("Options");
    h.frames(1);
    h.click_text("Allow initiation in creation");
    h.frames(1);
    assert!(!h.app.settings_editor.dirty, "{kind:?}: read-only");
    // Duplicate makes the player's own copy.
    h.click_text("Duplicate to edit…");
    h.frames(1);
    let copy = format!("{tag} copy");
    h.app.settings_editor.dup_name = Some(copy.clone());
    h.frames(1);
    h.click_text("Create copy");
    h.frames(2);
    let lib = engine.settings();
    let made = lib.presets.iter().find(|p| p.name() == copy).expect("the copy");
    assert!(made.is_user());
    assert_eq!(made.karma("karmaattribute", 5), 7, "the campaign's rules");
    assert_eq!(lib.presets.iter().filter(|p| p.name() == copy).count(), 1, "one copy");
    assert!(made.file.as_ref().is_some_and(|f| f.parent() == Some(dir.as_path()) && f.exists()), "written to the settings folder");
    assert_eq!(std::fs::read(dir.join(&key)).unwrap(), own_before, "the player's own file is untouched");
    assert_eq!(lib.find(&key).unwrap().name(), format!("{tag} mine"));
    assert_eq!(lib.campaign_presets(&scope).count(), 1);

    // Leaving the campaign: the preset is gone, the warning is back.
    assert!(engine.remove_campaign_presets(&scope));
    h.app.ws.settings_part = None;
    h.app.home = None;
    h.app.active = h.app.views.len() - 1;
    h.frames(3);
    assert!(h.find_where(|t| t.starts_with("Settings file “") && t.ends_with("not found")).is_some(), "{kind:?}: {:?}", h.on_screen());
    let _ = std::fs::remove_file(made.file.as_ref().unwrap());
    let _ = std::fs::remove_file(dir.join(&key));
    engine.reload_settings().unwrap();
    h.reset();
}

/// An online campaign keeps its own rules: the GM picks a preset of
/// theirs (the campaign gets a copy), edits the campaign's copy in
/// Character Settings and saves it for the campaign; the server has the
/// change, and the GM's own file is untouched.
#[test]
fn gm_edits_the_campaigns_rules() {
    use chummer_core::settings;
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let engine = h.app.engine.clone();
    let tag = unique_preset("rules");
    let key = format!("{}.xml", settings::file_stem_for(&tag));
    let dir = engine.settings_dir().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let mut mine = engine.settings().find(settings::STANDARD_ID).unwrap().raw.clone();
    mine.set_child_text("name", &tag);
    std::fs::write(dir.join(&key), settings::export_string(&mine)).unwrap();
    let own_before = std::fs::read(dir.join(&key)).unwrap();
    engine.reload_settings().unwrap();
    h.frames(1);
    // The rules: the GM's preset, given to the campaign.
    h.app.gm.as_mut().unwrap().set_rules(&engine, key.clone(), false);
    let server_has = |h: &Harness, f: &dyn Fn(&str) -> bool| gm_session(h).try_replica().and_then(|r| r.membership().and_then(|m| m.presets.iter().find(|p| p.key == key).and_then(|p| p.xml.clone()))).is_some_and(|x| f(&x));
    frames_until(&mut h, "the rules on the server", |h| gm_session(h).try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.rules.as_ref().is_some_and(|r| r.preset == key))) && server_has(h, &|_| true));
    let scope = h.app.gm.as_ref().unwrap().rules_scope().expect("joined");
    let shared = engine.settings().campaign_presets(&scope).find(|p| p.key() == key).cloned().expect("the campaign's copy here");
    // Character Settings: the campaign's copy, the GM's to edit.
    h.app.settings_editor.current = Some(crate::settings_ui::ui_key(&shared));
    h.app.open_settings(crate::settings_page::Part::HouseRules);
    h.frames(12);
    let name = h.app.gm.as_ref().unwrap().campaign.name.clone();
    assert!(h.find_where(|t| t.trim().eq_ignore_ascii_case(&format!("Campaign {name} (yours as GM)"))).is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("Duplicate to edit…").is_none(), "editable: {:?}", h.on_screen());
    let initiation = shared.flag("allowinitiationincreatemode");
    h.click_text("Options");
    h.frames(1);
    h.click_text("Allow initiation in creation");
    h.frames(1);
    assert!(h.app.settings_editor.dirty, "edited");
    h.click_text("Save for the campaign");
    let want = format!("<allowinitiationincreatemode>{}</allowinitiationincreatemode>", if initiation { "False" } else { "True" });
    frames_until(&mut h, "the change on the server", |h| server_has(h, &|x| x.contains(&want)));
    assert_eq!(engine.settings().campaign_presets(&scope).find(|p| p.key() == key).map(|p| p.flag("allowinitiationincreatemode")), Some(!initiation), "in use here");
    assert_eq!(std::fs::read(dir.join(&key)).unwrap(), own_before, "the GM's own file is untouched");
    // The GM's own file says the campaign has its own copy, and can
    // replace it.
    let own = engine.settings().presets.iter().find(|p| p.key() == key && p.is_user()).cloned().expect("the GM's file");
    h.app.settings_editor.current = Some(crate::settings_ui::ui_key(&own));
    h.frames(3);
    assert!(h.find_where(|t| t.contains("has its own copy of this file: changes here do not reach it")).is_some(), "{:?}", h.on_screen());
    h.click_text("Send to the campaign");
    let back = format!("<allowinitiationincreatemode>{}</allowinitiationincreatemode>", if initiation { "True" } else { "False" });
    frames_until(&mut h, "the GM's file on the server", |h| server_has(h, &|x| x.contains(&back)));
    h.app.ws.settings_part = None;
    let _ = std::fs::remove_file(dir.join(&key));
    engine.reload_settings().unwrap();
    assert!(h.app.close_campaign(true));
    h.frames(1);
}

/// A campaign's settings file for new characters: the GM screen's
/// New character and New Critter wizards start on it.
#[test]
fn campaign_default_preset_starts_the_wizards() {
    let h = Harness::new(ThemeKind::Dark);
    let engine = &h.app.engine;
    let presets = chummer_core::chargen::creation_presets(engine);
    let (i, p) = presets.iter().enumerate().find(|(_, p)| p.name() != presets[0].name()).expect("two presets");
    assert_eq!(crate::wizard::preset_index(engine, &p.key(), None), i);
    // By name too (what older files hold), and the first for none.
    assert_eq!(crate::wizard::preset_index(engine, &p.name(), None), i);
    assert_eq!(crate::wizard::preset_index(engine, "", None), 0);
    // Required by the campaign: only it is offered.
    let only = crate::wizard::offered(engine, None, Some(&p.key()));
    assert_eq!(only.iter().map(|o| o.key()).collect::<Vec<_>>(), [p.key()]);
    assert_eq!(crate::wizard::offered(engine, None, None).len(), presets.len());
    let c = chummer_core::campaign::Campaign { default_settings: p.key(), ..Default::default() };
    let back: chummer_core::campaign::Campaign = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(back.default_settings, p.key(), "kept in the campaign file");
}

// GUI frame times for the performance suite (ignored here).
mod alignment;
mod boards;
mod catalog_panel;
mod inventory_org;
mod item_details;
mod item_dock;
mod perf;
mod raster;
mod shots;

// ----- free-text specializations -----

/// The guid of character `i`'s active skill `name`.
fn skill_guid(h: &Harness, i: usize, name: &str) -> String {
    let id = h.app.engine.catalog.active.iter().find(|d| d.name == name).unwrap_or_else(|| panic!("no skill {name}")).id.clone();
    h.app.views[i].ch().skills.iter().find(|s| s.suid.eq_ignore_ascii_case(&id)).unwrap().guid.clone()
}

fn skill_specs(h: &Harness, i: usize, guid: &str) -> Vec<String> {
    h.app.views[i].ch().skills.iter().find(|s| s.guid == guid).unwrap().specs.iter().map(|s| s.name.clone()).collect()
}

/// The specialized pool drawn on screen: "7 (9)".
fn specialized_pool(h: &Harness) -> Option<(i32, i32)> {
    h.texts.iter().find_map(|(t, _)| {
        let (a, b) = t.trim().split_once(" (")?;
        Some((a.parse().ok()?, b.strip_suffix(')')?.parse().ok()?))
    })
}

/// Skills page with the list filtered to `skill`, which gets rating 3.
fn skills_page_for(kind: ThemeKind, fixture_name: &str, skill: &str) -> (Harness, usize, String) {
    let mut h = Harness::new(kind);
    let i = h.open(&fixture(fixture_name));
    let guid = skill_guid(&h, i, skill);
    if !h.app.views[i].ch().created {
        assert!(h.app.views[i].doc_mut().set(chummer_core::command::Command::SetSkillBase { skill: guid.clone(), value: 3 }));
    }
    h.app.views[i].ws_go(Section::Page(Tab::Skills));
    h.size = WIDE;
    h.frames(2);
    h.click_text(&h.app.lang.tr("Filter skills"));
    h.type_text(skill);
    h.frames(2);
    (h, i, guid)
}

/// Type a specialization into the skill's box and press Enter.
fn type_spec(h: &mut Harness, hint: &str, text: &str) {
    h.click_where(hint, |t| t.starts_with(hint));
    h.type_text(text);
    h.frames(1);
    h.key(Key::Enter, Modifiers::NONE);
    h.frames(2);
}

fn creation_custom_spec(kind: ThemeKind) {
    let (mut h, i, guid) = skills_page_for(kind, "Munin.chum5", "Unarmed Combat");
    assert!(specialized_pool(&h).is_none(), "no specialization yet: {:?}", h.on_screen());
    let hint = h.app.lang.tr("Specialization");
    // Not one of the data's specializations: any text.
    type_spec(&mut h, &hint, "Kicks");
    assert_eq!(skill_specs(&h, i, &guid), ["Kicks"], "{:?}", h.app.status);
    let (pool, spec) = specialized_pool(&h).unwrap_or_else(|| panic!("pool (pool+2) shown: {:?}", h.on_screen()));
    assert_eq!(spec, pool + 2);
    assert!(h.find_text("Kicks +2").is_some(), "the skill's line shows it: {:?}", h.on_screen());
    // One specialization per skill at creation (SR5 p. 129): the box adds
    // no second one while Kicks is there.
    type_spec(&mut h, &hint, "Blocking");
    assert_eq!(skill_specs(&h, i, &guid), ["Kicks"], "still one");
    // The line's × removes it; then the box takes another, also from the list.
    h.click_text(crate::workspace::icons::X);
    h.frames(2);
    assert!(skill_specs(&h, i, &guid).is_empty(), "removed: {:?}", h.app.status);
    h.click_where(&hint, |t| t.starts_with(&hint));
    h.type_text("Block");
    h.frames(2);
    h.click_text("Blocking");
    h.frames(2);
    assert_eq!(skill_specs(&h, i, &guid), ["Blocking"], "picked from the list");
    assert!(h.find_text("Blocking +2").is_some());
    // Undo goes back through both.
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert!(skill_specs(&h, i, &guid).is_empty());
    h.key(Key::Z, Modifiers::COMMAND);
    h.frames(2);
    assert_eq!(skill_specs(&h, i, &guid), ["Kicks"]);
}

#[test]
fn workspace_custom_specialization_in_creation() {
    creation_custom_spec(ThemeKind::Light);
}

fn career_custom_spec(kind: ThemeKind) {
    let (mut h, i, guid) = skills_page_for(kind, "Munin_Career.chum5", "Pistols");
    h.app.views[i].doc_mut().apply(chummer_core::command::Command::SetKarma { value: 20 }).unwrap();
    h.frames(2);
    let hint = h.app.lang.tr_fmt("Specialization ({0} karma)", &[&7]);
    type_spec(&mut h, &hint, "Ares Predator V");
    assert_eq!(skill_specs(&h, i, &guid), ["Ares Predator V"], "{:?}", h.app.status);
    assert_eq!(h.app.views[i].ch().karma, 13, "7 karma");
    let (pool, spec) = specialized_pool(&h).unwrap_or_else(|| panic!("pool (pool+2) shown: {:?}", h.on_screen()));
    assert_eq!(spec, pool + 2);
    // The box is empty again; the same name is refused and costs nothing.
    type_spec(&mut h, &hint, "ares predator v");
    assert_eq!(skill_specs(&h, i, &guid), ["Ares Predator V"]);
    assert_eq!(h.app.views[i].ch().karma, 13);
    // Career mode buys more than one (SR5 p. 129); the line lists them all.
    type_spec(&mut h, &hint, "Revolvers");
    assert_eq!(skill_specs(&h, i, &guid), ["Ares Predator V", "Revolvers"], "{:?}", h.app.status);
    assert_eq!(h.app.views[i].ch().karma, 6, "7 karma each");
    assert!(h.find_where(|t| t.starts_with("Ares Predator V, Revolvers")).is_some(), "{:?}", h.on_screen());
}

#[test]
fn workspace_custom_specialization_in_career() {
    career_custom_spec(ThemeKind::Dark);
}

fn knowledge_spec(kind: ThemeKind, fixture_name: &str, career: bool) {
    let mut h = Harness::new(kind);
    let i = h.open(&fixture(fixture_name));
    let guid = h.app.views[i].ch().knowledge_skills.iter().find(|k| k.name == "Zoology").unwrap().guid.clone();
    if career {
        h.app.views[i].doc_mut().apply(chummer_core::command::Command::SetKarma { value: 20 }).unwrap();
    }
    h.app.views[i].ws_go(Section::Page(Tab::Skills));
    // Tall: the knowledge table sits below the active skills and groups.
    h.size = Vec2::new(WIDE.x, 2400.0);
    h.frames(2);
    // Only Zoology: no active skill matches.
    h.click_text(&h.app.lang.tr("Filter skills"));
    h.type_text("Zoology");
    h.frames(2);
    let hint = if career { h.app.lang.tr_fmt("Specialization ({0} karma)", &[&7]) } else { h.app.lang.tr("Specialization") };
    type_spec(&mut h, &hint, "Paracritters");
    let specs = |h: &Harness| h.app.views[i].ch().knowledge_skills.iter().find(|k| k.guid == guid).unwrap().specs.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
    assert_eq!(specs(&h), ["Paracritters"], "{:?}", h.app.status);
    let (pool, spec) = specialized_pool(&h).unwrap_or_else(|| panic!("pool (pool+2) shown: {:?}", h.on_screen()));
    assert_eq!(spec, pool + 2);
    if career {
        assert_eq!(h.app.views[i].ch().karma, 13, "KarmaKnowledgeSpecialization 7");
    } else {
        assert!(h.find_text("Paracritters +2").is_some(), "the skill's line shows it: {:?}", h.on_screen());
        h.key(Key::Z, Modifiers::COMMAND);
        h.frames(2);
        assert!(specs(&h).is_empty(), "undo");
    }
}

#[test]
fn workspace_knowledge_specialization() {
    knowledge_spec(ThemeKind::Light, "Munin.chum5", false);
    knowledge_spec(ThemeKind::Dark, "Munin_Career.chum5", true);
}

/// A campaign whose only member has Unarmed Combat (Knucks) and Knucks.
fn knucks_campaign_file() -> (PathBuf, String) {
    use chummer_core::campaign::{Campaign, Encounter, Member, MemberKind};
    use chummer_core::character::Character;
    use chummer_core::command::{self, Command, Envelope, RecordRef};
    let engine = Engine::load().unwrap();
    let mut ch = Character::load(&fixture("Munin_Career.chum5")).unwrap();
    let id = engine.catalog.active.iter().find(|d| d.name == "Unarmed Combat").unwrap().id.clone();
    let guid = ch.skills.iter().find(|s| s.suid.eq_ignore_ascii_case(&id)).unwrap().guid.clone();
    let purchase = chummer_core::items::Purchase { qty: 1.0, cost_multiplier: 1.0, free: true, ..Default::default() };
    // Skill points are set while creating (career raises them with karma).
    ch.created = false;
    for cmd in [
        Command::SetSkillBase { skill: guid.clone(), value: 3 },
        Command::AddItem { tag: "weapon".into(), record: RecordRef { id: String::new(), name: "Knucks".into() }, purchase },
    ] {
        command::apply(&mut ch, &engine, &Envelope::new(cmd, 1, 3_000_000_000_000, "")).unwrap();
    }
    chummer_core::chargen::add_specialization(&mut ch, &guid, "Knucks").unwrap();
    ch.created = true;
    let path = scratch().join(format!("ui-knucks-{:?}.chummercampaign", std::thread::current().id()).replace(['(', ')'], ""));
    let mut c = Campaign::new("UI test");
    c.encounters.push(Encounter::new("Encounter 1"));
    c.add(Member { player: "Anna".into(), ..Member::embedded(MemberKind::Character, &ch) });
    c.save(&path).unwrap();
    (path, ch.field("name"))
}

fn gm_spec_marker(kind: ThemeKind) {
    let mut h = Harness::new(kind);
    // Tall enough for the whole card below the party strip.
    h.size = Vec2::new(1600.0, 1400.0);
    let (path, _) = knucks_campaign_file();
    h.app.open_campaign(&path);
    assert!(h.app.gm.is_some(), "{:?}", h.app.status);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Encounter;
    h.frames(3);
    let marked = |h: &Harness| h.texts.iter().any(|(t, _)| t.trim().trim_start_matches(&h.app.lang.tr("Roll")).trim().strip_suffix('*').is_some_and(|n| n.parse::<i32>().is_ok()));
    if !marked(&h) {
        // Select the member to show its card.
        let gm = h.app.gm.as_mut().unwrap();
        gm.selected = Some(gm.campaign.members[0].id);
        h.frames(3);
    }
    assert!(marked(&h), "a weapon pool marked N*: {:?}", h.on_screen());
}

#[test]
fn workspace_gm_weapon_pool_shows_the_specialization() {
    gm_spec_marker(ThemeKind::Dark);
}

/// Export to Chummer5a first says that the programs differ and
/// where to report problems; Cancel closes it without exporting. (Export…
/// would open a real file dialog, so the test stops before it.)
#[test]
fn export_to_chummer_shows_the_notice_first() {
    let kind = ThemeKind::Dark;
    let mut h = Harness::new(kind);
    let idx = h.open(&fixture("Munin.chum5"));
    h.frames(2);
    h.app.export_chummer(idx);
    h.frames(2);
    assert!(h.app.io.ask_export.is_some());
    assert!(h.find_where(|t| t.contains("not to the Chummer5a team")).is_some(), "{:?}", h.on_screen());
    assert!(h.find_text("Don't show this again").is_some());
    h.click_text("Cancel");
    h.frames(2);
    assert!(h.app.io.ask_export.is_none());
    assert!(h.find_where(|t| t.contains("not to the Chummer5a team")).is_none());
}

/// Relationships: Move Up and Move Down are on the drag handle's
/// right-click menu, and Move Up moves the contact (the handle found is
/// the last contact's).
#[test]
fn contact_handle_menu_moves() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Relationships));
    h.frames(3);
    let names = |h: &Harness| chummer_core::contacts::of_type(h.app.views[h.app.active].ch(), chummer_core::contacts::ContactType::Contact).iter().map(|c| c.get("name")).collect::<Vec<_>>();
    let before = names(&h);
    let handle = h.find_text(crate::workspace::icons::DOTS_SIX_VERTICAL).expect("a drag handle");
    let pos = handle.center();
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(pos)]);
    h.frame(vec![button(true)]);
    h.frame(vec![button(false)]);
    h.frames(2);
    assert!(h.find_text("Move Up").is_some() && h.find_text("Move Down").is_some(), "the menu: {:?}", h.on_screen());
    h.click_text("Move Up");
    h.frames(2);
    let after = names(&h);
    let n = before.len();
    assert_eq!((after[n - 2].clone(), after[n - 1].clone()), (before[n - 1].clone(), before[n - 2].clone()), "the last contact moved up");
}


/// The side panel keeps the width it was dragged to on every page (its
/// content never pushes it wider, frame after frame).
#[test]
fn inspector_keeps_its_width() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let i = h.open(&fixture("Munin_Career.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.app.ws.inspector = Some(true);
    let id = egui::Id::new("ws_inspector");
    for s in [Section::Play, Section::Page(Tab::Common), Section::Gear(2)] {
        match s {
            Section::Play => go_special(&mut h, s),
            _ => {
                let ws_id = h.app.views[i].ws_id();
                h.app.ws.leave_special(ws_id);
                h.app.views[i].ws_go(s);
            }
        }
        h.frames(3);
        // As if dragged narrow.
        let mut st = egui::containers::panel::PanelState::load(&h.ctx, id).expect("the panel");
        st.rect.min.x = st.rect.max.x - 250.0;
        h.ctx.data_mut(|d| d.insert_persisted(id, st));
        h.frames(2);
        let w0 = egui::containers::panel::PanelState::load(&h.ctx, id).unwrap().rect.width();
        h.frames(60);
        let w1 = egui::containers::panel::PanelState::load(&h.ctx, id).unwrap().rect.width();
        assert!((w1 - w0).abs() < 1.0, "{s:?}: the side panel went from {w0} to {w1}");
    }
}

/// Screenshots of the GM screen (run by hand: `cargo test shots_gm -- --ignored`).
#[test]
#[ignore]
fn shots_gm() {
    let (mut h, members) = gm_with_campaign(ThemeKind::Light);
    h.size = Vec2::new(1400.0, 900.0);
    h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Table;
    h.shot("gm-table");
    {
        let App { gm, views, .. } = &mut h.app;
        let gm = gm.as_mut().unwrap();
        gm.add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
        gm.roll_initiative(views);
        gm.page = crate::gm_screen::drawer::GmPage::Encounter;
        gm.selected = Some(members[0].0);
        let c = gm.campaign.encounters[0].combatants.iter().find(|c| c.member == Some(members[0].0)).map(|c| c.id);
        gm.combatant = c;
    }
    h.frames(3);
    h.shot("gm-encounter");
    h.size = Vec2::new(1800.0, 1000.0);
    h.shot("gm-encounter-wide");
}

/// The vehicles catalog: a column per stat (Seats among them) and the
/// selected vehicle's stats as tiles. (`--ignored` also saves a
/// screenshot.)
#[test]
fn workspace_vehicle_catalog_stats() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Page(Tab::Vehicles));
    h.frames(2);
    h.app.views[i].ws_open_catalog((Tab::Vehicles, 0), "vehicle");
    h.size = Vec2::new(1700.0, 950.0);
    h.frames(30);
    catalog_search(&mut h, i, "Americar");
    h.frames(3);
    for t in ["Seats", "Speed", "Pilot", "Acceleration"] {
        assert!(h.find_text(&h.app.lang.tr(t)).is_some(), "{t} shown: {:?}", h.on_screen());
    }
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("vehicle-catalog");
    }
    // The filters: Stats at least, for vehicles.
    let filters = h.app.lang.tr("Filters");
    h.click_where("the Filters button", |t| t.starts_with(filters.as_str()));
    h.frames(3);
    assert!(h.find_text(&h.app.lang.tr("Stats at least").to_uppercase()).is_some(), "Stats at least in the filters: {:?}", h.on_screen());
    egui::Popup::close_all(&h.ctx);
    h.frames(2);
    // Seats, highest first: from Sort by (the catalog is too narrow for
    // the Seats column).
    let filters = h.app.lang.tr("Filters");
    h.click_where("the Filters button", |t| t.starts_with(filters.as_str()));
    h.frames(3);
    let choose = h.app.lang.tr("Choose a value");
    h.click_where("Sort by's menu", |t| t.starts_with(&choose));
    h.frames(3);
    let most = h.app.lang.tr_fmt("{0}, highest first", &[&h.app.lang.tr("Seats")]);
    h.click_where("Seats", |t| t == most);
    h.frames(3);
    let id = crate::workspace::table::table_id(("ws_catalog", Tab::Vehicles as u8, 0usize, "vehicle"));
    assert_eq!(crate::workspace::table::sort_of(&h.ctx, id), Some(("x7".to_owned(), false)), "sorted by Seats, highest first");
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("vehicle-catalog-filters");
    }
}

/// A record the character buys, picked in the palette, opens the catalog
/// of its page with it selected; "rcc" finds the Rigger Command Consoles
/// (by their category's initials), and the catalog search finds them by
/// their category in any case.
#[test]
fn workspace_palette_buys_records() {
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    h.frames(2);
    h.palette_pick("Maersk Spider");
    h.frames(3);
    assert_eq!(h.app.views[i].ws_tab(), Tab::StreetGear);
    assert_eq!(h.app.views[i].ws_catalog_kinds().1, Some("gear"));
    assert!(h.app.views[i].ws_catalog_has_selection(), "{:?}", h.on_screen());
    assert!(h.find_text("Maersk Spider").is_some(), "{:?}", h.on_screen());
    catalog_search(&mut h, i, "rigger command");
    assert!(h.find_text("Essy Motors DroneMaster").is_some(), "{:?}", h.on_screen());
    catalog_search(&mut h, i, "RCC");
    assert!(h.find_text("Essy Motors DroneMaster").is_some(), "{:?}", h.on_screen());
}

/// A rule entry (from the game data's list of actions) comes first in
/// Ctrl+K when its name is typed, before items whose text mentions it,
/// and Enter shows it. The texts are invented.
#[test]
fn knowledge_rule_comes_first_in_the_palette() {
    use chummer_core::knowledge::{Entry, Kind};
    use chummer_core::sources::SourceRef;
    let rule = Entry::of_record(Kind::Rule, "actions.xml", "3f40af85-650f-4398-8224-a0cb29415c1d", "Full Defense", &SourceRef { book: "SR5".into(), page: 168 }, "FULL DEFENSE\n\nAn invented ruling: you stand very still and hope the full defense holds.\n\n\u{2022} STANDING STILL\n\u{2022} HOPING".into());
    let item = Entry::item("gear.xml", "invented-wall", "Invented Wall", &SourceRef { book: "SR5".into(), page: 450 }, "A wall to hide behind while on full defense.".into());
    // (The scratch folders first: the knowledge base is then theirs.)
    scratch();
    crate::knowledge_ui::with_own(|s| {
        s.add(&rule).unwrap();
        s.add(&item).unwrap();
    })
    .unwrap();
    for theme in [ThemeKind::Dark, ThemeKind::Light] {
        let mut h = Harness::new(theme);
        h.key(Key::K, Modifiers::COMMAND);
        h.frame(Vec::new());
        h.type_text("full defense");
        h.frames(2);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while h.app.ws.palette.needs_records() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
            h.frame(Vec::new());
        }
        h.frames(2);
        // (The first drawn: the list, not the preview under it.)
        let first = |name: &str| h.texts.iter().find(|(t, _)| t == name).map(|(_, r)| *r);
        let (rule_at, item_at) = (first("Full Defense"), first("Invented Wall"));
        assert!(rule_at.zip(item_at).is_some_and(|(r, i)| r.top() < i.top()), "the rule first: {:?}", h.on_screen());
        assert!(h.find_where(|t| t.starts_with("Rule (SR5 p. 168)")).is_some(), "labelled a rule: {:?}", h.on_screen());
        let tag = if theme == ThemeKind::Dark { "dark" } else { "light" };
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-rule-palette"));
        }
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(3);
        assert!(h.app.show_knowledge, "Enter opened the Knowledge window");
        assert!(h.find_where(|t| t.contains("stand very still")).is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-rule-window"));
        }
    }
}

/// The books index: pages in Ctrl+K under "In the books", the search
/// view grouped by book, and the indexing chip. The pages are invented.
#[test]
fn books_index_in_the_palette_and_its_view() {
    use chummer_core::knowledge::books::{BooksIndex, Pdf};
    scratch();
    let path = chummer_core::knowledge::books::default_path().unwrap();
    let mut ix = BooksIndex::open(&path).unwrap();
    let outline = |a: &str, b: &str| vec![(1, 0, a.to_owned()), (2, 1, b.to_owned())];
    let page = |w: &str| format!("Some invented text before. The {w} rule says to stand very still and count to ten; then the turn passes. More invented words after the rule.");
    for (book, a, b, words) in [("SR5", "Combat", "Holding Still", ["statue stance", "statue stance"]), ("RG", "Killshots", "Stances", ["statue stance", "turtle stance"]), ("~House notes", "Notes", "Table Rulings", ["statue stance", "pause"])] {
        let pdf = Pdf { book: book.into(), path: format!("/invented/{book}.pdf").into(), offset: 0 };
        ix.store(&pdf, &(1, 1, book.into()), &[page(words[0]), page(words[1])], &outline(a, b)).unwrap();
    }
    drop(ix);
    for theme in [ThemeKind::Dark, ThemeKind::Light] {
        let tag = if theme == ThemeKind::Dark { "dark" } else { "light" };
        let mut h = Harness::new(theme);
        h.key(Key::K, Modifiers::COMMAND);
        h.frame(Vec::new());
        h.type_text("statue stance");
        h.frames(3);
        assert!(h.find_text("IN THE BOOKS").is_some(), "{:?}", h.on_screen());
        assert!(h.find_where(|t| t == "SR5 p. 1" || t == "SR5 p. 2").is_some(), "the printed page: {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-books-palette"));
        }
        // The last row opens the view.
        for _ in 0..10 {
            if h.find_text("Search the books").is_some() {
                break;
            }
            h.key(Key::ArrowDown, Modifiers::NONE);
            h.frames(2);
        }
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(3);
        assert!(h.app.books_view.open, "{:?}", h.on_screen());
        assert!(h.find_text("House notes").is_some() && h.find_text("search only").is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-books-view"));
        }
        // A book filter: RG only.
        h.click_text("RG 1");
        h.frames(3);
        assert!(h.find_text("House notes").is_none(), "{:?}", h.on_screen());
        // A hit opens its PDF: this one is not there.
        h.click_where("the RG hit", |t| t.starts_with("RG p. 1"));
        h.frames(2);
        assert!(h.app.status.as_ref().is_some_and(|(m, err)| *err && m.contains("not there any more")), "{:?}", h.app.status);
        h.app.books_view.open = false;
        // Settings › Sourcebooks: the search-only PDFs.
        h.app.pdfs.search_only = vec!["/invented/House notes.pdf".into()];
        h.key(Key::K, Modifiers::COMMAND);
        h.frame(Vec::new());
        h.type_text("Sourcebooks");
        h.frames(3);
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(4);
        assert!(h.find_text("House notes.pdf").is_some() && h.find_text("Add PDFs to search…").is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-books-search-only"));
        }
        h.app.pdfs.search_only.clear();
        // The chip while it indexes.
        let label = crate::books_ui::indexing_label(&h.app.lang, 12, 35);
        let id = format!("books-index-shot-{tag}");
        crate::bg::spawn(&h.ctx.clone(), id.clone(), label.clone(), || std::thread::sleep(std::time::Duration::from_secs(3)));
        h.frames(3);
        assert!(h.find_where(|t| t.contains(&label)).is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-books-indexing"));
        }
        crate::bg::wait(&id, std::time::Duration::from_secs(5));
    }
}

/// A small PDF of invented pages, with bookmarks: (heading, lines) per
/// page.
fn invented_pdf(path: &Path, pages: &[(&str, &[&str])]) {
    let mut objs: Vec<String> = Vec::new();
    let n = pages.len();
    // 1 catalog, 2 pages, 3 outlines, 4 font, 5 bold font; then per page:
    // page, contents, bookmark.
    let page_id = |i: usize| 6 + i * 3;
    objs.push("<< /Type /Catalog /Pages 2 0 R /Outlines 3 0 R /PageMode /UseOutlines >>".into());
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", (0..n).map(|i| format!("{} 0 R", page_id(i))).collect::<Vec<_>>().join(" ")));
    objs.push(format!("<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {n} >>", page_id(0) + 2, page_id(n - 1) + 2));
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".into());
    for (i, (head, lines)) in pages.iter().enumerate() {
        let id = page_id(i);
        objs.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R /Resources << /Font << /F1 4 0 R /F2 5 0 R >> >> >>", id + 1));
        let mut c = format!("BT /F2 22 Tf 72 712 Td ({head}) Tj ET BT /F1 12 Tf 72 680 Td 16 TL");
        for l in *lines {
            c.push_str(&format!(" ({l}) Tj T*"));
        }
        c.push_str(" ET");
        objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()));
        let mut b = format!("<< /Title ({head}) /Parent 3 0 R /Dest [{id} 0 R /Fit]");
        if i > 0 {
            b.push_str(&format!(" /Prev {} 0 R", page_id(i - 1) + 2));
        }
        if i + 1 < n {
            b.push_str(&format!(" /Next {} 0 R", page_id(i + 1) + 2));
        }
        b.push_str(" >>");
        objs.push(b);
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
    }
    let xref = out.len();
    out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
    for o in offsets {
        out.push_str(&format!("{o:010} 00000 n \n"));
    }
    out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1));
    std::fs::write(path, out).unwrap();
}

/// The Book pane: an invented PDF at a page, its bookmarks, a search hit
/// marked, and a selection made into a knowledge entry.
#[test]
fn book_pane_shows_marks_and_makes_an_entry() {
    use chummer_core::knowledge::books::{BooksIndex, Pdf};
    use chummer_core::sources::{SourceRef, Sourcebook};
    if !crate::book_viewer::can_view() {
        eprintln!("no pdfium (tools/fetch-pdfium): skipped");
        return;
    }
    let dir = scratch();
    let path = dir.join("invented-book.pdf");
    let body1: &[&str] = &["Widgets are small things that hum.", "Every widget wants a name and a shelf.", "Keep them dry and away from gadgets."];
    let body2: &[&str] = &["The statue stance: stand very still and count to ten.", "While in the statue stance a widget cannot be moved.", "Then the turn passes to the next widget in line."];
    let body3: &[&str] = &["Gadgets click where widgets hum.", "A gadget is never a widget, whatever it says."];
    invented_pdf(&path, &[("Widgets", body1), ("Statue Stance", body2), ("Gadgets", body3)]);
    // The books index has the same invented pages (search in the book).
    let mut ix = BooksIndex::open(&chummer_core::knowledge::books::default_path().unwrap()).unwrap();
    let pdf = Pdf { book: "XW".into(), path: path.clone(), offset: 0 };
    let text = |h: &str, b: &[&str]| format!("{h} {}", b.join(" "));
    ix.store(&pdf, &(1, 1, "x".into()), &[text("Widgets", body1), text("Statue Stance", body2), text("Gadgets", body3)], &[(1, 0, "Widgets".into()), (2, 0, "Statue Stance".into()), (3, 0, "Gadgets".into())]).unwrap();
    drop(ix);
    for theme in [ThemeKind::Dark, ThemeKind::Light] {
        let tag = if theme == ThemeKind::Dark { "dark" } else { "light" };
        let mut h = Harness::new(theme);
        h.app.pdfs.books.insert("XW".into(), Sourcebook { path: Some(path.clone()), offset: 0 });
        // A book link: the pane at the page, the bookmarks beside it.
        let mut status = None;
        crate::pdf_ui::open(&h.app.pdfs, &SourceRef { book: "XW".into(), page: 2 }, &mut status);
        assert!(status.is_none(), "{status:?}");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !h.app.book.ready(2) && std::time::Instant::now() < end {
            h.frame(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // (Folded at first in a narrow pane; the toggle shows them.)
        h.app.book.set_outline(true);
        h.frames(3);
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-book-pane"));
        }
        assert!(h.app.book.open && h.app.book.ready(2), "{:?}", h.on_screen());
        assert!(h.find_text("Statue Stance").is_some(), "the bookmark: {:?}", h.on_screen());
        assert_eq!(h.app.book.current_page(), 2);
        // A search hit: the words marked.
        let mut status = None;
        crate::books_ui::open(&h.app.pdfs, &path, "XW", 2, "XW p. 2", "statue stance", &mut status);
        h.frames(6);
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-book-hit"));
        }
        // A selection made into an entry.
        assert!(h.app.book.select(2, "stand very still and count to ten"));
        h.frames(3);
        assert!(h.find_text("Make an entry from selection").is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-book-selection"));
        }
        h.click_text("Make an entry from selection");
        h.frames(4);
        assert!(h.app.show_knowledge, "the knowledge window");
        assert!(h.find_where(|t| t.contains("stand very still and count to ten")).is_some(), "the text in the editor: {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-book-entry"));
        }
        // Opened for a record (a book link's popup, the Gaps queue): the
        // entry is that record's.
        h.click_text("Cancel");
        h.frames(2);
        crate::book_viewer::set_context(crate::knowledge_ui::Find::record("gear.xml", "invented-gadget", "Invented Gadget"));
        let mut status = None;
        crate::pdf_ui::open(&h.app.pdfs, &SourceRef { book: "XW".into(), page: 2 }, &mut status);
        h.frames(4);
        assert!(h.app.book.select(2, "count to ten"));
        h.frames(2);
        h.click_text("Make an entry from selection");
        h.frames(4);
        assert!(h.find_where(|t| t == "Invented Gadget").is_some(), "the record's entry: {:?}", h.on_screen());
        assert!(h.find_where(|t| t.contains("count to ten")).is_some(), "{:?}", h.on_screen());
    }
}

/// The Book pane: a "see p. N" link goes there, Back and Forward
/// (Alt+←/→) return; a selection feeds the gap being filled. Invented
/// pages.
#[test]
fn book_pane_links_history_and_gaps() {
    use chummer_core::sources::{SourceRef, Sourcebook};
    if !crate::book_viewer::can_view() {
        return;
    }
    let dir = scratch();
    let path = dir.join("invented-links.pdf");
    let p1: &[&str] = &["Widgets are small things that hum.", "Keep them dry."];
    let p2: &[&str] = &["The statue stance: stand very still.", "For gadgets, see p. 3 of this book."];
    let p3: &[&str] = &["Gadgets click where widgets hum."];
    invented_pdf(&path, &[("Widgets", p1), ("Statue Stance", p2), ("Gadgets", p3)]);
    let mut h = Harness::new(ThemeKind::Dark);
    h.app.pdfs.books.insert("XW".into(), Sourcebook { path: Some(path.clone()), offset: 0 });
    let wait = |h: &mut Harness, p: u32| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !h.app.book.ready(p) && std::time::Instant::now() < end {
            h.frame(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        h.frames(3);
    };
    let mut status = None;
    crate::pdf_ui::open(&h.app.pdfs, &SourceRef { book: "XW".into(), page: 2 }, &mut status);
    wait(&mut h, 2);
    // The link: hovered, clicked, the page shown. (After the glide.)
    h.frames(30);
    let at = h.app.book.screen_rect(2, "p. 3").expect("the link on the page").center();
    h.click_at(at);
    h.frames(30);
    assert_eq!(h.app.book.current_page(), 3, "followed");
    h.key(Key::ArrowLeft, Modifiers::ALT);
    h.frames(30);
    assert_eq!(h.app.book.current_page(), 2, "back");
    h.key(Key::ArrowRight, Modifiers::ALT);
    h.frames(30);
    assert_eq!(h.app.book.current_page(), 3, "forward");
    // The Gaps queue: "Open p. N" opens the pane for that record; the
    // selection goes into the gap's text.
    h.app.show_knowledge = true;
    h.frames(2);
    h.click_text(&h.app.lang.tr("Gaps"));
    h.frames(3);
    h.click_text(&h.app.lang.tr("Include books without a PDF"));
    h.frames(3);
    let first = h.app.knowledge.first_gap().expect("a gap");
    h.app.pdfs.books.insert(first.source.book.clone(), Sourcebook { path: Some(path.clone()), offset: 1 - first.source.page });
    h.app.knowledge.pick_gap(0);
    h.frames(3);
    h.click_text(&h.app.lang.tr_fmt("Open p. {0}", &[&first.source.page]));
    wait(&mut h, 1);
    // (The window put away: the selection's bar is under it.)
    h.app.show_knowledge = false;
    h.frames(30);
    assert!(h.app.book.select(1, "Widgets are small things"));
    h.frames(2);
    h.click_text("Make an entry from selection");
    h.frames(4);
    assert!(h.app.knowledge.gap_text().contains("Widgets are small things"), "{:?} {:?}", h.app.knowledge.gap_text(), h.on_screen());
    h.app.show_knowledge = false;
}

/// A real book scrolled through (CHUMMER_REAL_BOOK=<pdf>; never in the
/// repo): each page rendered once, and the render times.
#[test]
fn book_pane_scrolls_a_real_book() {
    let Some(path) = std::env::var_os("CHUMMER_REAL_BOOK").map(PathBuf::from) else { return };
    if !crate::book_viewer::can_view() {
        return;
    }
    scratch();
    let mut h = Harness::new(ThemeKind::Dark);
    crate::book_viewer::request(crate::book_viewer::Show { path: path.clone(), book: "~real".into(), offset: 0, pdf_page: 40, query: None, find: None });
    let t = std::time::Instant::now();
    for p in 40..=50u32 {
        crate::book_viewer::request(crate::book_viewer::Show { path: path.clone(), book: "~real".into(), offset: 0, pdf_page: p, query: None, find: None });
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !h.app.book.ready(p) && std::time::Instant::now() < end {
            h.frame(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(h.app.book.ready(p), "page {p}");
    }
    let (n, ms) = h.app.book.render_stats();
    eprintln!("11 pages in view in {:.1} s; {n} renders, mean {ms:.0} ms; UI frame for a picture: {:.1} ms max", t.elapsed().as_secs_f64(), h.app.book.upload_max());
    assert!(n <= 11 * 3, "no page rendered over and over: {n}");
}

/// A record with no entry of its own shows its family's, labelled; the
/// Gaps queue lists records with no text and fills one by hand. The
/// texts are invented.
#[test]
fn knowledge_fallback_and_gaps() {
    use chummer_core::knowledge::{record_key, Entry};
    use chummer_core::sources::SourceRef;
    scratch();
    let medkit = Entry::item("gear.xml", "ae9c37df-6d82-44c1-aa21-6c87e45e2dc1", "Medkit", &SourceRef { book: "SR5".into(), page: 450 }, "MEDKIT\n\nAn invented box of bandages that hums.".into());
    crate::knowledge_ui::with_own(|s| s.add(&medkit).unwrap()).unwrap();
    for theme in [ThemeKind::Dark, ThemeKind::Light] {
        let tag = if theme == ThemeKind::Dark { "dark" } else { "light" };
        let mut h = Harness::new(theme);
        // The variant's book link shows the family's entry, labelled.
        let kind = chummer_core::data::BROWSABLE.iter().position(|b| b.1 == "gear.xml").unwrap();
        let doc = h.app.engine.store.doc("gear.xml").unwrap();
        let index = chummer_core::data::records(&doc, "gears", "gear").iter().position(|r| r.name() == "Medkit (Bullets & Bandages)").unwrap();
        go_special(&mut h, Section::DataBrowser);
        h.app.browser.show_record(&h.app.engine.store, kind, index);
        h.frames(3);
        h.click_text("BB p. 16");
        h.frames(2);
        assert!(h.find_where(|t| t.contains("bandages that hums")).is_some(), "the family's text: {:?}", h.on_screen());
        assert!(h.find_where(|t| t.contains("From the Medkit entry")).is_some(), "labelled: {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-knowledge-fallback"));
        }
        egui::Popup::close_all(&h.ctx);
        // The Gaps queue: pick the first, write it, it is filled.
        h.app.show_knowledge = true;
        h.frames(2);
        h.click_text(&h.app.lang.tr("Gaps"));
        h.frames(3);
        // (No PDF is linked here: the books without one are hidden at first.)
        assert!(h.find_text("Gaps (0)").is_some(), "{:?}", h.on_screen());
        h.click_text(&h.app.lang.tr("Include books without a PDF"));
        h.frames(3);
        assert!(h.find_where(|t| t.starts_with("Gaps (")).is_some(), "counted: {:?}", h.on_screen());
        let first = h.app.knowledge.first_gap().expect("a gap");
        h.app.knowledge.pick_gap(0);
        h.frames(2);
        h.click_text(&h.app.lang.tr("Type or paste the text from the book"));
        h.type_text("An invented text typed by hand.");
        h.key(Key::Enter, Modifiers::COMMAND);
        h.frames(3);
        let key = record_key(&first.file, &first.record);
        assert!(crate::knowledge_ui::get(&key).is_some_and(|f| f.view.text() == "An invented text typed by hand."), "filled");
        h.app.knowledge.pick_gap(0);
        h.frames(2);
        h.click_text(&h.app.lang.tr("Type or paste the text from the book"));
        h.type_text("Half typed");
        h.frames(2);
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-knowledge-gaps"));
        }
        crate::knowledge_ui::with_own(|s| s.delete(&key).unwrap()).unwrap();
        h.app.show_knowledge = false;
    }
}

/// Rule help: a roll's rule chip unfolds the rule (from the knowledge
/// base); with Learning on, "?" hints show rules and game terms in rule
/// texts are underlined; a house rule shows first, the book text folded.
/// The texts are invented.
#[test]
fn rule_chips_hints_and_house_rules() {
    use chummer_core::knowledge::concepts::concept;
    use chummer_core::knowledge::{Edit, Entry, Kind};
    scratch();
    let entry = |id: &str, text: &str| {
        let c = concept(id).unwrap();
        Entry::of_record(Kind::Rule, c.file, c.record, c.title, &c.source(), text.into())
    };
    let composure = entry("composure", "COMPOSURE\n\nAn invented calm: roll it against the limit, and a glitch means you blink first.");
    // (Another rule than other tests use: the knowledge base is shared.)
    let defense = entry("take_aim", "TAKE AIM\n\nAn invented stance: stand still and hope.");
    crate::knowledge_ui::with_own(|s| {
        s.add(&composure).unwrap();
        s.add(&entry("limits", "TESTS AND LIMITS\n\nAn invented cap on hits.")).unwrap();
        s.add(&defense).unwrap();
        s.set_edit(&defense.key, &Edit { title: "Take Aim".into(), tags: vec!["house rule".into()], text: "At our table: +2 dice per aim, invented.".into() }).unwrap();
    })
    .unwrap();
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        crate::rules_help::set_learning(false);
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.ws.chat_folded = Some(false);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        go_special(&mut h, Section::Play);
        h.frames(4);
        assert!(h.find_text("?").is_none(), "no hints with Learning off: {:?}", h.on_screen());
        h.click_text("Composure");
        h.frames(6);
        let chip = h.find_where(|t| t.contains("Composure") && t.contains(crate::workspace::icons::CARET_RIGHT)).unwrap_or_else(|| panic!("a folded chip: {:?}", h.on_screen()));
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-rule-chip-folded"));
        }
        h.click_at(chip.center());
        h.frames(3);
        assert!(h.find_where(|t| t.contains("you blink first")).is_some(), "unfolded: {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-rule-chip-unfolded"));
        }
        // Learning on: a "?" beside the wound modifier, its rule on hover;
        // the game terms of the rule text underlined.
        crate::rules_help::set_learning(true);
        h.frames(3);
        let q = h.find_text("?").unwrap_or_else(|| panic!("a hint: {:?}", h.on_screen()));
        h.frame(vec![Event::PointerMoved(q.center())]);
        h.frames(40);
        assert!(h.find_where(|t| t.contains("Import your PDFs")).is_some(), "the hint's rule (not in this base: its page): {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-rule-hint"));
        }
        assert!(h.find_text("limit").is_some(), "the term on its own (underlined): {:?}", h.on_screen());
        // A house rule first, the book text folded under it.
        h.frame(vec![Event::PointerMoved(Pos2::new(4.0, 500.0))]);
        crate::knowledge_ui::request(&h.ctx, crate::knowledge_ui::Request::Show(defense.key.clone()));
        h.frames(3);
        assert!(h.find_where(|t| t.contains("House rule")).is_some() && h.find_text("Book text").is_some(), "{:?}", h.on_screen());
        assert!(h.find_where(|t| t.contains("stand still")).is_none(), "the book text folded");
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-house-rule"));
        }
        h.app.show_knowledge = false;
        // The switch, in Settings › Appearance.
        h.app.open_settings(crate::settings_page::Part::Appearance);
        h.frames(4);
        assert!(h.find_text(&h.app.lang.tr("Learning")).is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-learning-switch"));
        }
    }
    crate::rules_help::set_learning(false);
}

/// "What can I do?" at the table: the drawer opens from Initiative, finds
/// an action, unfolds its rule and rolls it to the roll log. The rule
/// text is invented.
#[test]
fn turn_helper_at_the_table() {
    use chummer_core::knowledge::concepts::concept;
    use chummer_core::knowledge::{Entry, Kind};
    scratch();
    // (A rule no other test edits: the knowledge base is shared.)
    let c = concept("hit_the_dirt").unwrap();
    let aim = Entry::of_record(Kind::Rule, c.file, c.record, c.title, &c.source(), "HIT THE DIRT\n\nAn invented steady breath on the floor.".into());
    crate::knowledge_ui::with_own(|s| s.add(&aim).unwrap()).unwrap();
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = Vec2::new(1600.0, 1000.0);
        h.app.ws.chat_folded = Some(false);
        let i = h.open(&fixture("Munin_Career.chum5"));
        h.app.active = i;
        h.app.home = None;
        go_special(&mut h, Section::Play);
        h.frames(3);
        h.click_text(&h.app.lang.tr("What can I do?"));
        h.frames(10);
        assert!(h.find_where(|t| t == "Simple actions" || t == "SIMPLE ACTIONS").is_some(), "{:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-turn-helper"));
        }
        // Search, unfold the rule.
        h.click_text(&h.app.lang.tr("Search actions"));
        h.type_text("dirt");
        h.frames(3);
        h.click_text("Hit the Dirt");
        h.frames(3);
        assert!(h.find_where(|t| t.contains("steady breath")).is_some(), "the rule: {:?}", h.on_screen());
        if std::env::var_os("CHUMMER_SHOTS").is_some() {
            h.shot(&format!("{tag}-turn-helper-rule"));
        }
        // Roll one the app knows the pool of.
        let before = h.app.views[i].ws_roll_count();
        h.click_text("dirt");
        h.key(Key::End, Modifiers::NONE);
        for _ in 0..4 {
            h.key(Key::Backspace, Modifiers::NONE);
        }
        h.type_text("throw weapon");
        h.frames(3);
        let row = h.find_text("Throw Weapon (2)").unwrap_or_else(|| panic!("{:?}", h.on_screen()));
        let roll = h.texts.iter().filter(|(t, _)| t.starts_with("Roll ") && t[5..].chars().all(|c| c.is_ascii_digit())).map(|(_, r)| *r).min_by(|a, b| (a.center().y - row.center().y).abs().total_cmp(&(b.center().y - row.center().y).abs())).unwrap();
        h.click_at(roll.center());
        h.frames(4);
        assert_eq!(h.app.views[i].ws_roll_count(), before + 1, "rolled: {:?}", h.on_screen());
        assert!(h.app.views[i].ws_last_roll_label().is_some_and(|l| l.starts_with("Throw Weapon")));
    }
}

/// The knowledge base: the palette finds an entry by its text, the
/// Knowledge window shows it, a GM's edit shows its changes and can be
/// taken back, and the record's book link in the Master Index shows the
/// entry in a popup. The entry's text is invented.
#[test]
fn knowledge_base_palette_window_and_book_link() {
    use chummer_core::knowledge::{Edit, Entry};
    use chummer_core::sources::SourceRef;
    let mut h = Harness::new(ThemeKind::Dark);
    let entry = Entry::item("weapons.xml", "971c711b-db32-4339-9203-865ef38f350e", "Ares Predator V", &SourceRef { book: "SR5".into(), page: 426 }, "A sturdy invented pistol that hums a tune when drawn.".into());
    let key = entry.key.clone();
    crate::knowledge_ui::with_own(|s| s.add(&entry).unwrap()).unwrap();

    // Ctrl+K finds it by words of its text and shows it.
    h.palette_pick("hums tune");
    h.frames(3);
    assert!(h.app.show_knowledge, "the palette opened the Knowledge window");
    assert!(h.find_where(|t| t.contains("invented pistol that hums")).is_some(), "{:?}", h.on_screen());
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("knowledge-window");
    }

    // A GM's edit: the window shows it, "Show changes" marks it, Revert
    // takes it back.
    crate::knowledge_ui::with_own(|s| s.set_edit(&key, &Edit { title: "Ares Predator V".into(), tags: vec!["house rule".into()], text: "A sturdy invented pistol that sings a tune when drawn.".into() }).unwrap()).unwrap();
    h.frames(2);
    assert!(h.find_where(|t| t.contains("pistol that sings")).is_some(), "{:?}", h.on_screen());
    h.click_text(&h.app.lang.tr("Show changes"));
    h.frames(2);
    assert!(h.find_where(|t| t.contains("hums") && t.contains("sings")).is_some(), "both words in the changes: {:?}", h.on_screen());
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("knowledge-changes");
    }
    h.click_text(&h.app.lang.tr("Revert to the original"));
    h.frames(1);
    h.click_text(&h.app.lang.tr("Revert"));
    h.frames(2);
    assert!(crate::knowledge_ui::get(&key).is_some_and(|f| f.view.edit.is_none()), "reverted");
    h.app.show_knowledge = false;
    h.frames(1);

    // The record's book link in the Master Index shows the entry.
    let kind = chummer_core::data::BROWSABLE.iter().position(|b| b.1 == "weapons.xml" && b.3 == "weapon").unwrap();
    let doc = h.app.engine.store.doc("weapons.xml").unwrap();
    let index = chummer_core::data::records(&doc, "weapons", "weapon").iter().position(|r| r.name() == "Ares Predator V").unwrap();
    go_special(&mut h, Section::DataBrowser);
    h.app.browser.show_record(&h.app.engine.store, kind, index);
    h.frames(3);
    assert!(h.find_where(|t| t.contains("invented pistol")).is_none(), "not shown before the click");
    h.click_text("SR5 p. 426");
    h.frames(2);
    assert!(h.find_where(|t| t.contains("invented pistol that hums")).is_some(), "the popup shows the entry: {:?}", h.on_screen());
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("knowledge-popup");
    }
    egui::Popup::close_all(&h.ctx);

    // The GM writes a rule entry; the palette finds it.
    h.palette_pick(&h.app.lang.tr("New rule entry…"));
    h.frames(2);
    h.click_text(&h.app.lang.tr("Name of the rule or item"));
    h.type_text("Sparkle Checks");
    h.click_text(&h.app.lang.tr("The text"));
    h.type_text("Roll two invented dice per sparkle.");
    h.frames(1);
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("knowledge-editor");
    }
    h.click_text(&h.app.lang.tr("Save"));
    h.frames(2);
    let hits = crate::knowledge_ui::search("sparkle", 5);
    assert_eq!(hits.len(), 1, "saved and found");
    assert_eq!(hits[0].0.title, "Sparkle Checks");
    assert!(h.find_where(|t| t.contains("invented dice per sparkle")).is_some(), "the new entry is shown: {:?}", h.on_screen());
}

/// Online: the GM's knowledge base reaches a player of the campaign (the
/// pack, then a change as an operation), read-only on their side. The
/// text is invented.
#[test]
fn gm_knowledge_base_reaches_an_online_player() {
    use chummer_core::knowledge::{rule_key, Edit, Entry, Kind};
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let mut h = Harness::new(ThemeKind::Dark);
    let (_file, _server) = online_campaign(&mut h);
    let key = rule_key("synced-test-rule");
    let rule = Entry { key: key.clone(), kind: Kind::Rule, file: String::new(), record: String::new(), title: "Glimmer Rolls".into(), tags: vec![], book: String::new(), page: 0, original: None };
    crate::knowledge_ui::with_own(|s| s.write(rule, &Edit { title: "Glimmer Rolls".into(), tags: vec![], text: "Roll an invented glimmer die.".into() }).unwrap()).unwrap();
    let gm = gm_session(&h);
    let campaign = gm.link().campaign.to_string();
    // Nothing goes before the GM shares the base with the campaign. (The
    // server's knowledge state arrives first: under load, after a while.)
    frames_until(&mut h, "the knowledge state", |_| gm.try_replica().is_some_and(|r| r.knowledge().is_some()));
    h.frames(20);
    assert!(gm.try_replica().is_some_and(|r| r.knowledge().is_some_and(|k| k.pack.is_none())), "not shared yet");
    crate::knowledge_ui::set_shared(&campaign, true);
    frames_until(&mut h, "the pack on the server", |_| gm.try_replica().is_some_and(|r| r.knowledge().is_some_and(|k| k.pack.is_some())));

    // A player joins and gets it.
    let rt = h.app.online.handle();
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let anna = {
        let _g = rt.enter();
        chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
    let mut hp = Harness::new(ThemeKind::Dark);
    hp.app.online.joined.push(crate::online::JoinedCampaign { key: campaign.clone(), session: anna.clone(), gm: false });
    frames_until(&mut hp, "Anna's copy of the knowledge base", |_| crate::knowledge_ui::campaign_text(&campaign, &key).as_deref() == Some("Roll an invented glimmer die."));

    // The GM changes it: the change goes as an operation and reaches Anna.
    let edit = Edit { title: "Glimmer Rolls".into(), tags: vec![], text: "Roll two invented glimmer dice.".into() };
    crate::knowledge_ui::with_own(|s| s.set_edit(&key, &edit).unwrap()).unwrap();
    crate::knowledge_ui::record_for_test(chummer_core::knowledge::pack::Op::Edit { key: key.clone(), edit });
    frames_until(&mut h, "the change on the server", |_| gm.try_replica().is_some_and(|r| r.knowledge().is_some_and(|k| !k.ops.is_empty())));
    frames_until(&mut hp, "Anna's copy of the change", |_| crate::knowledge_ui::campaign_text(&campaign, &key).as_deref() == Some("Roll two invented glimmer dice."));

    // The GM stops sharing: the server's copy goes, and so does Anna's.
    crate::knowledge_ui::set_shared(&campaign, false);
    frames_until(&mut h, "the server's copy cleared", |_| gm.try_replica().is_some_and(|r| r.knowledge().is_some_and(|k| k.pack.is_none())));
    frames_until(&mut hp, "Anna's copy gone", |_| crate::knowledge_ui::campaign_text(&campaign, &key).is_none());
}

/// A middle click on a document tab closes it, as its × does (a change
/// is written first).
#[test]
fn middle_click_closes_a_tab() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let a = h.open(&fixture("Munin.chum5"));
    let _b = h.open(&fixture("Serpent.chum5"));
    h.app.active = a;
    h.app.home = None;
    h.frames(3);
    // Changed: written, then closed.
    h.app.views[a].doc_mut().set(chummer_core::command::Command::SetField { key: "age".into(), value: "31".into() });
    let path = h.app.views[a].path().unwrap();
    h.frames(2);
    let tab = h.texts.iter().find(|(t, r)| t.starts_with("Munin") && r.top() < 40.0).map(|(_, r)| *r).unwrap_or_else(|| panic!("Munin's tab: {:?}", h.on_screen()));
    h.middle_click_at(tab.center());
    h.frames(2);
    assert_eq!(h.app.views.len(), 1, "closed");
    assert!(h.app.pending.is_none());
    assert_eq!(chummer_core::chumrs::load_any(&path).unwrap().0.field("age"), "31", "its change written");
    assert_eq!(h.app.views[0].ch().display_name(), "Serpent");
}

/// An item's ⋯ menu has "Pin to board…": it asks which board (here: no
/// GM campaign is open, so it says how).
#[test]
fn item_menu_pins_to_a_board() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = TALL;
    let i = h.open(&fixture("Munin.chum5"));
    h.app.views[i].ws_go(Section::Gear(0));
    h.frames(3);
    let row = inventory_row(&h, "Trode Patch");
    let tail = h.find_text(&h.app.lang.tr("purchase value")).expect("the inventory's footer");
    h.click_at(Pos2::new(tail.right() - 11.0, row.center().y));
    h.frames(1);
    h.click_where("Pin to board…", |t| t.contains("Pin to board…"));
    h.frames(3);
    let card = crate::gm_screen::boards::pending_pin(&h.ctx).expect("a card waits for its board");
    assert_eq!(card.title, "Trode Patch");
    assert!(card.link.starts_with("item:"));
    assert!(h.find_where(|t| t.contains("Open your campaign")).is_some(), "{:?}", h.on_screen());
}

/// The Dice Roller is the chat in roll-log mode: `/r 6` rolls there,
/// and its dice button starts a command; both themes.
#[test]
fn dice_roller_is_a_roll_log() {
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        h.app.show_dice = true;
        h.frames(3);
        h.click_where("the composer", |t| t == "Message, or / for commands");
        h.type_text("/r 6 Perception");
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(3);
        assert_eq!(h.app.dice.history().len(), 1, "rolled: {:?}", h.on_screen());
        assert!(h.find_text("Perception").is_some(), "its card: {:?}", h.on_screen());
        let dice = h.texts.iter().filter(|(t, _)| t == crate::workspace::icons::DICE_FIVE).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).expect("the dice button");
        h.click_at(dice.center());
        h.frames(2);
        h.type_text("6 +2");
        h.frames(2);
        assert!(h.find_text("8 dice").is_some(), "the blocks say it: {:?}", h.on_screen());
        h.key(Key::Enter, Modifiers::NONE);
        h.frames(3);
        assert_eq!(h.app.dice.history().len(), 2);
        h.shot(&format!("{tag}-dice-roller-chat"));
    }
}

/// A player's own initiative roll (`/init`, their Initiative card)
/// reaches the GM's encounter: their character's combatant takes it.
#[test]
fn a_players_initiative_reaches_the_gm_tracker() {
    use chummer_core::dice::RollRecord;
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let pc = h.app.gm.as_ref().unwrap().campaign.members[0].id;
    let c = crate::gm_screen::online::character_id(pc);
    let rt = h.app.online.handle();
    let gm = gm_session(&h);
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let anna = {
        let _g = rt.enter();
        chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    assert_eq!(rt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
    frames_until(&mut h, "Anna's character", |_| anna.try_replica().is_some_and(|r| r.character(&c).is_some()));
    {
        let App { gm, views, .. } = &mut h.app;
        gm.as_mut().unwrap().add_group_to_encounter(&chummer_core::campaign::RosterGroup::Players, views);
    }
    h.frames(2);
    // Her roll: base 9, dice 4 and 5.
    let roll = RollRecord { at: chummer_core::campaign::now_ms(), label: "Initiative".into(), pool: 2, initiative: Some(9), dice: vec![4, 5], ..Default::default() };
    anna.roll_as(Some(c.clone()), None, roll, false, None);
    let score = |h: &Harness| {
        let gm = h.app.gm.as_ref().unwrap();
        gm.campaign.encounters.iter().flat_map(|e| e.combatants.iter()).find(|x| x.member == Some(pc)).map(|x| x.score)
    };
    frames_until(&mut h, "her score in the tracker", |h| score(h) == Some(18));
    assert!(h.app.close_campaign(true));
    h.frames(1);
}

/// An item card's "Open the source": its character's tab, on the item's
/// page, the item selected.
#[test]
fn item_card_opens_its_item() {
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let i = h.open(&fixture("Munin.chum5"));
    let guid = h.app.views[i].ch().items("gears", "gear").into_iter().find(|g| g.get("name") == "Trode Patch").expect("the patch").get("guid");
    h.app.home = Some(Home::Roster);
    h.app.ws_select(crate::workspace::DocKey::Home);
    h.frames(2);
    crate::gm_screen::boards::request_open_item(&h.ctx, &guid);
    h.frames(3);
    assert!(h.app.home.is_none() && h.app.active == i, "its character in front");
    assert_eq!(h.app.views[i].item_editor_guid().as_deref(), Some(guid.as_str()), "the item selected");
}

/// Local characters are written as they change (no Save): in place after
/// a pause, the chip saying so; a file changed elsewhere is never written
/// over (a conflict copy, named in the chip); "Restore to when it was
/// opened" is one change Undo takes back; a new character gets its file
/// in the library. Both themes.
#[test]
fn autosave_in_place_conflicts_and_restore() {
    use chummer_core::command::Command;
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        let path = h.app.views[i].path().unwrap();
        let alias0 = h.app.views[i].ch().field("alias");
        h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Ghost".into() }).unwrap();
        h.frames(2);
        assert!(h.app.views[i].ch().dirty, "not yet: it waits for a pause");
        h.frames(40);
        assert!(!h.app.views[i].ch().dirty, "written: {:?}", h.app.status);
        assert_eq!(chummer_core::chumrs::load_any(&path).unwrap().0.field("alias"), "Ghost");
        assert!(h.find_text("Saved").is_some(), "the chip: {:?}", h.on_screen());
        if shots {
            h.shot(&format!("{tag}-autosave-saved"));
        }
        // Another app writes the file; the next change goes to a copy.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut other = chummer_core::chumrs::load_any(&path).unwrap().0;
        other.set_field("alias", "Changed by another install of the app");
        chummer_core::chumrs::write(&path, &other, &Default::default()).unwrap();
        h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Ghost 2".into() }).unwrap();
        h.frames(45);
        assert_eq!(chummer_core::chumrs::load_any(&path).unwrap().0.field("alias"), "Changed by another install of the app", "not written over");
        let now = h.app.views[i].path().unwrap();
        assert!(now.file_name().unwrap().to_string_lossy().contains("(conflict "), "went on in a copy: {}", now.display());
        assert_eq!(chummer_core::chumrs::load_any(&now).unwrap().0.field("alias"), "Ghost 2");
        assert!(h.find_where(|t| t.ends_with("Changed elsewhere")).is_some(), "the chip: {:?}", h.on_screen());
        if shots {
            h.shot(&format!("{tag}-autosave-conflict"));
        }
        // Its popover: what happened; the other version opens in a tab of
        // its own; Dismiss clears the warning.
        h.click_where("the chip", |t| t.ends_with("Changed elsewhere"));
        h.frames(2);
        assert!(h.find_where(|t| t.contains("was changed by another app")).is_some(), "{:?}", h.on_screen());
        if shots {
            h.shot(&format!("{tag}-autosave-conflict-popover"));
        }
        let tabs = h.app.views.len();
        h.click_where("Open the copy on disk", |t| t.ends_with("Open the copy on disk"));
        h.wait_loaded(tabs + 1);
        assert_eq!(h.app.views.len(), tabs + 1, "a tab of its own");
        assert!(h.app.views.iter().any(|v| v.path().as_deref() == Some(path.as_path())), "the other version in its own tab");
        h.app.active = i;
        h.frames(2);
        h.click_where("the chip", |t| t.ends_with("Changed elsewhere"));
        h.frames(2);
        h.click_where("Dismiss", |t| t.ends_with("Dismiss"));
        h.frames(2);
        assert!(h.find_where(|t| t.ends_with("Changed elsewhere")).is_none(), "dismissed");
        // It stays so: the next change goes on in the copy.
        h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Ghost 3".into() }).unwrap();
        h.frames(45);
        assert_eq!(h.app.views[i].path().unwrap(), now);
        assert_eq!(chummer_core::chumrs::load_any(&now).unwrap().0.field("alias"), "Ghost 3");
        assert!(h.find_where(|t| t.ends_with("Changed elsewhere")).is_none(), "no new warning: {:?}", h.on_screen());
        // Couldn't save: the reason and Retry in its popover.
        let id = h.app.views[i].ws_id();
        h.app.autosave.get_mut(&id).unwrap().state = crate::autosave::State::Failed("the disk is full".into());
        h.frames(2);
        h.click_where("the chip", |t| t.ends_with("Couldn't save"));
        h.frames(2);
        assert!(h.find_where(|t| t.contains("the disk is full")).is_some(), "{:?}", h.on_screen());
        if shots {
            h.shot(&format!("{tag}-autosave-failed-popover"));
        }
        h.click_where("Retry", |t| t.ends_with("Retry"));
        h.frames(45);
        assert!(h.find_text("Saved").is_some(), "retried: {:?}", h.on_screen());
        // Back to when it was opened: one change; Undo takes it back.
        let engine = h.app.engine.clone();
        assert!(h.app.views[i].ws_restore_opened(&engine));
        assert_eq!(h.app.views[i].ch().field("alias"), alias0);
        h.app.views[i].doc_mut().undo();
        assert_eq!(h.app.views[i].ch().field("alias"), "Ghost 3", "Undo takes the restore back");
        h.app.views[i].ws_restore_opened(&engine);
        h.frames(3);
        if shots {
            h.shot(&format!("{tag}-autosave-restored"));
        }
        h.close_all();
    }
    // A new character (no file): its file in the library at once.
    let mut h = Harness::new(ThemeKind::Dark);
    let mut ch = chummer_core::character::Character::load(&fixture("Soma.chum5")).unwrap();
    ch.file = None;
    ch.set_field("name", "Library Test Soma");
    let v = crate::view::CharacterView::new(ch, &h.app.engine);
    h.app.views.push(v);
    h.frames(3);
    let lib = chummer_core::paths::library_dir().unwrap();
    let p = h.app.views[0].path().expect("a file now");
    assert!(p.starts_with(&lib) && p.is_file(), "{} in {}", p.display(), lib.display());
    let _ = std::fs::remove_file(&p);
}

/// Versions: each change of this session has Back to this (a change of
/// its own, Undo takes it back), and so has when it was opened; both
/// themes.
#[test]
fn versions_back_to_this() {
    use chummer_core::command::Command;
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        h.size = WIDE;
        let i = h.open(&fixture("Munin.chum5"));
        h.app.active = i;
        h.app.home = None;
        for (k, v) in [("alias", "One"), ("age", "31"), ("height", "190")] {
            h.app.views[i].doc_mut().apply(Command::SetField { key: k.into(), value: v.into() }).unwrap();
        }
        let id = h.app.views[i].ws_id();
        h.app.ws_go(crate::workspace::DocKey::Character(id), Section::History);
        h.frames(3);
        assert!(h.find_text("Versions").is_some(), "{:?}", h.on_screen());
        h.shot(&format!("{tag}-versions"));
        // The first change's row: back to just after it.
        let first = h.texts.iter().filter(|(t, _)| t.contains("One")).map(|(_, r)| *r).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or_else(|| panic!("the first change: {:?}", h.on_screen()));
        let button = h.texts.iter().filter(|(t, r)| t == "Back to this" && (r.center().y - first.center().y).abs() < 8.0).map(|(_, r)| *r).next().unwrap_or_else(|| panic!("its Back to this: {:?}", h.on_screen()));
        h.click_at(button.center());
        h.frames(2);
        let ch = h.app.views[i].ch();
        assert_eq!((ch.field("alias").as_str(), ch.field("age") == "31"), ("One", false));
        h.app.views[i].doc_mut().undo();
        assert_eq!(h.app.views[i].ch().field("height"), "190", "Undo takes it back");
        h.close_all();
    }
}

/// A local campaign file opened for the first time is imported to the
/// server in this app: its document (notes, the roll log), every member's
/// character, its boards and rules; a member whose file does not load is
/// named. The file is left as it was. A change made from an older
/// document (another device of the GM's wrote meanwhile) is made again on
/// the newer one; the campaign opens again from the server.
#[test]
fn a_campaign_file_is_imported_to_the_server_in_the_app() {
    use chummer_core::campaign::{scene, Campaign, LoggedRoll, Member, MemberCharacter, MemberKind};
    let mut h = Harness::new(ThemeKind::Dark);
    // (A file of its own: another test's save on this thread may still
    // be writing the usual one.)
    let path = scratch().join(format!("import-{}.chummercampaign", std::process::id()));
    std::fs::copy(campaign_file(), &path).unwrap();
    let mut c = Campaign::load(&path).unwrap();
    c.add(Member { name: "Lost Ganger".into(), kind: MemberKind::Npc, character: MemberCharacter::Linked { path: scratch().join("nowhere.chum5") }, ..Default::default() });
    let board = scene::Scene::new("Safehouse", scene::SceneKind::Board);
    let board_id = board.id;
    c.scenes.push(board);
    c.rolls.push(LoggedRoll { who: "GM".into(), roll: chummer_core::dice::RollRecord { label: "Perception".into(), dice: vec![5, 6], pool: 2, ..Default::default() }, ..Default::default() });
    c.gm_notes = "The Johnson lies.".into();
    let standard = h.app.engine.settings().find(chummer_core::settings::STANDARD_ID).unwrap().key();
    c.default_settings = standard.clone();
    c.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    h.app.open_campaign(&path);
    let id: chummer_net::invite::CampaignId = c.id.to_string().parse().unwrap();
    let doc = |h: &Harness| h.app.online.running_host().and_then(|x| x.server().campaign(&id)).map(|hub| {
        let a = hub.authority();
        let (v, d) = a.campaign_doc();
        (v, d.to_vec(), a.characters().count(), a.rules().map(|r| r.preset.clone()), hub.scenes().scenes().map(|s| s.id).collect::<Vec<_>>())
    });
    frames_until(&mut h, "everything on the server", |h| doc(h).is_some_and(|(v, _, n, rules, scenes)| v >= 1 && n == 3 && rules.is_some() && scenes.contains(&board_id)));
    let (_, bytes, ..) = doc(&h).unwrap();
    let mut on_server = Campaign::default();
    crate::gm_screen::campaign_doc::apply(&mut on_server, &bytes).unwrap();
    assert_eq!(on_server.gm_notes, "The Johnson lies.");
    assert_eq!(on_server.rolls.len(), 1, "the roll log");
    assert_eq!(on_server.members.len(), 4);
    assert_eq!(doc(&h).unwrap().3.as_deref(), Some(standard.as_str()), "the rules");
    assert_eq!(h.app.gm.as_ref().unwrap().left_out(), ["Lost Ganger"], "the member left out is named");
    assert!(h.app.gm.as_ref().unwrap().doc_mode());
    let imported = std::fs::read_to_string(chummer_core::paths::state_root().unwrap().join("campaigns.json")).unwrap();
    assert!(imported.contains(&c.id.to_string()), "{imported}");

    // Another device of the GM's renames the campaign; this one changes
    // the notes from the older document: made again on the newer one.
    let (v, bytes, ..) = doc(&h).unwrap();
    let mut theirs = on_server.clone();
    theirs.name = "Renamed elsewhere".into();
    {
        let hub = h.app.online.running_host().unwrap().server().campaign(&id).unwrap();
        hub.authority().put_campaign_doc(v, crate::gm_screen::campaign_doc::encode(&theirs)).unwrap();
        let _ = bytes;
    }
    let gm = h.app.gm.as_mut().unwrap();
    gm.campaign.gm_notes = "The Johnson lies. Twice.".into();
    gm.changed = true;
    frames_until(&mut h, "the change made again", |h| doc(h).is_some_and(|(v2, d, ..)| {
        let mut c = Campaign::default();
        v2 > v + 1 && crate::gm_screen::campaign_doc::apply(&mut c, &d).is_ok() && c.gm_notes.ends_with("Twice.") && c.name == "Renamed elsewhere"
    }));
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.name, "Renamed elsewhere", "taken here too");
    assert!(h.app.gm.as_ref().unwrap().doc_error().is_none());
    assert_eq!(std::fs::read(&path).unwrap(), before, "the file is left as it was");

    // Closed and opened again: from the server, not the file.
    assert!(h.app.close_campaign(false), "nothing to ask: it is on the server");
    h.app.open_campaign(&path);
    frames_until(&mut h, "the campaign from the server", |h| h.app.gm.as_ref().is_some_and(|g| g.campaign.gm_notes.ends_with("Twice.")));
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.name, "Renamed elsewhere");
    assert_eq!(doc(&h).unwrap().2, 3, "nothing uploaded twice");
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

/// Put online moves a campaign from the server in this app to another
/// one: refused there (it has it already), nothing changes here; taken,
/// everything is there (its document, its characters with their
/// history), the copy here goes, and editing goes on there.
#[test]
fn a_local_campaign_put_online_moves_everything() {
    use chummer_core::command::Command;
    let mut h = Harness::new(ThemeKind::Dark);
    let (url, server) = test_server(&mut h);
    let file = campaign_file();
    h.app.open_campaign(&file);
    // Not while it is still coming in.
    {
        let App { gm, online, engine, views, .. } = &mut h.app;
        let r = gm.as_mut().unwrap().put_online(online, engine, views, url.clone());
        assert!(r.as_ref().is_err_and(|e| e.contains("still coming in")), "{r:?}");
    }
    frames_until(&mut h, "on the server in the app", |h| h.app.gm.as_ref().unwrap().doc_mode());
    let id: chummer_net::invite::CampaignId = h.app.gm.as_ref().unwrap().campaign.id.to_string().parse().unwrap();
    let here = |h: &Harness| h.app.online.running_host().unwrap().server().campaign(&id).is_some();
    frames_until(&mut h, "its characters here", |h| h.app.online.running_host().unwrap().server().campaign(&id).is_some_and(|c| c.authority().characters().count() == 3));
    // A member's change here first (it has a history to move).
    let m = h.app.gm.as_ref().unwrap().campaign.members[0].id;
    let cid = crate::gm_screen::online::character_id(m);
    member_online(&mut h, m).apply(Command::SetField { key: "alias".into(), value: "Before".into() }).unwrap();
    frames_until(&mut h, "the change here", |h| h.app.online.running_host().unwrap().server().campaign(&id).and_then(|c| c.authority().character(&cid).map(|c| c.field("alias"))).as_deref() == Some("Before"));
    // Refused there: nothing changes here.
    server.create_campaign(id, "In the way").unwrap();
    put_online(&mut h, url.clone());
    frames_until(&mut h, "the refusal", |h| h.app.status.as_ref().is_some_and(|(s, e)| *e && s.contains("has this campaign already")));
    assert!(here(&h) && h.app.gm.as_ref().unwrap().hosted.is_some(), "still here");
    server.delete_campaign(&id).unwrap();
    // Taken.
    put_online(&mut h, url);
    frames_until(&mut h, "moved", |h| h.app.gm.as_ref().unwrap().campaign.server.is_some() && h.app.gm.as_ref().unwrap().doc_mode());
    assert!(!here(&h), "the copy here went");
    {
        let hub = server.campaign(&id).expect("there");
        let a = hub.authority();
        assert_eq!(a.characters().count(), 3);
        assert!(a.campaign_doc().0 >= 1, "the document");
        assert_eq!(a.character(&cid).map(|c| c.field("alias")).as_deref(), Some("Before"));
        drop(a);
        assert!(!hub.history().entries(&cid).is_empty(), "its history");
    }
    let record = crate::gm_screen::campaign_doc::record(&id.to_string()).expect("noted");
    assert!(record.server.is_some(), "where it runs now");
    // Editing goes on there.
    frames_until(&mut h, "backed by the new server", |h| {
        let key = h.app.gm.as_ref().unwrap().campaign.server.as_ref().unwrap().campaign.clone();
        h.app.online.joined.iter().any(|c| c.gm && c.key == key && c.session.try_replica().is_some_and(|r| r.character(&cid).is_some()))
    });
    member_online(&mut h, m).apply(Command::SetField { key: "alias".into(), value: "Moved".into() }).unwrap();
    frames_until(&mut h, "the edit on the new server", |_| server.campaign(&id).and_then(|hub| hub.authority().character(&cid).map(|c| c.field("alias"))).as_deref() == Some("Moved"));
    // Opened again: there.
    assert!(h.app.close_campaign(false));
    h.app.open_campaign(&file);
    frames_until(&mut h, "opened there", |h| h.app.gm.as_ref().is_some_and(|g| g.campaign.server.is_some() && g.doc_mode()));
}

/// Export the campaign and open the backup on another computer (a new
/// server in the app): everything comes back, as it was.
#[test]
fn a_campaign_backup_round_trip() {
    use chummer_core::campaign::{scene, Campaign, LoggedRoll};
    let mut h = Harness::new(ThemeKind::Dark);
    let path = scratch().join(format!("backup-{}.chummercampaign", std::process::id()));
    std::fs::copy(campaign_file(), &path).unwrap();
    let mut c = Campaign::load(&path).unwrap();
    c.scenes.push(scene::Scene::new("Safehouse", scene::SceneKind::Board));
    c.rolls.push(LoggedRoll { who: "GM".into(), roll: chummer_core::dice::RollRecord { label: "Perception".into(), dice: vec![5, 6], pool: 2, ..Default::default() }, ..Default::default() });
    c.gm_notes = "Kept in the backup.".into();
    c.save(&path).unwrap();
    h.app.open_campaign(&path);
    let id: chummer_net::invite::CampaignId = c.id.to_string().parse().unwrap();
    let hub_of = |h: &Harness| h.app.online.running_host().and_then(|x| x.server().campaign(&id));
    frames_until(&mut h, "everything on the server", |h| hub_of(h).is_some_and(|hub| hub.authority().campaign_doc().0 >= 1 && hub.authority().characters().count() == 3 && hub.scenes().scenes().count() == 1));
    let gm = gm_session(&h);
    gm.post(None, false, chummer_sync::msg::ChatBody::Text("in the backup".into()));
    frames_until(&mut h, "the line on the server", |h| hub_of(h).is_some_and(|hub| {
        let a = hub.authority();
        a.chat_for(&a.gm()).iter().any(|l| l.body == chummer_sync::msg::ChatBody::Text("in the backup".into()))
    }));
    // What it is now.
    let look = |hub: &chummer_sync::hub::CampaignHub| {
        let a = hub.authority();
        let chars: Vec<(String, chummer_sync::msg::Hash, usize)> = a.characters().map(|cid| (cid.to_string(), chummer_core::command::state_hash(a.character(cid).unwrap()), hub.history().entries(cid).len())).collect();
        let chat: Vec<String> = a.chat_for(&a.gm()).iter().map(|l| format!("{:?}", l.body)).collect();
        let rules: Vec<String> = a.rulesets().map(|r| r.key.clone()).collect();
        let scenes: Vec<String> = hub.scenes().scenes().map(|s| s.id.to_string()).collect();
        (a.campaign_doc().1.to_vec(), chars, chat, rules, scenes)
    };
    let before = look(&hub_of(&h).unwrap());
    let files = h.app.online.running_host().unwrap().server().export_campaign(&id).unwrap();
    let backup = scratch().join(format!("backup-{}.{}", std::process::id(), crate::app_io::BACKUP_EXTENSION));
    let b = chummer_sync::archive::Backup { campaign: id.to_string(), name: c.name.clone(), made: 0, files };
    std::fs::write(&backup, b.to_bytes()).unwrap();
    assert!(h.app.close_campaign(false));
    // Here, where it is already: asked. A copy beside it (the default).
    h.app.open_campaign(&backup);
    h.frames(2);
    assert!(h.app.gm.is_none() && h.find_text("Restore as a copy").is_some(), "{:?}", h.on_screen());
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h.shot("dark-restore-ask");
    }
    h.click_text("Restore as a copy");
    frames_until(&mut h, "the copy", |h| h.app.gm.as_ref().is_some_and(|g| g.doc_mode() && g.campaign.name.contains("(restored ")));
    let copy = h.app.gm.as_ref().unwrap().campaign.id;
    assert_ne!(copy, c.id);
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.gm_notes, "Kept in the backup.");
    let copy_id: chummer_net::invite::CampaignId = copy.to_string().parse().unwrap();
    assert!(hub_of(&h).is_some() && h.app.online.running_host().unwrap().server().campaign(&copy_id).is_some(), "both");
    assert!(h.app.close_campaign(false));
    // In its place (asked twice): the campaign as it was in the backup.
    h.app.open_campaign(&path);
    frames_until(&mut h, "the campaign", |h| h.app.gm.as_ref().is_some_and(|g| g.doc_mode()));
    let m = h.app.gm.as_ref().unwrap().campaign.members[0].id;
    let cid = crate::gm_screen::online::character_id(m);
    let alias0 = hub_of(&h).unwrap().authority().character(&cid).unwrap().field("alias");
    member_online(&mut h, m).apply(chummer_core::command::Command::SetField { key: "alias".into(), value: "After the backup".into() }).unwrap();
    frames_until(&mut h, "the member's change on the server", |h| hub_of(h).is_some_and(|hub| hub.authority().character(&cid).map(|c| c.field("alias")).as_deref() == Some("After the backup")));
    let g = h.app.gm.as_mut().unwrap();
    g.campaign.gm_notes = "Changed after the backup.".into();
    g.changed = true;
    frames_until(&mut h, "the change on the server", |h| hub_of(h).is_some_and(|hub| {
        let mut x = Campaign::default();
        crate::gm_screen::campaign_doc::apply(&mut x, hub.authority().campaign_doc().1).is_ok() && x.gm_notes == "Changed after the backup."
    }));
    h.app.open_campaign(&backup);
    h.frames(2);
    h.click_text("Replace…");
    h.frames(2);
    h.click_text("Replace it: click again");
    frames_until(&mut h, "the campaign replaced", |h| h.app.gm.as_ref().is_some_and(|g| g.doc_mode() && g.campaign.id == c.id && g.campaign.gm_notes == "Kept in the backup."));
    // Its characters as in the backup; nothing of the GM's copy sent again.
    member_online(&mut h, m);
    h.frames(60);
    assert_eq!(hub_of(&h).unwrap().authority().character(&cid).unwrap().field("alias"), alias0);
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.gm_notes, "Kept in the backup.");
    assert!(h.app.close_campaign(false));
    // Another computer: a new server in the app.
    let mut h2 = Harness::new(ThemeKind::Dark);
    h2.app.open_campaign(&backup);
    frames_until(&mut h2, "the campaign back", |h| h.app.gm.as_ref().is_some_and(|g| g.doc_mode() && g.campaign.gm_notes == "Kept in the backup."));
    let after = look(&h2.app.online.running_host().unwrap().server().campaign(&id).unwrap());
    assert_eq!(after, before, "everything as it was");
    let g = h2.app.gm.as_ref().unwrap();
    assert_eq!((g.campaign.members.len(), g.rolls().len()), (3, 1));
}

/// A local character moved into the GM's campaign (its ⋯ menu, then the
/// campaign in the dialog): the server keeps it, its tab closes and its
/// file goes, read-only, to the archive folder beside it. A local copy of
/// a campaign's character is a new file in the library, in a tab of its
/// own; the campaign's character tab says Synced.
#[test]
fn move_to_campaign_and_make_a_local_copy() {
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    h.app.open_campaign(&campaign_file());
    frames_until(&mut h, "the campaign on the server in the app", |h| h.app.gm.as_ref().unwrap().doc_mode());
    let i = h.open(&fixture("Munin.chum5"));
    h.app.active = i;
    h.app.home = None;
    h.frames(3);
    let path = h.app.views[i].path().unwrap();
    let name = h.app.views[i].ch().display_name();
    // The ⋯ menu: Move to campaign… (no Make a local copy for a local one).
    h.click_where("the ⋯ menu", |t| t == crate::workspace::icons::DOTS_THREE_VERTICAL);
    h.frames(2);
    assert!(h.find_where(|t| t.ends_with("Make a local copy")).is_none(), "{:?}", h.on_screen());
    h.click_where("Move to campaign…", |t| t.ends_with("Move to campaign…"));
    h.frames(2);
    if shots {
        h.shot("dark-move-to-campaign");
    }
    h.click_where("the campaign", |t| t.ends_with("UI test (your campaign)"));
    h.frames(3);
    assert!(h.app.views.iter().all(|v| v.path().as_deref() != Some(path.as_path())), "its local tab closed");
    assert!(!path.exists(), "the file moved");
    let archived = path.parent().unwrap().join("archive").join(path.file_name().unwrap());
    assert!(archived.is_file() && std::fs::metadata(&archived).unwrap().permissions().readonly(), "{}", archived.display());
    // The archived copy opens, but is never written over.
    let before = std::fs::read(&archived).unwrap();
    h.app.open(&archived);
    h.wait_loaded(1);
    let a = h.app.views.iter().position(|v| v.path().as_deref() == Some(archived.as_path())).expect("the archived copy open");
    h.app.views[a].doc_mut().apply(chummer_core::command::Command::SetField { key: "alias".into(), value: "Changed".into() }).unwrap();
    h.app.active = a;
    h.frames(45);
    assert_eq!(std::fs::read(&archived).unwrap(), before, "not written over");
    assert!(h.find_where(|t| t.ends_with("Couldn't save")).is_some(), "{:?}", h.on_screen());
    h.app.close_tab(a, true);
    let m = h.app.gm.as_ref().unwrap().campaign.members.iter().find(|m| m.name == name).map(|m| m.id).expect("a member now");
    let id: chummer_net::invite::CampaignId = h.app.gm.as_ref().unwrap().campaign.id.to_string().parse().unwrap();
    let cid = crate::gm_screen::online::character_id(m);
    frames_until(&mut h, "on the server", |h| h.app.online.running_host().and_then(|x| x.server().campaign(&id)).is_some_and(|hub| hub.authority().character(&cid).is_some()));
    // Its tab (the server's), with the GM screen never in front: Synced;
    // Make a local copy.
    assert_ne!(h.app.home, Some(Home::Campaign));
    let backed = |h: &mut Harness| {
        let App { gm, views, .. } = &mut h.app;
        gm.as_mut().unwrap().member_doc_mut(views, m).is_some_and(|d| d.is_online())
    };
    for _ in 0..1500 {
        h.frames(1);
        if backed(&mut h) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    assert!(backed(&mut h), "the member backed by the server");
    h.app.open_member(m);
    frames_until(&mut h, "the member's tab, synced", |h| h.find_where(|t| t.starts_with("Synced")).is_some());
    if shots {
        h.shot("dark-campaign-character-synced");
    }
    let before = h.app.views.len();
    h.app.local_copy(h.app.active);
    h.wait_loaded(before + 1);
    let copy = h.app.views.last().unwrap();
    let p = copy.path().expect("a file");
    assert!(p.starts_with(chummer_core::paths::library_dir().unwrap()) && p.to_string_lossy().contains("(copy)"), "{}", p.display());
    assert!(!copy.doc().is_online() && copy.campaign_member.is_none(), "a local character");
}

/// The server in this app across a restart (a new port): the campaign
/// opens from it again, with what changed.
#[test]
fn the_server_in_the_app_after_a_restart() {
    let mut h = Harness::new(ThemeKind::Dark);
    let path = campaign_file();
    h.app.open_campaign(&path);
    frames_until(&mut h, "on the server in the app", |h| h.app.gm.as_ref().unwrap().doc_mode());
    let n = h.app.gm.as_ref().unwrap().campaign.members.len();
    let gm = h.app.gm.as_mut().unwrap();
    gm.campaign.gm_notes = "Before the restart.".into();
    gm.changed = true;
    h.frames(30);
    assert!(h.app.close_campaign(false));
    // The app starts again: the same folder, a new port.
    let dir = h.app.online.host_dir().unwrap();
    h.app.online.set_host_dir(Some(dir));
    h.app.open_campaign(&path);
    frames_until(&mut h, "the campaign from the server again", |h| h.app.gm.as_ref().is_some_and(|g| g.doc_mode() && g.campaign.gm_notes == "Before the restart."));
    assert_eq!(h.app.gm.as_ref().unwrap().campaign.members.len(), n);
    let joined = std::fs::read_to_string(chummer_sync::joined::JoinedList::path(&chummer_sync::joined::dir().unwrap())).unwrap_or_default();
    assert!(!joined.contains("127.0.0.1"), "the server in the app is not kept as a joined campaign: {joined}");
}

/// A campaign whose server cannot be reached opens as it was last known
/// (kept here), is not written to its file, and its change goes to the
/// server once it is back.
#[test]
fn a_campaign_whose_server_is_gone_waits_here() {
    let mut h = Harness::new(ThemeKind::Dark);
    let dir = scratch().join(format!("gone-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = h.app.online.handle();
    let start = |h: &mut Harness, addr: Option<std::net::SocketAddr>| {
        let server = chummer_sync::server::Server::open(&dir, h.app.engine.clone(), None).unwrap();
        server.add_admin(h.app.online.secret().unwrap().public(), "GM").unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind(addr.unwrap_or_else(|| "127.0.0.1:0".parse().unwrap()))).unwrap();
        let at = listener.local_addr().unwrap();
        let (stop, rx) = tokio::sync::oneshot::channel::<()>();
        let task = rt.spawn(server.clone().serve(listener, async move {
            let _ = rx.await;
        }));
        (server, at, stop, task)
    };
    let (server, at, stop, task) = start(&mut h, None);
    let file = campaign_file();
    h.app.open_campaign(&file);
    put_online(&mut h, format!("http://{at}").parse().unwrap());
    frames_until(&mut h, "online with its document", |h| h.app.gm.as_ref().unwrap().campaign.server.is_some() && h.app.gm.as_ref().unwrap().doc_mode());
    // Where it runs is noted here (the file is never written).
    assert!(crate::gm_screen::campaign_doc::record(&h.app.gm.as_ref().unwrap().campaign.id.to_string()).is_some_and(|r| r.server.is_some()));
    assert!(chummer_core::campaign::Campaign::load(&file).unwrap().server.is_none());
    h.frames(20);
    assert!(h.app.close_campaign(false));
    let before = std::fs::read(&file).unwrap();
    // The server goes away.
    let _ = stop.send(());
    rt.block_on(task).unwrap().unwrap();
    server.save_all();
    drop(server);
    h.app.open_campaign(&file);
    h.frames(5);
    assert!(h.app.gm.as_ref().unwrap().doc_mode(), "kept on its server: {:?}", h.app.status);
    let gm = h.app.gm.as_mut().unwrap();
    gm.campaign.gm_notes = "Written while the server was gone.".into();
    gm.changed = true;
    h.frames(5);
    assert!(h.app.close_campaign(false), "nothing to ask: it waits here");
    assert_eq!(std::fs::read(&file).unwrap(), before, "the file is not written");
    // Back (same address): the change goes up.
    let (server, _at, _stop, _task) = start(&mut h, Some(at));
    h.app.open_campaign(&file);
    let cid: chummer_net::invite::CampaignId = h.app.gm.as_ref().unwrap().campaign.id.to_string().parse().unwrap();
    frames_until(&mut h, "the change on the server", |_| {
        server.campaign(&cid).is_some_and(|hub| {
            let a = hub.authority();
            let mut c = chummer_core::campaign::Campaign::default();
            crate::gm_screen::campaign_doc::apply(&mut c, a.campaign_doc().1).is_ok() && c.gm_notes == "Written while the server was gone."
        })
    });
}

/// A player's character when the campaign's server cannot be reached:
/// the chip says Offline · N waiting and opens a popover (what happened,
/// Try again); both themes.
#[test]
fn a_players_chip_offline_with_changes_waiting() {
    use chummer_core::command::Command;
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        let dir = scratch().join(format!("waiting-{tag}-{:?}", std::thread::current().id()).replace(['(', ')'], ""));
        let _ = std::fs::remove_dir_all(&dir);
        let rt = h.app.online.handle();
        let server = chummer_sync::server::Server::open(&dir, h.app.engine.clone(), None).unwrap();
        server.add_admin(h.app.online.secret().unwrap().public(), "GM").unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let url: chummer_net::invite::ServerUrl = format!("http://{}", listener.local_addr().unwrap()).parse().unwrap();
        let (stop, rx) = tokio::sync::oneshot::channel::<()>();
        let task = rt.spawn(server.clone().serve(listener, async move {
            let _ = rx.await;
        }));
        h.app.open_campaign(&campaign_file());
        put_online(&mut h, url);
        frames_until(&mut h, "online", |h| h.app.gm.as_ref().unwrap().campaign.server.is_some() && h.app.gm.as_ref().unwrap().doc_mode());
        let pc = h.app.gm.as_ref().unwrap().campaign.members[0].id;
        let c = crate::gm_screen::online::character_id(pc);
        let gm = gm_session(&h);
        let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
        // Anna reaches the server through a relay this test can cut.
        let relay = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let relay_url: chummer_net::invite::ServerUrl = format!("http://{}", relay.local_addr().unwrap()).parse().unwrap();
        let target = gm.link().server.host().to_owned();
        let conns: std::sync::Arc<std::sync::Mutex<Vec<tokio::task::AbortHandle>>> = Default::default();
        let relay_task = {
            let conns = conns.clone();
            rt.spawn(async move {
                while let Ok((mut a, _)) = relay.accept().await {
                    let target = target.clone();
                    let t = tokio::spawn(async move {
                        if let Ok(mut b) = tokio::net::TcpStream::connect(target).await {
                            let _ = tokio::io::copy_bidirectional(&mut a, &mut b).await;
                        }
                    });
                    conns.lock().unwrap().push(t.abort_handle());
                }
            })
        };
        let link = chummer_net::invite::InviteLink { server: relay_url, member: Some(member), ..gm.link().clone() };
        // Anna's app.
        let mut hp = Harness::new(kind);
        hp.size = WIDE;
        let prt = hp.app.online.handle();
        let anna = {
            let _g = prt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), hp.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
        };
        assert_eq!(prt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        frames_until(&mut hp, "her character", |_| anna.try_replica().is_some_and(|r| r.character(&c).is_some()));
        // (As the app runs a joined campaign's session.)
        prt.spawn(anna.clone().keep_synced(std::time::Duration::from_secs(30)));
        hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
        hp.app.open_player(0, c.clone());
        hp.app.home = None;
        frames_until(&mut hp, "Synced", |h| h.find_where(|t| t.starts_with("Synced")).is_some());
        // The server cannot be reached; she changes her character.
        relay_task.abort();
        for c in conns.lock().unwrap().drain(..) {
            c.abort();
        }
        let _ = (&stop, &task);

        let i = hp.app.active;
        hp.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Offline".into() }).unwrap();
        anna.sync_soon();
        frames_until(&mut hp, "the waiting chip", |h| h.find_where(|t| t.ends_with("Offline (1 waiting)")).is_some());
        hp.click_where("the chip", |t| t.ends_with("Offline (1 waiting)"));
        hp.frames(2);
        assert!(hp.find_where(|t| t.contains("wait here and go once it is back")).is_some(), "{:?}", hp.on_screen());
        assert!(hp.find_where(|t| t.ends_with("Try again")).is_some());
        if shots {
            hp.shot(&format!("{tag}-player-offline-waiting"));
        }
        hp.app.online.joined.pop().unwrap().session.close();
    }
}

/// A player's change the server refuses (the GM requires the campaign's
/// rules; she switches her character to other settings): the chip says
/// Refused and its popover the change and why; Dismiss clears it.
#[test]
fn a_players_refused_change_shows_why() {
    use chummer_core::command::Command;
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let engine = h.app.engine.clone();
    let builtins: Vec<String> = engine.settings().presets.iter().filter(|p| p.is_builtin()).map(|p| p.key()).collect();
    let standard = engine.settings().find(chummer_core::settings::STANDARD_ID).unwrap().key();
    let other = builtins.iter().find(|k| **k != standard).cloned().expect("another built-in");
    h.app.gm.as_mut().unwrap().set_rules(&engine, standard.clone(), true);
    frames_until(&mut h, "the required rules on the server", |h| gm_session(h).try_replica().is_some_and(|r| r.membership().is_some_and(|m| m.rules.as_ref().is_some_and(|r| r.required && r.preset == standard))));
    let pc = h.app.gm.as_ref().unwrap().campaign.members[0].id;
    let c = crate::gm_screen::online::character_id(pc);
    let rt = h.app.online.handle();
    let gm = gm_session(&h);
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let mut hp = Harness::new(ThemeKind::Dark);
    hp.size = WIDE;
    let prt = hp.app.online.handle();
    let anna = {
        let _g = prt.enter();
        chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), hp.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    assert_eq!(prt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
    prt.spawn(anna.clone().keep_synced(std::time::Duration::from_secs(30)));
    frames_until(&mut hp, "her character", |_| anna.try_replica().is_some_and(|r| r.character(&c).is_some()));
    hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
    hp.app.open_player(0, c.clone());
    hp.app.home = None;
    frames_until(&mut hp, "Synced", |h| h.find_where(|t| t.starts_with("Synced")).is_some());
    let i = hp.app.active;
    let _ = hp.app.views[i].doc_mut().apply(Command::SwitchSettings { key: other });
    anna.sync_soon();
    frames_until(&mut hp, "the Refused chip", |h| h.find_where(|t| t.ends_with("Refused")).is_some());
    hp.click_where("the chip", |t| t.ends_with("Refused"));
    hp.frames(2);
    assert!(hp.find_where(|t| t.contains("this campaign's characters use the GM's settings")).is_some(), "the reason: {:?}", hp.on_screen());
    if shots {
        hp.shot("dark-player-refused");
    }
    hp.click_where("Dismiss", |t| t.ends_with("Dismiss"));
    frames_until(&mut hp, "Synced again", |h| h.find_where(|t| t.ends_with("Refused")).is_none());
    hp.app.online.joined.pop().unwrap().session.close();
}

/// A player moves a local character into a campaign she joined: it goes
/// to the server; its file is archived (and its tab closed) only once it
/// arrived there, and its campaign tab opens.
#[test]
fn a_player_moves_a_character_into_a_joined_campaign() {
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let mut h = Harness::new(ThemeKind::Dark);
    h.size = WIDE;
    let (_file, _server) = online_campaign(&mut h);
    let rt = h.app.online.handle();
    let gm = gm_session(&h);
    let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: "Anna".into(), assign: None, expires: None })).unwrap() else { panic!("an invite") };
    let link = chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() };
    let mut hp = Harness::new(ThemeKind::Dark);
    hp.size = WIDE;
    let prt = hp.app.online.handle();
    let key = hp.app.online.secret().unwrap();
    let anna = {
        let _g = prt.enter();
        chummer_sync::PlayerSession::new(key, hp.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    assert_eq!(prt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
    prt.spawn(anna.clone().keep_synced(std::time::Duration::from_secs(30)));
    hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
    frames_until(&mut hp, "the campaign's name", |_| anna.try_replica().is_some_and(|r| r.membership().is_some()));
    let i = hp.open(&fixture("Soma (Career).chum5"));
    hp.app.active = i;
    hp.app.home = None;
    hp.frames(3);
    let path = hp.app.views[i].path().unwrap();
    let name = hp.app.views[i].ch().display_name();
    hp.app.ws.move_form = Some(hp.app.views[i].ws_id());
    hp.frames(2);
    let campaign = hp.app.online.joined[0].name();
    hp.click_where("the joined campaign", |t| t.ends_with(campaign.as_str()) && t.len() > campaign.len());
    hp.frames(1);
    assert!(path.exists() && hp.app.views.iter().any(|v| v.path().as_deref() == Some(path.as_path())), "kept until it arrives");
    frames_until(&mut hp, "the move done", |_| !path.exists());
    let archived = path.parent().unwrap().join("archive").join(path.file_name().unwrap());
    assert!(archived.is_file(), "{}", archived.display());
    assert!(hp.app.views.iter().all(|v| v.path().as_deref() != Some(path.as_path())), "its local tab closed");
    frames_until(&mut hp, "its campaign tab", |h| h.app.views.iter().any(|v| v.doc().is_online() && v.ch().display_name() == name));
    hp.app.online.joined.pop().unwrap().session.close();
}

/// An older campaign file naming the server it was put online on, opened
/// where the app has no note of it (another device, a state root lost):
/// opened there when that server has it (no copy here); imported here
/// when it does not. The header says where it lives.
#[test]
fn an_older_file_opens_its_campaign_where_it_runs() {
    use chummer_core::campaign::{Campaign, ServerLink};
    let mut h = Harness::new(ThemeKind::Dark);
    let (url, server) = test_server(&mut h);
    let file = campaign_file();
    h.app.open_campaign(&file);
    put_online(&mut h, url.clone());
    frames_until(&mut h, "moved", |h| h.app.gm.as_ref().unwrap().campaign.server.is_some() && h.app.gm.as_ref().unwrap().doc_mode());
    let link = h.app.gm.as_ref().unwrap().campaign.server.clone().unwrap();
    let id = h.app.gm.as_ref().unwrap().campaign.id;
    assert!(h.app.close_campaign(false));
    // Another device of the GM's, with a file as older apps wrote it.
    let old = scratch().join(format!("older-{}.chummercampaign", std::process::id()));
    let mut c = Campaign::load(&file).unwrap();
    c.server = Some(link.clone());
    c.save(&old).unwrap();
    let mut h2 = Harness::new(ThemeKind::Dark);
    h2.size = WIDE;
    server.add_admin(h2.app.online.secret().unwrap().public(), "GM's laptop").unwrap();
    crate::gm_screen::campaign_doc::forget_record(&id.to_string());
    h2.app.open_campaign(&old);
    frames_until(&mut h2, "opened on its server", |h| h.app.gm.as_ref().is_some_and(|g| g.campaign.server.is_some() && g.doc_mode()));
    let nid: chummer_net::invite::CampaignId = id.to_string().parse().unwrap();
    assert!(h2.app.online.running_host().is_none_or(|x| x.server().campaign(&nid).is_none()), "no copy here");
    h2.app.home = Some(Home::Campaign);
    h2.frames(3);
    let host = url.host().to_owned();
    assert!(h2.find_where(|t| t.ends_with(&format!(" on {host}"))).is_some(), "where it lives: {:?}", h2.on_screen());
    assert!(h2.app.close_campaign(false));
    // A file naming a server that does not have its campaign: imported here.
    let other = scratch().join(format!("older-2-{}.chummercampaign", std::process::id()));
    let mut c2 = Campaign::load(&campaign_file()).unwrap();
    c2.server = Some(ServerLink { url: url.to_string(), public_url: String::new(), campaign: c2.id.to_string() });
    c2.save(&other).unwrap();
    h2.app.open_campaign(&other);
    frames_until(&mut h2, "imported here", |h| h.app.gm.as_ref().is_some_and(|g| g.campaign.server.is_none() && g.hosted.is_some() && g.doc_mode()));
    h2.frames(3);
    assert!(h2.find_where(|t| t.ends_with(" on this computer")).is_some(), "where it lives: {:?}", h2.on_screen());
    // A device that is not one of the server's admins: asked; a local copy
    // of its own when the GM says so.
    let mut h3 = Harness::new(ThemeKind::Dark);
    h3.size = WIDE;
    crate::gm_screen::campaign_doc::forget_record(&id.to_string());
    h3.app.open_campaign(&old);
    frames_until(&mut h3, "the question", |h| h.find_text("Import a local copy").is_some());
    assert!(h3.app.gm.is_none());
    if std::env::var_os("CHUMMER_SHOTS").is_some() {
        h3.shot("dark-campaign-not-admin");
    }
    h3.click_text("Import a local copy");
    frames_until(&mut h3, "a local copy", |h| h.app.gm.as_ref().is_some_and(|g| g.campaign.server.is_none() && g.doc_mode()));
}

/// Quitting waits for the local characters' writes, and tells how many
/// changes no server has taken (kept here) before closing.
#[test]
fn quitting_waits_for_writes_and_tells_about_unsent_changes() {
    use chummer_core::command::Command;
    let mut h = Harness::new(ThemeKind::Dark);
    let i = h.open(&fixture("Munin.chum5"));
    let path = h.app.views[i].path().unwrap();
    h.app.views[i].doc_mut().apply(Command::SetField { key: "alias".into(), value: "Quitting".into() }).unwrap();
    // The window is asked to close at once (before the pause).
    h.frame_close();
    assert_eq!(chummer_core::chumrs::load_any(&path).unwrap().0.field("alias"), "Quitting", "written before closing");
    assert!(h.app.pending.is_none(), "nothing to ask");
    // Changes a server has not taken: told, kept.
    let rt = h.app.online.handle();
    let anna = {
        let link = chummer_net::invite::InviteLink { server: "http://127.0.0.1:9".parse().unwrap(), campaign: chummer_net::invite::CampaignId::random(), member: None };
        let _g = rt.enter();
        chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", link)).unwrap()
    };
    h.app.online.joined.push(crate::online::JoinedCampaign { key: "unsent".into(), session: anna.clone(), gm: false });
    // Her character, as a server once gave it (the server is gone now).
    let c = chummer_sync::CharacterId::new("anna");
    {
        let me = anna.replica().me().unwrap_or_else(|| chummer_net::SecretKey::generate().public());
        let mut auth = chummer_sync::Authority::new(anna.link().campaign, chummer_net::SecretKey::generate().public(), "GM");
        auth.add_member(me, chummer_net::invite::Role::Player, "Anna");
        auth.add_character(c.clone(), Some(me), h.app.views[i].ch().clone()).unwrap();
        let chummer_sync::msg::ClientMessage::Join { have, .. } = anna.replica().join_message(&h.app.engine, "Anna", None) else { unreachable!() };
        let (membership, pushes) = auth.join(me, "Anna", &have).unwrap();
        anna.replica().handle(&h.app.engine, chummer_sync::msg::ServerMessage::Joined { membership, pushes });
    }
    anna.edit_now(&c, Command::SetField { key: "alias".into(), value: "Waiting".into() }).unwrap();
    assert_eq!(h.app.unsent(), 1);
    h.frame_close();
    assert!(matches!(h.app.pending, Some(crate::Pending::Unsent(1))), "told");
    h.frames(2);
    assert!(h.find_where(|t| t.contains("could not reach the campaign's server")).is_some(), "{:?}", h.on_screen());
    h.app.online.joined.pop().unwrap().session.close();
}

/// The commlink drawer of a player's campaign character: the threads
/// (the Party, a direct one) and the GM-reads notice; a thread with a
/// photo and a transfer card; switched off: no signal, a message queued;
/// both themes.
#[test]
fn commlink_drawer_of_a_player() {
    use chummer_sync::commlink::{Body, CommChange, Ident, PARTY};
    use chummer_sync::msg::{AdminReply, AdminRequest};
    let shots = std::env::var_os("CHUMMER_SHOTS").is_some();
    for (kind, tag) in [(ThemeKind::Dark, "dark"), (ThemeKind::Light, "light")] {
        let mut h = Harness::new(kind);
        let (_file, _server) = online_campaign(&mut h);
        let members: Vec<_> = h.app.gm.as_ref().unwrap().campaign.members.iter().map(|m| m.id).collect();
        let (a, b) = (crate::gm_screen::online::character_id(members[0]), crate::gm_screen::online::character_id(members[1]));
        let rt = h.app.online.handle();
        let gm = gm_session(&h);
        let invite = |c: &chummer_sync::CharacterId, label: &str| {
            let AdminReply::Invite { member, .. } = rt.block_on(gm.admin(AdminRequest::CreateInvite { label: label.into(), assign: Some(c.clone()), expires: None })).unwrap() else { panic!("an invite") };
            chummer_net::invite::InviteLink { member: Some(member), ..gm.link().clone() }
        };
        let (la, lb) = (invite(&a, "Anna"), invite(&b, "Bob"));
        // Bob: a session of his own.
        let bob = {
            let _g = rt.enter();
            chummer_sync::PlayerSession::new(chummer_net::SecretKey::generate(), h.app.engine.clone(), chummer_sync::PlayerConfig::new("Bob", lb)).unwrap()
        };
        assert_eq!(rt.block_on(bob.sync()), chummer_sync::SyncMode::Online);
        rt.spawn(bob.clone().keep_synced(std::time::Duration::from_secs(30)));
        // Anna's app.
        let mut hp = Harness::new(kind);
        hp.size = WIDE;
        let prt = hp.app.online.handle();
        let key = hp.app.online.secret().unwrap();
        let anna = {
            let _g = prt.enter();
            chummer_sync::PlayerSession::new(key, hp.app.engine.clone(), chummer_sync::PlayerConfig::new("Anna", la)).unwrap()
        };
        assert_eq!(prt.block_on(anna.sync()), chummer_sync::SyncMode::Online);
        prt.spawn(anna.clone().keep_synced(std::time::Duration::from_secs(30)));
        frames_until(&mut hp, "her character", |_| anna.try_replica().is_some_and(|r| r.character(&a).is_some()));
        hp.app.online.joined.push(crate::online::JoinedCampaign { key: gm.link().campaign.to_string(), session: anna.clone(), gm: false });
        hp.app.open_player(0, a.clone());
        hp.app.home = None;
        frames_until(&mut hp, "the commlink's devices", |_| anna.try_replica().is_some_and(|r| r.commlink().threads.contains_key(&PARTY)));
        // Bob writes to Anna; she opens the drawer.
        bob.edit_commlink(|c| c.queue(CommChange::Send { thread: None, to: Some(Ident::Pc(a.clone())), from: Ident::Pc(b.clone()), body: Body::Text("Got the van?".into()) }));
        bob.sync_soon();
        frames_until(&mut hp, "Bob's message", |_| anna.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == Body::Text("Got the van?".into()))));
        anna.edit_commlink(|c| c.queue(CommChange::Send { thread: Some(PARTY), to: None, from: Ident::Pc(a.clone()), body: Body::Text("Meet at the docks at ten.".into()) }));
        anna.sync_soon();
        hp.click_where("the commlink", |t| t == crate::workspace::icons::DEVICE_MOBILE);
        frames_until(&mut hp, "the threads", |h| h.find_text("Messages").is_some() && h.find_text("Party").is_some());
        assert!(hp.find_text("The GM can read every thread.").is_some(), "{:?}", hp.on_screen());
        if shots {
            hp.shot(&format!("{tag}-commlink-threads"));
        }
        // Bob's thread: a photo and a transfer.
        let thread = anna.replica().commlink().messages.values().find(|m| m.body == Body::Text("Got the van?".into())).unwrap().thread;
        let rgba: Vec<u8> = (0..64 * 48).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 160, 255]).collect();
        let picture = crate::canvas::images::import_rgba(64, 48, &rgba).unwrap();
        anna.edit_commlink(|c| c.queue(CommChange::Send { thread: Some(thread), to: None, from: Ident::Pc(a.clone()), body: Body::Photo { picture, caption: "The van".into() } }));
        anna.edit_commlink(|c| c.queue(CommChange::Send { thread: Some(thread), to: None, from: Ident::Pc(a.clone()), body: Body::Transfer { amount: 2500, to: Ident::Pc(b.clone()), note: "Half the van".into() } }));
        anna.sync_soon();
        frames_until(&mut hp, "Bob's thread with the transfer", |h| h.find_text("¥2,500").is_some());
        hp.click_where("Bob's thread", |t| t == "¥2,500");
        frames_until(&mut hp, "the transfer card", |h| h.find_text("Half the van").is_some());
        frames_until(&mut hp, "the photo", |h| h.find_text("Photo on its way…").is_none());
        if shots {
            hp.shot(&format!("{tag}-commlink-thread"));
        }
        // Switched off: no signal; a message waits, queued.
        let switch = hp.texts.iter().filter(|(t, r)| t == crate::workspace::icons::POWER && r.left() > hp.size.x - 420.0).map(|(_, r)| *r).next_back().expect("the drawer's switch");
        hp.click_at(switch.center());
        frames_until(&mut hp, "no signal", |h| h.find_where(|t| t.starts_with("No signal")).is_some());
        hp.click_text("Message (sent once there is signal)");
        hp.type_text("On my way");
        hp.key(Key::Enter, Modifiers::NONE);
        frames_until(&mut hp, "queued", |h| h.find_text("queued").is_some());
        if shots {
            hp.shot(&format!("{tag}-commlink-no-signal"));
        }
        assert!(!bob.replica().commlink().messages.values().any(|m| m.body == Body::Text("On my way".into())), "held");
        let switch = hp.texts.iter().filter(|(t, r)| t == crate::workspace::icons::POWER && r.left() > hp.size.x - 420.0).map(|(_, r)| *r).next_back().expect("the drawer's switch");
        hp.click_at(switch.center());
        frames_until(&mut hp, "sent once back", |_| bob.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == Body::Text("On my way".into()))));
        // Her device is told at once: queued no more.
        frames_until(&mut hp, "the queued mark gone", |h| h.find_text("queued").is_none());
        // The GM's inbox: every thread; a new NPC; as it, a conversation
        // with Anna; the network panel jams her.
        h.size = WIDE;
        h.app.home = Some(Home::Campaign);
        h.app.gm.as_mut().unwrap().page = crate::gm_screen::drawer::GmPage::Commlink;
        frames_until(&mut h, "the inbox", |h| h.find_text("NETWORK").is_some());
        h.click_text("A new NPC's name");
        h.type_text("Mr. Johnson");
        h.click_text("Add");
        frames_until(&mut h, "the NPC", |h| h.find_text("Mr. Johnson").is_some());
        let gs = gm_session(&h);
        let johnson = gs.replica().commlink().npcs.values().find(|n| n.name == "Mr. Johnson").unwrap().id;
        gs.edit_commlink(|c| c.queue(CommChange::Send { thread: None, to: Some(Ident::Pc(a.clone())), from: Ident::Npc(johnson), body: Body::Text("I have a job for you.".into()) }));
        frames_until(&mut h, "his thread", |h| h.find_text("I have a job for you.").is_some());
        h.click_text("I have a job for you.");
        frames_until(&mut h, "speaking as him", |h| h.find_text("Mr. Johnson").is_some() && h.find_text("Message").is_some());
        gs.edit_commlink(|c| c.queue(CommChange::SetNetwork { character: a.clone(), state: Some(chummer_sync::commlink::Network::Jammed) }));
        frames_until(&mut h, "jammed", |h| h.find_where(|t| t.contains("jammed")).is_some());
        if shots {
            h.shot(&format!("{tag}-commlink-gm-inbox"));
        }
        // Anna's device: jammed (no signal, static); his next message waits.
        frames_until(&mut hp, "jammed here", |h| h.find_where(|t| t.contains("No signal (jammed)")).is_some());
        let thread = gs.replica().commlink().messages.values().find(|m| m.body == Body::Text("I have a job for you.".into())).unwrap().thread;
        gs.edit_commlink(|c| c.queue(CommChange::Send { thread: Some(thread), to: None, from: Ident::Npc(johnson), body: Body::Text("Still there?".into()) }));
        frames_until(&mut h, "sent", |_| gs.try_replica().is_some_and(|r| r.commlink().outbox().is_empty()));
        hp.frames(10);
        assert!(!anna.replica().commlink().messages.values().any(|m| m.body == Body::Text("Still there?".into())), "waits for her signal");
        if shots {
            hp.shot(&format!("{tag}-commlink-jammed"));
        }
        gs.edit_commlink(|c| c.queue(CommChange::SetNetwork { character: a.clone(), state: None }));
        frames_until(&mut hp, "his message arrives", |_| anna.try_replica().is_some_and(|r| r.commlink().messages.values().any(|m| m.body == Body::Text("Still there?".into()))));
        hp.app.online.joined.pop().unwrap().session.close();
        bob.close();
    }
}
