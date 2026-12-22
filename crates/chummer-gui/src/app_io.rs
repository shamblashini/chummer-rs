//! Opening, saving, printing and exporting characters without blocking
//! the window.
//!
//! Loading a `.chum5lz` takes a quarter of a second, saving one several
//! seconds (LZMA), and a file dialog blocks for as long as it is open.
//!
//! Characters are kept as `.chumrs` (chummer-rs's own container,
//! `chummer_core::chumrs`). A Chummer5a file (.chum5/.chum5lz) is
//! imported when opened: a `.chumrs` next to it (or in the library), the
//! Chummer5a file left as it is ([`chumrs::open_or_import`]). Export to
//! Chummer5a (a character's ⋯ menu) writes a copy in Chummer's format
//! without changing which file the character is.
//! Each runs on its own thread ([`crate::bg`]); the app picks the result
//! up on a later frame ([`App::poll_io`]). A save writes a copy of the
//! character taken when it started, so editing on meanwhile is safe: the
//! character stays modified when it changed after the copy.

use std::path::{Path, PathBuf};

use chummer_core::character::Character;
use chummer_core::chumrs::{self, Extras};
use eframe::egui;

use crate::bg;
use crate::view::{CharacterView, Tab};
use crate::workspace::dialog;
use crate::App;

/// A file as a message names it: its name, without the folders.
pub(crate) fn shown_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// What to do once a save succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Then {
    #[default]
    Nothing,
    /// Close the character's tab (the unsaved-changes dialog's Save).
    CloseTab,
    /// Quit when every save started for quitting is done.
    Quit,
}

/// A save running on another thread.
struct Saving {
    /// The view (`CharacterView::ws_id`).
    view: u64,
    path: PathBuf,
    /// `Doc::revision` when the copy was taken.
    revision: u64,
    then: Then,
    /// An autosave: no message when it is written.
    auto: bool,
}

/// The open, save and dialog jobs in flight.
#[derive(Default)]
pub struct Io {
    loading: Vec<PathBuf>,
    saving: Vec<Saving>,
    /// Save As dialogs open: (view, then).
    asking: Vec<(u64, Then)>,
    /// The tab characters opened from the command line show.
    pub start_tab: Option<Tab>,
    /// Quitting once the saves for it are done.
    quitting: bool,
    /// Scan the roster again when the running scan is done.
    rescan: bool,
    /// The files from the command line are loading.
    pub startup: bool,
    /// Export to Chummer5a: the notice that the programs differ is
    /// open for this view, and its "Don't show this again" box.
    pub ask_export: Option<u64>,
    pub export_dont_ask: bool,
}

const ROSTER_SCAN: &str = "roster-scan";


impl Io {
    /// Whether characters are still loading.
    pub fn has_loads(&self) -> bool {
        !self.loading.is_empty()
    }
}

/// `path`, with `.ext` added when it has no character extension (a name
/// typed without one).
fn with_extension(path: PathBuf, ext: &str) -> PathBuf {
    if chummer_core::chum5lz::is_character_file(&path) {
        path
    } else {
        let mut s = path.into_os_string();
        s.push(format!(".{ext}"));
        PathBuf::from(s)
    }
}

fn load_id(path: &Path) -> String {
    format!("load:{}", path.display())
}

/// The Open Campaign dialog's job.
pub const OPEN_CAMPAIGN: &str = "dialog:open-campaign";
/// A campaign's backup ("Export the campaign…").
pub const BACKUP_EXTENSION: &str = "chummerbackup";
const EXPORT_CAMPAIGN: &str = "status:export-campaign";

/// Jobs whose result is a status line, `Option<(message, is an error)>`
/// (`None`: nothing to say, e.g. a cancelled dialog).
pub const STATUS: &str = "status:";

impl App {
    /// Open a character or campaign file (a character loads on another
    /// thread and gets its tab when it arrives).
    pub(crate) fn open(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(chummer_core::campaign::EXTENSION)) {
            self.open_campaign(path);
            return;
        }
        // (A Chummer5a file imported before opens its .chumrs.)
        let imported = chummer_core::chum5lz::is_chummer_file(path).then(|| path.with_extension(chumrs::EXTENSION));
        if let Some(i) = self.views.iter().position(|v| v.path().is_some_and(|p| p == path || Some(&p) == imported.as_ref())) {
            self.active = i;
            self.home = None;
            return;
        }
        let owned = path.to_owned();
        let name = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let library = chummer_core::paths::library_dir();
        if bg::spawn(&self.ctx, load_id(path), self.lang.tr_fmt("Opening {0}…", &[&name]), move || chumrs::open_or_import(&owned, library.as_deref())) {
            self.io.loading.push(path.to_owned());
        }
    }

    /// Open a file: the dialog runs on its own thread.
    pub(crate) fn open_dialog(&mut self) {
        bg::dialog(&self.ctx, "dialog:open", || {
            rfd::FileDialog::new()
                .add_filter("Character", &["chumrs", "chum5", "chum5lz"])
                .add_filter("chummer-rs character", &["chumrs"])
                .add_filter("Raw Chummer5 Saves", &["chum5"])
                .add_filter("Compressed Chummer5 Saves", &["chum5lz"])
                .add_filter("All files", &["*"])
                .pick_files()
        });
    }

    /// Save (or Save As) character `idx`. Returns whether a save started.
    pub(crate) fn save(&mut self, idx: usize, save_as: bool) -> bool {
        self.save_then(idx, save_as, Then::Nothing)
    }

    /// Save character `idx`, then do `then` once it is written. Returns
    /// whether a save (or its Save As dialog) started.
    pub(crate) fn save_then(&mut self, idx: usize, save_as: bool, then: Then) -> bool {
        if self.views.get(idx).is_some_and(|v| v.campaign_member.is_some() || v.doc().is_online()) {
            // A campaign's character is the server's.
            if then == Then::CloseTab {
                self.close_tab(idx, true);
            }
            return true;
        }
        let Some(v) = self.views.get(idx) else { return false };
        let view = v.ws_id();
        match (save_as, v.path()) {
            (false, Some(p)) if !chummer_core::chum5lz::is_chummer_file(&p) => self.start_save(view, p, then),
            _ => self.save_as_dialog(idx, then),
        }
    }

    /// The Save As dialog for character `idx` (on its own thread): a
    /// .chumrs (Export writes Chummer5a's formats). Returns whether it
    /// opened.
    fn save_as_dialog(&mut self, idx: usize, then: Then) -> bool {
        let Some(v) = self.views.get(idx) else { return false };
        let view = v.ws_id();
        let stem = v.path().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| v.ch().display_name());
        let dir = v.path().and_then(|p| p.parent().map(Path::to_path_buf));
        let name = format!("{stem}.{}", chumrs::EXTENSION);
        let started = bg::dialog(&self.ctx, format!("dialog:saveas:{view}"), move || {
            let mut d = rfd::FileDialog::new().add_filter("chummer-rs character", &[chumrs::EXTENSION]).set_file_name(name);
            if let Some(dir) = dir.filter(|d| d.is_dir()) {
                d = d.set_directory(dir);
            }
            d.save_file()
        });
        if started {
            self.io.asking.push((view, then));
        }
        started
    }

    /// Save a copy of character `idx` as a .chumrs (a dialog); the
    /// character goes on in its own file.
    pub(crate) fn save_copy(&mut self, idx: usize) {
        let Some(v) = self.views.get(idx) else { return };
        let stem = v.path().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| v.ch().display_name());
        let dir = v.path().and_then(|p| p.parent().map(Path::to_path_buf));
        let job = v.doc().export_job_lazy();
        bg::spawn(&self.ctx, format!("{STATUS}save-copy"), self.lang.tr("Saving a copy…"), move || {
            let mut d = rfd::FileDialog::new().add_filter("chummer-rs character", &[chumrs::EXTENSION]).set_file_name(format!("{stem} (copy).{}", chumrs::EXTENSION));
            if let Some(dir) = dir.filter(|d| d.is_dir()) {
                d = d.set_directory(dir);
            }
            let out = d.save_file()?;
            let out = if chummer_core::chum5lz::is_chummer_file(&out) { out.with_extension(chumrs::EXTENSION) } else { with_extension(out, chumrs::EXTENSION) };
            Some(match job(out.clone()) {
                Ok(()) => (format!("Saved a copy as {}", crate::app_io::shown_name(&out)), false),
                Err(e) => (format!("Could not save {}: {e}", crate::app_io::shown_name(&out)), true),
            })
        });
    }

    /// Export to Chummer5a: first the notice that chummer-rs and
    /// Chummer5a differ (until "Don't show this again"), then the export.
    pub(crate) fn export_chummer(&mut self, idx: usize) {
        let Some(v) = self.views.get(idx) else { return };
        let seen = crate::theme::load_value(crate::prefs::EXPORT_NOTICE_SEEN).is_some_and(|v| v == "true");
        if seen {
            self.export_chummer_now(idx);
        } else {
            self.io.ask_export = Some(v.ws_id());
            self.io.export_dont_ask = false;
        }
    }

    /// The notice before an export to Chummer5a's format. Drawn each frame
    /// while it is open.
    pub(crate) fn export_question(&mut self, ctx: &egui::Context) {
        let Some(view) = self.io.ask_export else { return };
        let Some(idx) = self.views.iter().position(|v| v.ws_id() == view) else {
            self.io.ask_export = None;
            return;
        };
        let mut choice = None;
        dialog::modal(ctx, "chummer_export_notice", 460.0, |ui| {
            dialog::heading(ui, &self.lang.tr("Export to Chummer5a"));
            ui.label(self.lang.tr(chummer_core::chumrs::CHUMMER_EXPORT_NOTICE));
            ui.add_space(4.0);
            dialog::check(ui, &mut self.io.export_dont_ask, &self.lang.tr("Don't show this again"));
            dialog::buttons(ui, |ui| {
                if dialog::button(ui, &self.lang.tr("Export…"), true).clicked() {
                    choice = Some(true);
                }
                if dialog::button(ui, &self.lang.tr("Cancel"), false).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    choice = Some(false);
                }
            });
        });
        let Some(go) = choice else { return };
        self.io.ask_export = None;
        if go {
            if self.io.export_dont_ask {
                if let Err(e) = crate::theme::save_value(crate::prefs::EXPORT_NOTICE_SEEN, "true") {
                    self.status = Some((format!("Could not save the preference: {e}"), true));
                }
            }
            self.export_chummer_now(idx);
        }
    }

    /// The export itself: a copy as .chum5 or .chum5lz; the character
    /// keeps its file and stays as modified as it was.
    fn export_chummer_now(&mut self, idx: usize) {
        let Some(v) = self.views.get(idx) else { return };
        let stem = v.path().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_else(|| v.ch().display_name());
        let dir = v.path().and_then(|p| p.parent().map(Path::to_path_buf));
        let job = v.doc().export_job_lazy();
        bg::spawn(&self.ctx, format!("{STATUS}export-chummer"), self.lang.tr("Exporting…"), move || {
            let mut d = rfd::FileDialog::new().add_filter("Raw Chummer5 Saves", &["chum5"]).add_filter("Compressed Chummer5 Saves", &["chum5lz"]).set_file_name(format!("{stem}.chum5"));
            if let Some(dir) = dir.filter(|d| d.is_dir()) {
                d = d.set_directory(dir);
            }
            let out = with_extension(d.save_file()?, "chum5");
            Some(match job(out.clone()) {
                Ok(()) => (format!("Exported to {}", crate::app_io::shown_name(&out)), false),
                Err(e) => (format!("Could not export {}: {e}", crate::app_io::shown_name(&out)), true),
            })
        });
    }

    fn start_save(&mut self, view: u64, path: PathBuf, then: Then) -> bool {
        let id = format!("save:{view}");
        let Some(v) = self.views.iter().find(|v| v.ws_id() == view) else { return false };
        if bg::busy(&id) {
            self.status = Some((self.lang.tr("Still saving; try again in a moment."), true));
            return false;
        }
        let revision = v.doc().revision();
        let job = crate::backups::wrap(path.clone(), v.doc().save_job(path.clone()));
        let name = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        if !bg::spawn(&self.ctx, id, self.lang.tr_fmt("Saving {0}…", &[&name]), job) {
            return false;
        }
        self.io.saving.push(Saving { view, path, revision, then, auto: false });
        true
    }

    // ----- autosave -----

    /// Each frame: write the local characters that changed once nothing
    /// changed for a moment (at once after the window lost focus), and
    /// give a new character its file in the library.
    pub(crate) fn autosave_tick(&mut self, now: f64) {
        for i in 0..self.views.len() {
            let v = &self.views[i];
            if v.doc().is_online() || v.campaign_member.is_some() {
                continue;
            }
            let id = v.ws_id();
            let rev = v.doc().revision();
            let stamp = v.path().and_then(|p| crate::autosave::Stamp::of(&p));
            let e = self.autosave.entry(id).or_insert_with(|| crate::autosave::Entry { seen: rev, changed_at: now, stamp, ..Default::default() });
            if rev != e.seen {
                e.seen = rev;
                e.changed_at = now;
            }
            // (A new character gets its file at once.)
            let new = v.path().is_none();
            let needs = v.ch().dirty || new;
            if !needs || (!new && !e.now && now - e.changed_at < crate::autosave::DEBOUNCE) || bg::busy(&format!("save:{id}")) {
                continue;
            }
            e.now = false;
            self.autosave_write(i);
        }
    }

    /// Write every local character with changes now (the window lost
    /// focus): on the next frame, without the pause.
    pub(crate) fn autosave_soon(&mut self) {
        for e in self.autosave.values_mut() {
            e.now = true;
        }
    }

    /// Where character `i` is written: its file; a new character a free
    /// name in the library; when its file changed elsewhere, a conflict
    /// copy beside it (with the file it was).
    fn autosave_target(&self, i: usize) -> Option<(PathBuf, Option<PathBuf>)> {
        let v = &self.views[i];
        let path = match v.path() {
            Some(p) if chummer_core::chum5lz::is_chummer_file(&p) => p.with_extension(chumrs::EXTENSION),
            Some(p) => p,
            None => {
                let lib = chummer_core::paths::library_dir()?;
                std::fs::create_dir_all(&lib).ok()?;
                let name = v.ch().display_name();
                let stem: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
                let stem = if stem.trim().is_empty() { "Character".to_owned() } else { stem.trim().to_owned() };
                chummer_core::paths::free_name(&lib, &stem, chumrs::EXTENSION)
            }
        };
        let known = self.autosave.get(&v.ws_id()).and_then(|e| e.stamp);
        if crate::autosave::changed_elsewhere(&path, known) {
            return Some((crate::autosave::conflict_path(&path, chummer_core::campaign::now_ms()), Some(path)));
        }
        Some((path, None))
    }

    /// Start writing character `i` (quietly; a backup of its file at
    /// most every [`crate::autosave::BACKUP_EVERY`]).
    fn autosave_write(&mut self, i: usize) {
        let view = self.views[i].ws_id();
        let Some((path, conflict)) = self.autosave_target(i) else {
            if let Some(e) = self.autosave.get_mut(&view) {
                e.state = crate::autosave::State::Failed(self.lang.tr("no folder to keep it in"));
            }
            return;
        };
        // An archived copy (a character that moved into a campaign) is
        // read-only: never written over.
        if std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly()) {
            if let Some(e) = self.autosave.get_mut(&view) {
                e.state = crate::autosave::State::Failed(self.lang.tr("the file is read-only (an archived copy): Save a copy… to go on with it"));
            }
            return;
        }
        let v = &self.views[i];
        let revision = v.doc().revision();
        let job = v.doc().save_job(path.clone());
        let e = self.autosave.entry(view).or_default();
        let backup = conflict.is_none() && path.exists() && e.backed_up.is_none_or(|t| t.elapsed() >= crate::autosave::BACKUP_EVERY);
        e.state = match conflict {
            Some(other) => crate::autosave::State::Conflict { copy: path.clone(), other },
            None => crate::autosave::State::Saving,
        };
        let started = if backup {
            e.backed_up = Some(std::time::Instant::now());
            bg::spawn(&self.ctx, format!("save:{view}"), "", crate::backups::wrap(path.clone(), job))
        } else {
            bg::spawn(&self.ctx, format!("save:{view}"), "", job)
        };
        if started {
            self.io.saving.push(Saving { view, path, revision, then: Then::Nothing, auto: true });
        }
    }

    /// Write every local character with changes at once, on this thread
    /// (closing a tab, quitting): nothing is lost. False when one could
    /// not be written.
    pub(crate) fn autosave_flush(&mut self, only: Option<usize>) -> bool {
        let mut ok = true;
        for i in 0..self.views.len() {
            if only.is_some_and(|o| o != i) {
                continue;
            }
            let v = &self.views[i];
            if v.doc().is_online() || v.campaign_member.is_some() || !(v.ch().dirty || v.path().is_none()) {
                continue;
            }
            let id = v.ws_id();
            // A write still running finishes first.
            bg::wait(&format!("save:{id}"), std::time::Duration::from_secs(10));
            let Some((path, conflict)) = self.autosave_target(i) else {
                ok = false;
                continue;
            };
            if std::fs::metadata(&path).is_ok_and(|m| m.permissions().readonly()) {
                ok = false;
                self.autosave.entry(id).or_default().state = crate::autosave::State::Failed(self.lang.tr("the file is read-only (an archived copy): Save a copy… to go on with it"));
                continue;
            }
            let revision = self.views[i].doc().revision();
            let r = (self.views[i].doc().save_job(path.clone()))();
            match r {
                Ok(()) => {
                    self.views[i].doc_saved(&path, revision);
                    let e = self.autosave.entry(id).or_default();
                    e.stamp = crate::autosave::Stamp::of(&path);
                    e.state = match conflict {
                        Some(other) => crate::autosave::State::Conflict { copy: path, other },
                        None => crate::autosave::State::Saved,
                    };
                }
                Err(err) => {
                    ok = false;
                    self.autosave.entry(id).or_default().state = crate::autosave::State::Failed(err.to_string());
                }
            }
        }
        ok
    }

    /// The header chip of local character `view`: (text, a problem).
    pub(crate) fn autosave_chip(&self, view: u64) -> (String, bool) {
        use crate::autosave::State;
        match self.autosave.get(&view).map(|e| &e.state) {
            Some(State::Saving) => (self.lang.tr("Saving…"), false),
            Some(State::Failed(_)) => (self.lang.tr("Couldn't save"), true),
            Some(State::Conflict { .. }) => (self.lang.tr("Changed elsewhere"), true),
            _ => (self.lang.tr("Saved"), false),
        }
    }

    /// The popover of an online character's problem chip (Refused,
    /// Offline with changes waiting): what happened and what to do.
    pub(crate) fn sync_popover(&mut self, ui: &mut egui::Ui, view: u64) {
        let Some(i) = self.views.iter().position(|v| v.ws_id() == view) else { return };
        let ws = crate::theme::ws(ui);
        ui.set_max_width(380.0);
        let doc = self.views[i].doc();
        let refused = doc.refused();
        let waiting = doc.sync_state().map_or(0, |s| s.pending);
        let mut dismiss = false;
        let mut retry = false;
        if !refused.is_empty() {
            ui.label(egui::RichText::new(self.lang.tr("The campaign's server refused these changes; the character is as the server has it:")).size(12.5).color(ws.text));
            for r in refused.iter().take(8) {
                ui.label(egui::RichText::new(format!("• {}: {}", r.description, r.reason)).size(12.0).color(ws.muted));
            }
            ui.add_space(4.0);
            if ui.button(format!("{}  {}", crate::workspace::icons::X, self.lang.tr("Dismiss"))).clicked() {
                dismiss = true;
            }
        } else if waiting > 0 {
            ui.label(egui::RichText::new(self.lang.tr_fmt("Not connected to the campaign's server: your changes ({0}) wait here and go once it is back.", &[&waiting])).size(12.5).color(ws.text));
            ui.add_space(4.0);
            if ui.button(format!("{}  {}", crate::workspace::icons::ARROWS_CLOCKWISE, self.lang.tr("Try again"))).clicked() {
                retry = true;
            }
        }
        if dismiss {
            ui.close();
            self.views[i].doc_mut().dismiss_refused();
        }
        if retry {
            ui.close();
            if let Some(crate::doc::Backend::Player { session, .. }) = self.views[i].doc().backend() {
                session.sync_soon();
            }
        }
    }

    /// The popover of the campaign's Couldn't save chip: why, and Retry.
    pub(crate) fn campaign_doc_popover(&mut self, ui: &mut egui::Ui) {
        let Some(why) = self.gm.as_ref().and_then(|g| g.doc_error().map(str::to_owned)) else { return };
        let ws = crate::theme::ws(ui);
        ui.set_max_width(360.0);
        ui.label(egui::RichText::new(self.lang.tr_fmt("The campaign's last change is kept here but not on its server yet: {0}", &[&why])).size(12.5).color(ws.text));
        ui.add_space(4.0);
        if ui.button(format!("{}  {}", crate::workspace::icons::ARROWS_CLOCKWISE, self.lang.tr("Retry"))).clicked() {
            ui.close();
            if let Some(g) = self.gm.as_mut() {
                g.doc_send_now();
            }
        }
    }

    /// The popover of a problem chip (Changed elsewhere, Couldn't save):
    /// what happened and what can be done.
    pub(crate) fn autosave_popover(&mut self, ui: &mut egui::Ui, view: u64) {
        use crate::autosave::State;
        let Some(state) = self.autosave.get(&view).map(|e| e.state.clone()) else { return };
        let ws = crate::theme::ws(ui);
        ui.set_max_width(360.0);
        let mut open = None;
        let mut folder = None;
        let mut clear = false;
        let mut retry = false;
        match &state {
            State::Conflict { copy, other } => {
                ui.label(egui::RichText::new(self.lang.tr_fmt("{0} was changed by another app, so your changes went to {1}.", &[&shown_name(other), &shown_name(copy)])).size(12.5).color(ws.text));
                ui.add_space(4.0);
                if ui.button(format!("{}  {}", crate::workspace::icons::ARROW_SQUARE_OUT, self.lang.tr("Open the copy on disk"))).on_hover_text(shown_name(other)).clicked() {
                    open = Some(other.clone());
                }
                if ui.button(format!("{}  {}", crate::workspace::icons::FOLDER_OPEN, self.lang.tr("Show in folder"))).clicked() {
                    folder = copy.parent().map(Path::to_path_buf);
                }
                if ui.button(format!("{}  {}", crate::workspace::icons::X, self.lang.tr("Dismiss"))).clicked() {
                    clear = true;
                }
            }
            State::Failed(why) => {
                ui.label(egui::RichText::new(self.lang.tr_fmt("Your changes could not be written: {0}", &[why])).size(12.5).color(ws.text));
                ui.add_space(4.0);
                if ui.button(format!("{}  {}", crate::workspace::icons::ARROWS_CLOCKWISE, self.lang.tr("Retry"))).clicked() {
                    retry = true;
                }
            }
            _ => {}
        }
        if let Some(p) = open {
            ui.close();
            self.open(&p);
        }
        if let Some(d) = folder {
            ui.close();
            if let Err(e) = crate::prefs::open_folder(&d) {
                self.status = Some((format!("Could not open the folder: {e}"), true));
            }
        }
        if clear {
            ui.close();
            if let Some(e) = self.autosave.get_mut(&view) {
                e.state = State::Saved;
            }
        }
        if retry {
            ui.close();
            if let Some(i) = self.views.iter().position(|v| v.ws_id() == view) {
                self.autosave_write(i);
            }
        }
    }

    /// The unsaved-changes dialog's Save on quitting: saves every
    /// modified character (and the campaign), then closes the window.
    pub(crate) fn save_all_and_quit(&mut self) {
        let dirty: Vec<usize> = (0..self.views.len()).filter(|&i| self.views[i].ch().dirty && self.views[i].campaign_member.is_none()).collect();
        let mut started = 0;
        for i in dirty {
            if self.save_then(i, false, Then::Quit) {
                started += 1;
            } else {
                return;
            }
        }
        if started == 0 {
            self.quit_now();
        } else {
            self.io.quitting = true;
        }
    }

    pub(crate) fn quit_now(&mut self) {
        self.allow_close = true;
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Each frame: take what finished on other threads.
    pub(crate) fn poll_io(&mut self) {
        let _s = crate::trace::span("poll background jobs");
        if let Some(files) = bg::take::<Option<Vec<PathBuf>>>("dialog:open") {
            for f in files.unwrap_or_default() {
                self.open(&f);
            }
        }
        if let Some(Some(p)) = bg::take::<Option<PathBuf>>(OPEN_CAMPAIGN) {
            self.open_campaign(&p);
        }
        if let Some(Some(d)) = bg::take::<Option<PathBuf>>("dialog:roster-folder") {
            self.roster_folders.push(d);
            self.rescan_roster();
        }
        if let Some(r) = bg::take::<Vec<chummer_core::roster::Entry>>(ROSTER_SCAN) {
            self.roster = r;
            if std::mem::take(&mut self.io.rescan) {
                // The folders changed while scanning.
                self.rescan_roster();
            }
        }
        // In the order they were opened (tabs keep that order).
        while let Some(path) = self.io.loading.first().cloned() {
            match bg::take::<Result<(Character, Extras, bool), String>>(&load_id(&path)) {
                // The job failed outright.
                None if !bg::busy(&load_id(&path)) => {
                    self.io.loading.remove(0);
                    self.status = Some((format!("Could not open {}", crate::app_io::shown_name(&path)), true));
                }
                None => break,
                Some(r) => {
                    self.io.loading.remove(0);
                    match r {
                        Ok((ch, extras, imported)) => self.loaded(&path, ch, extras, imported),
                        Err(e) => self.status = Some((e, true)),
                    }
                }
            }
        }
        for (view, then) in std::mem::take(&mut self.io.asking) {
            let id = format!("dialog:saveas:{view}");
            match bg::take::<Option<PathBuf>>(&id) {
                None if bg::busy(&id) => self.io.asking.push((view, then)),
                Some(Some(path)) => {
                    // Always a .chumrs (Export writes Chummer5a's formats).
                    let path = if chummer_core::chum5lz::is_chummer_file(&path) { path.with_extension(chumrs::EXTENSION) } else { with_extension(path, chumrs::EXTENSION) };
                    if !self.start_save(view, path, then) && then == Then::Quit {
                        self.io.quitting = false;
                    }
                }
                // Cancelled (or the dialog failed): quitting waits for the
                // user again.
                Some(None) | None => {
                    if then == Then::Quit {
                        self.io.quitting = false;
                    }
                }
            }
        }
        for s in std::mem::take(&mut self.io.saving) {
            let id = format!("save:{}", s.view);
            match bg::take::<std::io::Result<()>>(&id) {
                None if bg::busy(&id) => self.io.saving.push(s),
                None => self.saved(s, Err(std::io::Error::other("the save failed"))),
                Some(r) if s.auto => self.autosaved(s, r),
                Some(r) => self.saved(s, r),
            }
        }
        for id in bg::finished_with("save:authority:") {
            if let Some(Err(e)) = bg::take::<Result<(), String>>(&id) {
                self.status = Some((format!("Could not save the campaign's online state: {e}"), true));
            }
        }
        let status: Vec<String> = bg::finished_with(STATUS);
        for id in status {
            if let Some(Some(st)) = bg::take::<Option<(String, bool)>>(&id) {
                self.status = Some(st);
            }
        }
        if self.io.quitting && self.io.saving.iter().all(|s| s.then != Then::Quit) && self.io.asking.iter().all(|(_, t)| *t != Then::Quit) {
            self.io.quitting = false;
            // Edited while saving: ask again rather than lose the edit.
            let dirty = self.views.iter().any(|v| v.ch().dirty && v.campaign_member.is_none() && !v.doc().is_online());
            if dirty {
                self.pending = Some(crate::Pending::Quit);
            } else {
                self.quit_now();
            }
        }
        bg::keep_painting(&self.ctx);
    }

    fn loaded(&mut self, asked: &Path, ch: Character, extras: Extras, imported: bool) {
        // The file it is now (a Chummer5a file's .chumrs).
        let path = &ch.file.clone().unwrap_or_else(|| asked.to_owned());
        if let Some(i) = self.views.iter().position(|v| v.path().as_deref() == Some(path)) {
            // Opened twice while loading.
            self.active = i;
            self.home = None;
            return;
        }
        let mut v = crate::trace::time("open file (first compute)", || CharacterView::new(ch, &self.engine));
        let guide_in_file = extras.guide.is_some();
        v.doc_mut().set_extras(extras);
        if guide_in_file && v.guided() {
            // Start the guide again from where the file says it was.
            v.set_guided(false);
            v.set_guided(true);
        }
        if let Some(t) = self.io.start_tab {
            v.set_tab(t);
        }
        self.views.push(v);
        self.active = self.views.len() - 1;
        // Files from the command line keep the page `--window` chose.
        if !self.io.startup {
            self.home = None;
        }
        self.remember(path);
        self.status = Some(if imported {
            (self.lang.tr_fmt("Imported {0} as {1}. The Chummer5a file stays as it is; Export writes one again.", &[&shown_name(asked), &shown_name(path)]), false)
        } else if path.as_path() != asked {
            (self.lang.tr_fmt("Opened {0}, imported from {1} earlier", &[&shown_name(path), &shown_name(asked)]), false)
        } else {
            (format!("Opened {}", crate::app_io::shown_name(path)), false)
        });
        if self.io.loading.is_empty() {
            self.io.start_tab = None;
            self.io.startup = false;
        }
    }

    /// An autosave finished: the file as it is now is the app's.
    fn autosaved(&mut self, s: Saving, r: std::io::Result<()>) {
        use crate::autosave::State;
        let idx = self.views.iter().position(|v| v.ws_id() == s.view);
        let e = self.autosave.entry(s.view).or_default();
        match r {
            Ok(()) => {
                e.stamp = crate::autosave::Stamp::of(&s.path);
                if !matches!(e.state, State::Conflict { .. }) {
                    e.state = State::Saved;
                }
                if let Some(i) = idx {
                    let first = self.views[i].path().is_none();
                    self.views[i].doc_saved(&s.path, s.revision);
                    if first {
                        self.remember(&s.path);
                    }
                }
            }
            Err(err) => e.state = State::Failed(err.to_string()),
        }
    }

    fn saved(&mut self, s: Saving, r: std::io::Result<()>) {
        let idx = self.views.iter().position(|v| v.ws_id() == s.view);
        match r {
            Ok(()) => {
                if let Some(i) = idx {
                    self.views[i].doc_saved(&s.path, s.revision);
                }
                self.status = Some((format!("Saved {}", crate::app_io::shown_name(&s.path)), false));
                self.remember(&s.path);
                if let (Then::CloseTab, Some(i)) = (s.then, idx) {
                    self.close_tab(i, true);
                }
            }
            Err(e) => {
                self.status = Some((format!("Could not save {}: {e}", crate::app_io::shown_name(&s.path)), true));
                if s.then == Then::Quit {
                    self.io.quitting = false;
                }
            }
        }
    }

    /// Character Roster → Add folder: the dialog on its own thread, then
    /// a scan.
    pub(crate) fn add_roster_folder(&mut self) {
        bg::dialog(&self.ctx, "dialog:roster-folder", || rfd::FileDialog::new().pick_folder());
    }

    /// Scan the roster folders again (on another thread: a folder may
    /// hold hundreds of characters).
    pub(crate) fn rescan_roster(&mut self) {
        if bg::busy(ROSTER_SCAN) {
            self.io.rescan = true;
            return;
        }
        let folders = self.roster_folders.clone();
        bg::spawn(&self.ctx, ROSTER_SCAN, self.lang.tr("Scanning the character roster…"), move || chummer_core::roster::scan(&folders));
    }

    /// Wait for saves still writing (at exit).
    pub(crate) fn finish_io(&mut self) {
        bg::wait("save:", std::time::Duration::from_secs(120));
        bg::wait(STATUS, std::time::Duration::from_secs(30));
    }
}

// ----- a character into a campaign, and out of one -----

/// Moves `path` into the `archive` folder beside it (a free name there),
/// read-only: the snapshot of a character that moved into a campaign.
pub(crate) fn archive_file(path: &Path) -> std::io::Result<PathBuf> {
    let dir = path.parent().unwrap_or(Path::new(".")).join("archive");
    std::fs::create_dir_all(&dir)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Character".into());
    let ext = path.extension().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| chumrs::EXTENSION.into());
    let to = chummer_core::paths::free_name(&dir, &stem, &ext);
    std::fs::rename(path, &to)?;
    let mut perm = std::fs::metadata(&to)?.permissions();
    perm.set_readonly(true);
    std::fs::set_permissions(&to, perm)?;
    Ok(to)
}

impl App {
    /// The Move to campaign dialog: the campaigns the character can go
    /// to (the campaign open here, the campaigns joined as a player).
    pub(crate) fn move_dialog(&mut self, ctx: &egui::Context) {
        let Some(view) = self.ws.move_form else { return };
        let Some(i) = self.views.iter().position(|v| v.ws_id() == view) else {
            self.ws.move_form = None;
            return;
        };
        let name = self.views[i].ch().display_name();
        let gm = self.gm.as_ref().filter(|g| g.doc_mode()).map(|g| g.campaign.name.clone());
        let joined: Vec<(usize, String)> = self.online.joined.iter().enumerate().filter(|(_, c)| !c.gm).map(|(n, c)| (n, c.name())).collect();
        let mut pick: Option<Option<usize>> = None;
        let mut close = false;
        dialog::modal(ctx, "move_to_campaign", 460.0, |ui| {
            dialog::heading(ui, &self.lang.tr_fmt("Move {0} to a campaign", &[&name]));
            ui.label(self.lang.tr("The campaign's server keeps it from then on (with its history). Its file goes to the archive folder beside it, as it is now."));
            ui.add_space(4.0);
            if let Some(g) = &gm {
                if ui.button(format!("{}  {}", crate::workspace::icons::USERS_THREE, self.lang.tr_fmt("{0} (your campaign)", &[g]))).clicked() {
                    pick = Some(None);
                }
            }
            for (n, c) in &joined {
                if ui.button(format!("{}  {c}", crate::workspace::icons::USERS_THREE)).clicked() {
                    pick = Some(Some(*n));
                }
            }
            if gm.is_none() && joined.is_empty() {
                ui.label(egui::RichText::new(self.lang.tr("No campaign to move it to: open your campaign, or join one.")).color(crate::theme::ws(ui).muted));
            }
            dialog::buttons(ui, |ui| {
                if ui.button(self.lang.tr("Cancel")).clicked() {
                    close = true;
                }
            });
        });
        if close {
            self.ws.move_form = None;
        }
        let Some(to) = pick else { return };
        self.ws.move_form = None;
        // Written first: the archive keeps it as it is now.
        self.autosave_flush(Some(i));
        let ch = self.views[i].ch().clone();
        let path = self.views[i].path();
        match to {
            Some(n) => {
                self.bring_to(n, &ch);
                if let (Some(p), Some(to)) = (path, self.ws.open_on_arrival.clone()) {
                    self.ws.archive_on_arrival = Some((view, p, to));
                }
            }
            None => {
                let engine = self.engine.clone();
                let Some(g) = self.gm.as_mut() else { return };
                let id = g.add_member(chummer_core::campaign::Member::embedded(chummer_core::campaign::MemberKind::Character, &ch), ch.clone(), &engine);
                match path {
                    Some(p) => self.finish_move(view, &p),
                    None => {
                        if let Some(i) = self.views.iter().position(|v| v.ws_id() == view) {
                            self.close_tab(i, true);
                        }
                    }
                }
                self.status = Some((self.lang.tr_fmt("{0} is in the campaign now.", &[&ch.display_name()]), false));
                let _ = id;
            }
        }
    }

    /// A move into a campaign arrived: the local tab closes and its file
    /// goes to the archive.
    pub(crate) fn finish_move(&mut self, view: u64, path: &Path) {
        if let Some(i) = self.views.iter().position(|v| v.ws_id() == view) {
            self.close_tab(i, true);
        }
        self.autosave.remove(&view);
        match archive_file(path) {
            Ok(to) => self.status = Some((self.lang.tr_fmt("Moved to the campaign; its file is in {0}", &[&shown_name(&to)]), false)),
            Err(e) => self.status = Some((self.lang.tr_fmt("Moved to the campaign, but its file could not go to the archive: {0}", &[&e.to_string()]), true)),
        }
    }

    /// Make a local copy of a campaign's character: a new file in the
    /// library, as the server has it now, opened in a tab of its own.
    pub(crate) fn local_copy(&mut self, idx: usize) {
        let Some(v) = self.views.get(idx) else { return };
        let mut ch = v.ch().clone();
        ch.file = None;
        ch.dirty = false;
        let Some(lib) = chummer_core::paths::library_dir() else {
            self.status = Some((self.lang.tr("No folder for your characters"), true));
            return;
        };
        let name = ch.display_name();
        let stem: String = name.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
        let stem = if stem.trim().is_empty() { "Character".to_owned() } else { format!("{} (copy)", stem.trim()) };
        let r = std::fs::create_dir_all(&lib).map_err(|e| e.to_string()).and_then(|()| {
            let p = chummer_core::paths::free_name(&lib, &stem, chumrs::EXTENSION);
            self.engine.save(&mut ch, &p).map(|()| p).map_err(|e| e.to_string())
        });
        match r {
            Ok(p) => {
                self.open(&p);
                self.status = Some((self.lang.tr_fmt("A local copy: {0}", &[&shown_name(&p)]), false));
            }
            Err(e) => self.status = Some((self.lang.tr_fmt("Could not make a local copy: {0}", &[&e]), true)),
        }
    }
}

// ----- a campaign's backup -----

impl App {
    /// Export the campaign…: everything its server keeps, in one file
    /// (picked on another thread). Open Campaign brings it back.
    pub(crate) fn export_campaign(&mut self) {
        let Some(gm) = self.gm.as_ref() else { return };
        let Ok(id) = gm.campaign.id.to_string().parse::<chummer_net::invite::CampaignId>() else { return };
        let name = gm.campaign.name.clone();
        // What is still on its way goes first.
        gm.flush_for_export(&self.online.handle());
        let host = if gm.hosted.is_some() { self.online.host(&self.engine).ok().map(|h| h.server().clone()) } else { None };
        let remote = match (host.is_none(), gm.campaign.server.as_ref()) {
            (true, Some(s)) => match s.url.parse().map_err(|e| format!("{e}")).and_then(|u| self.online.connect_job(u)) {
                Ok(c) => Some(c),
                Err(e) => {
                    self.status = Some((e, true));
                    return;
                }
            },
            _ => None,
        };
        let rt = self.online.handle();
        let stem: String = name.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect();
        bg::spawn(&self.ctx, EXPORT_CAMPAIGN, self.lang.tr("Exporting the campaign…"), move || -> Option<(String, bool)> {
            let files: Result<Vec<(String, Vec<u8>)>, String> = match (host, remote) {
                (Some(h), _) => h.export_campaign(&id),
                (None, Some(connect)) => rt.block_on(async move {
                    let c = connect.await?;
                    let mut files = Vec::new();
                    for part in 0.. {
                        match c.server_request(chummer_net::wire::ServerRequest::ExportCampaign { id, part }).await {
                            Ok(chummer_net::wire::ServerReply::CampaignFiles { files: f, more }) => {
                                files.extend(f);
                                if !more {
                                    break;
                                }
                            }
                            Ok(_) => return Err("the server answered something else".to_owned()),
                            Err(chummer_net::NetError::Remote(e)) => return Err(e),
                            Err(e) => return Err(format!("the server did not give the campaign ({e}); it may be an older version: update it")),
                        }
                    }
                    Ok(files)
                }),
                _ => Err("the campaign is on no server".into()),
            };
            let files = match files {
                Ok(f) => f,
                Err(e) => return Some((format!("Could not export the campaign: {e}"), true)),
            };
            let out = rfd::FileDialog::new().add_filter("Campaign backup", &[BACKUP_EXTENSION]).set_file_name(format!("{stem}.{BACKUP_EXTENSION}")).save_file()?;
            let out = with_extension(out, BACKUP_EXTENSION);
            let b = chummer_sync::archive::Backup { campaign: id.to_string(), name, made: chummer_core::campaign::now_ms(), files };
            Some(match chummer_core::container::atomic_write(&out, &b.to_bytes()) {
                Ok(()) => (format!("Exported to {}", shown_name(&out)), false),
                Err(e) => (format!("Could not write {}: {e}", shown_name(&out)), true),
            })
        });
    }

    /// The export's answer (each frame).
    pub(crate) fn export_campaign_done(&mut self) {
        if let Some(Some(s)) = bg::take::<Option<(String, bool)>>(EXPORT_CAMPAIGN) {
            self.status = Some(s);
        }
    }

    /// A campaign's backup opened: it comes back on the server in this app
    /// (opened as it was when exported). One the server here has already
    /// just opens.
    pub(crate) fn restore_campaign(&mut self, path: &Path) -> Result<Option<PathBuf>, String> {
        let b = chummer_sync::archive::Backup::from_bytes(&std::fs::read(path).map_err(|e| e.to_string())?)?;
        let id: chummer_net::invite::CampaignId = b.campaign.parse().map_err(|e| format!("{e}"))?;
        // The campaign is here, or on its server: asked (a copy beside it,
        // or in its place).
        let remote = crate::gm_screen::campaign_doc::record(&b.campaign).and_then(|r| r.server);
        let here = self.online.host(&self.engine)?.server().campaign(&id).is_some();
        if remote.is_some() || here {
            self.ws.restore_ask = Some(crate::workspace::RestoreAsk { backup: path.to_owned(), name: b.name.clone(), remote, sure: false });
            return Ok(None);
        }
        let host = self.online.host(&self.engine)?;
        host.server().import_campaign(&id, &b.files).map_err(|e| format!("Could not bring the campaign back: {e}"))?;
        restored_file(&b.campaign, &b.name).map(Some)
    }

    /// The question when a backup's campaign exists: Restore as a copy
    /// (a new campaign beside it; the default) or Replace (the campaign
    /// as it is now goes to its server's deleted/ folder; on another
    /// server only from its GM device, asked twice).
    pub(crate) fn restore_dialog(&mut self, ctx: &egui::Context) {
        let Some(ask) = self.ws.restore_ask.clone() else { return };
        let mut choice: Option<bool> = None;
        let mut cancel = false;
        let mut sure = ask.sure;
        dialog::modal(ctx, "restore_campaign", 480.0, |ui| {
            dialog::heading(ui, &self.lang.tr_fmt("Bring back {0}", &[&ask.name]));
            let where_ = match &ask.remote {
                Some(s) => self.lang.tr_fmt("{0} runs on {1}.", &[&ask.name, &s.url]),
                None => self.lang.tr_fmt("{0} is on this computer.", &[&ask.name]),
            };
            ui.label(format!("{where_} {}", self.lang.tr("The backup can come back as a copy beside it, or in its place.")));
            dialog::buttons(ui, |ui| {
                if dialog::button(ui, &self.lang.tr("Restore as a copy"), true).clicked() {
                    choice = Some(false);
                }
                let replace = if sure { self.lang.tr("Replace it: click again") } else { self.lang.tr("Replace…") };
                if dialog::button(ui, &replace, false).on_hover_text(self.lang.tr("The campaign as it is now goes to its server's deleted folder")).clicked() {
                    if sure {
                        choice = Some(true);
                    } else {
                        sure = true;
                    }
                }
                if dialog::button(ui, &self.lang.tr("Cancel"), false).clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(a) = self.ws.restore_ask.as_mut() {
            a.sure = sure;
        }
        if cancel {
            self.ws.restore_ask = None;
        }
        let Some(replace) = choice else { return };
        self.ws.restore_ask = None;
        let r = if replace { self.restore_replace(&ask) } else { self.restore_copy(&ask) };
        match r {
            Ok(Some(file)) => self.open_campaign(&file),
            Ok(None) => {}
            Err(e) => self.status = Some((e, true)),
        }
    }

    fn restore_copy(&mut self, ask: &crate::workspace::RestoreAsk) -> Result<Option<PathBuf>, String> {
        let b = chummer_sync::archive::Backup::from_bytes(&std::fs::read(&ask.backup).map_err(|e| e.to_string())?)?;
        let day: String = chummer_core::chargen::iso_from_unix(chummer_core::campaign::now_ms() / 1000).chars().take(10).collect();
        let name = format!("{} (restored {day})", b.name);
        let new = chummer_core::campaign::CampaignId::random();
        let id: chummer_net::invite::CampaignId = new.to_string().parse().map_err(|e| format!("{e}"))?;
        self.online.host(&self.engine)?.server().import_campaign_as(&id, &name, &b.files).map_err(|e| format!("Could not bring the campaign back: {e}"))?;
        let file = restored_file(&new.to_string(), &name)?;
        self.ws.rename_restored = Some((new, name));
        Ok(Some(file))
    }

    fn restore_replace(&mut self, ask: &crate::workspace::RestoreAsk) -> Result<Option<PathBuf>, String> {
        let b = chummer_sync::archive::Backup::from_bytes(&std::fs::read(&ask.backup).map_err(|e| e.to_string())?)?;
        let id: chummer_net::invite::CampaignId = b.campaign.parse().map_err(|e| format!("{e}"))?;
        // Not open while it is replaced; what it kept here goes too.
        if self.gm.as_ref().is_some_and(|g| g.campaign.id.to_string() == b.campaign) {
            self.close_campaign(true);
        }
        let key = crate::gm_screen::campaign_doc::kept_key(&b.campaign, ask.remote.as_ref().map(|s| s.url.as_str()));
        crate::gm_screen::campaign_doc::forget_kept(&key);
        // The GM's copy of the campaign (newer versions, changes not sent):
        // it starts again from the campaign put back.
        self.online.forget_copy(&b.campaign);
        match &ask.remote {
            None => {
                let host = self.online.host(&self.engine)?;
                host.server().replace_campaign(&id, &b.files).map_err(|e| format!("Could not bring the campaign back: {e}"))?;
                restored_file(&b.campaign, &b.name).map(Some)
            }
            Some(s) => {
                let url: chummer_net::invite::ServerUrl = s.url.parse().map_err(|e| format!("{e}"))?;
                let connect = self.online.connect_job(url.clone())?;
                let rt = self.online.handle();
                let files = b.files;
                rt.block_on(async move {
                    let c = connect.await?;
                    if !c.is_admin() {
                        return Err(format!("Only the GM device of {} can replace the campaign there.", url.host()));
                    }
                    // (The campaign there goes only once this one is checked.)
                    let parts = chummer_sync::archive::parts(files);
                    let n = parts.len();
                    for (i, files) in parts.into_iter().enumerate() {
                        c.server_request(chummer_net::wire::ServerRequest::ImportCampaign { id, part: i as u32, files, done: i + 1 == n, replace: true }).await.map_err(|e| e.to_string())?;
                    }
                    Ok::<(), String>(())
                })?;
                restored_file(&b.campaign, &b.name).map(Some)
            }
        }
    }
}

/// The file a restored campaign opens from: the one it came from, else a
/// new one naming it (its content is the server's).
fn restored_file(campaign: &str, name: &str) -> Result<PathBuf, String> {
    if let Some(f) = crate::gm_screen::campaign_doc::record(campaign).map(|r| PathBuf::from(r.file)).filter(|f| f.is_file()) {
        return Ok(f);
    }
    let file = crate::gm_screen::campaign_file_for(name)?;
    let mut c = chummer_core::campaign::Campaign::new(name);
    c.id = campaign.parse().map_err(|_| "the backup's campaign id is not valid".to_owned())?;
    c.save(&file).map_err(|e| e.to_string())?;
    if crate::gm_screen::campaign_doc::record(campaign).is_none() {
        crate::gm_screen::campaign_doc::note_runs(campaign, Some(&file), None);
    }
    Ok(file)
}

impl App {
    /// Changes no server has taken yet, where it cannot be reached now
    /// (kept here: they go the next time it connects).
    pub(crate) fn unsent(&self) -> usize {
        let mut n = 0;
        for c in &self.online.joined {
            if c.session.is_online() {
                continue;
            }
            if let Some(r) = c.session.try_replica() {
                n += r.characters().map(|id| r.outbox(id).len()).sum::<usize>();
            }
        }
        if let Some(g) = &self.gm {
            if g.doc_unsent() {
                n += 1;
            }
        }
        n
    }
}

impl App {
    /// An older campaign file's server being asked: "Checking <host>…",
    /// with Open locally instead; this device not an admin there: Import
    /// a local copy (a campaign of its own here). The answer opens it.
    pub(crate) fn server_check_dialog(&mut self, ctx: &egui::Context) {
        let Some(st) = self.ws.server_check.clone() else { return };
        if st.answer.is_some() {
            return;
        }
        if let Some(c) = bg::take::<crate::gm_screen::online::ServerCheck>(&st.job) {
            use crate::gm_screen::online::ServerCheck;
            let answer = match c {
                ServerCheck::Has | ServerCheck::Unreachable => Some(false),
                ServerCheck::Lacks => Some(true),
                ServerCheck::NotAdmin => None,
            };
            if let Some(s) = self.ws.server_check.as_mut() {
                s.not_admin = c == ServerCheck::NotAdmin;
                s.answer = answer;
            }
            if answer.is_some() {
                self.open_campaign(&st.path);
            }
            return;
        }
        let mut local = false;
        let mut cancel = false;
        dialog::modal(ctx, "campaign_server_check", 460.0, |ui| {
            if st.not_admin {
                dialog::heading(ui, &self.lang.tr_fmt("{0} does not let this device in", &[&st.host]));
                ui.label(self.lang.tr("This campaign runs there, but this device is not one of that server's admins (add it in Online Settings with the server's setup key). You can import a local copy instead: a campaign of its own on this computer, separate from the one there."));
                dialog::buttons(ui, |ui| {
                    if dialog::button(ui, &self.lang.tr("Import a local copy"), false).clicked() {
                        local = true;
                    }
                    if dialog::button(ui, &self.lang.tr("Cancel"), true).clicked() {
                        cancel = true;
                    }
                });
            } else {
                dialog::heading(ui, &self.lang.tr_fmt("Checking {0}…", &[&st.host]));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(self.lang.tr("The campaign's file names this server: it opens there when the server has it."));
                });
                dialog::buttons(ui, |ui| {
                    if dialog::button(ui, &self.lang.tr("Open locally instead"), false).on_hover_text(self.lang.tr("A campaign of its own on this computer, separate from the one there")).clicked() {
                        local = true;
                    }
                    if dialog::button(ui, &self.lang.tr("Cancel"), false).clicked() {
                        cancel = true;
                    }
                });
            }
        });
        if cancel {
            self.ws.server_check = None;
        } else if local {
            if let Some(s) = self.ws.server_check.as_mut() {
                s.answer = Some(true);
            }
            self.open_campaign(&st.path);
        }
    }
}
