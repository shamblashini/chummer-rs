//! The app's comfort and safety features, hooked into `main.rs` with
//! one-line calls: crash recovery and autosave ([`crate::safety`]),
//! backups ([`crate::backups`]), the first-start setup
//! ([`crate::setup_ui`]), the translation notice
//! ([`crate::lang_notice`]) and the preferences ([`crate::prefs`], shown on
//! the Settings page).

use eframe::egui;

use crate::prefs::{self, Prefs};
use crate::App;

/// Their state in the app.
#[derive(Default)]
pub struct Ux {
    pub prefs: Prefs,
    pub safety: crate::safety::Safety,
    pub setup: Option<crate::setup_ui::Setup>,
    /// The language whose translation notice is showing.
    pub notice: Option<String>,
    pub restore: crate::backups::RestoreWindow,
    /// The Settings page's search and transitions.
    pub page: crate::settings_page::PageState,
}

impl App {
    /// At start (from `App::new`): preferences, the recovery scan and,
    /// on the very first start, the setup. `ran_before`: an earlier run
    /// saved app state; `look_from_command_line`: `--theme`.
    pub(crate) fn ux_start(&mut self, ran_before: bool, look_from_command_line: bool) {
        self.ux.prefs = Prefs::load();
        self.safety_start();
        let gui_ini = crate::theme::config_path().and_then(|p| std::fs::read_to_string(p).ok());
        if crate::setup_ui::should_show(gui_ini.as_deref(), ran_before, look_from_command_line) {
            self.open_setup();
        }
    }

    /// Each frame, after the layout and windows.
    pub(crate) fn ux_frame(&mut self, ctx: &egui::Context) {
        self.safety_frame(ctx);
        self.restore_window(ctx);
        self.notice_window(ctx);
        self.setup_window(ctx);
    }

    /// A clean exit.
    pub(crate) fn ux_exit(&mut self) {
        self.safety_exit();
    }

    /// Open a folder in the file manager (created first); errors go to
    /// the status line.
    pub(crate) fn open_folder(&mut self, dir: Option<std::path::PathBuf>) {
        let Some(dir) = dir else {
            self.status = Some((self.lang.tr("No home folder found"), true));
            return;
        };
        if let Err(e) = prefs::open_folder(&dir) {
            self.status = Some((format!("Could not open {}: {e}", crate::app_io::shown_name(&dir)), true));
        }
    }

    /// The user data folder in the file manager.
    pub(crate) fn open_user_data_folder(&mut self) {
        self.open_folder(chummer_core::paths::data_root());
    }

    /// The crash logs' folder in the file manager.
    pub(crate) fn show_crash_logs(&mut self) {
        self.open_folder(chummer_core::paths::user_dir(chummer_core::paths::UserDir::Crashes));
    }
}
