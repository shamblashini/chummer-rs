//! App preferences kept in gui.ini next to the appearance (see
//! [`crate::theme::config_path`]), and the Tools → Preferences window
//! (with the Folders list: where the user's files live).
//!
//! Keys added here:
//!
//! * `setup_done=true` — the first-start setup ran (or was skipped).
//! * `check_updates=true|false` — whether the updater may look for new
//!   versions (read by the updater; on unless turned off).
//! * `backup_count=5` — previous versions kept per file on save; 0 keeps
//!   none.
//! * `catalog_side=right|left`, `catalog_open=demand|always` — where the
//!   catalog is on item pages and how it opens ([`Catalog`]).
//! * `translation_notice_seen=de-de,fr-fr` — languages whose
//!   incomplete-translation notice was dismissed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use chummer_core::paths;
use eframe::egui;

use crate::theme;

pub const SETUP_DONE: &str = "setup_done";
pub const CHECK_UPDATES: &str = "check_updates";
pub const BACKUP_COUNT: &str = "backup_count";
pub const NOTICE_SEEN: &str = "translation_notice_seen";
/// `chummer_export_notice_seen=true`: the notice before an export to
/// Chummer5a's format was dismissed with "Don't show this again".
pub const EXPORT_NOTICE_SEEN: &str = "chummer_export_notice_seen";

pub const CATALOG_SIDE: &str = "catalog_side";
pub const CATALOG_OPEN: &str = "catalog_open";

pub const DEFAULT_BACKUP_COUNT: usize = 5;

/// The backups kept per file, for save jobs on other threads.
static BACKUPS: AtomicUsize = AtomicUsize::new(DEFAULT_BACKUP_COUNT);

/// The number of backups to keep per file (save threads read it).
pub fn backup_count() -> usize {
    BACKUPS.load(Ordering::Relaxed)
}

/// Whether the updater may check for new versions (`check_updates=`;
/// on unless it says false). For the updater (`update.rs`).
#[allow(dead_code)]
pub fn check_updates() -> bool {
    parse_bool(theme::load_value(CHECK_UPDATES).as_deref(), true)
}

fn parse_bool(v: Option<&str>, default: bool) -> bool {
    match v.map(str::trim) {
        Some("true" | "1" | "yes" | "on") => true,
        Some("false" | "0" | "no" | "off") => false,
        _ => default,
    }
}

/// Where the catalog is and how it opens. Read from gui.ini once and kept
/// in egui's memory, where the item pages find it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Catalog {
    /// On the left of the list (else on its right).
    pub left: bool,
    /// Open by itself on item pages (else from its strip).
    pub always: bool,
}

impl Catalog {
    fn from_config(text: &str) -> Catalog {
        let is = |k: &str, v: &str| theme::config_get(text, k).is_some_and(|x| x == v);
        Catalog { left: is(CATALOG_SIDE, "left"), always: is(CATALOG_OPEN, "always") }
    }

    fn to_config(self, text: &str) -> String {
        let s = theme::config_set(text, CATALOG_SIDE, if self.left { "left" } else { "right" });
        theme::config_set(&s, CATALOG_OPEN, if self.always { "always" } else { "demand" })
    }

    pub fn get(ctx: &egui::Context) -> Catalog {
        let id = egui::Id::new("catalog_prefs");
        if let Some(c) = ctx.data(|d| d.get_temp(id)) {
            return c;
        }
        // (Tests start with the defaults: gui.ini is shared.)
        let text = if cfg!(test) { None } else { theme::config_path().and_then(|p| std::fs::read_to_string(p).ok()) };
        let c = Catalog::from_config(&text.unwrap_or_default());
        ctx.data_mut(|d| d.insert_temp(id, c));
        c
    }

    /// Use these from now on, and keep them in gui.ini.
    pub fn set(self, ctx: &egui::Context) -> std::io::Result<()> {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("catalog_prefs"), self));
        if cfg!(test) {
            return Ok(());
        }
        write_config(|old| self.to_config(old))
    }
}

/// Change gui.ini (keeping its other lines).
fn write_config(change: impl FnOnce(&str) -> String) -> std::io::Result<()> {
    let Some(path) = theme::config_path() else { return Ok(()) };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, change(&old))
}

/// The preferences, read from gui.ini once and kept in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prefs {
    pub backup_count: usize,
    pub check_updates: bool,
    pub notice_seen: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { backup_count: DEFAULT_BACKUP_COUNT, check_updates: true, notice_seen: Vec::new() }
    }
}

impl Prefs {
    /// The preferences in a gui.ini text (defaults for missing keys).
    pub fn from_config(text: &str) -> Prefs {
        let d = Prefs::default();
        let get = |k: &str| theme::config_get(text, k);
        Prefs {
            backup_count: get(BACKUP_COUNT).and_then(|v| v.parse().ok()).map_or(d.backup_count, |n: usize| n.min(100)),
            check_updates: parse_bool(get(CHECK_UPDATES).as_deref(), true),
            notice_seen: get(NOTICE_SEEN).map(|v| v.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()).unwrap_or_default(),
        }
    }

    /// `text` with these preferences set; other lines are kept.
    pub fn to_config(&self, text: &str) -> String {
        let s = theme::config_set(text, BACKUP_COUNT, &self.backup_count.to_string());
        let s = theme::config_set(&s, CHECK_UPDATES, if self.check_updates { "true" } else { "false" });
        theme::config_set(&s, NOTICE_SEEN, &self.notice_seen.join(","))
    }

    pub fn load() -> Prefs {
        let p = Prefs::from_config(&theme::config_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default());
        p.publish();
        p
    }

    /// Write to gui.ini (keeping its other lines).
    pub fn save(&self) -> std::io::Result<()> {
        self.publish();
        write_config(|old| self.to_config(old))
    }

    /// Make the values other threads read current.
    fn publish(&self) {
        BACKUPS.store(self.backup_count, Ordering::Relaxed);
    }
}

/// The folders listed under Settings → Files & backups: the user data root,
/// the config root when it is elsewhere (Linux), then each user folder.
pub fn folder_list(lang: &chummer_core::lang::Language) -> Vec<(String, PathBuf)> {
    let Some(roots) = paths::Roots::current() else { return Vec::new() };
    let mut out = vec![(lang.tr("User data"), roots.data.clone())];
    if roots.config != roots.data {
        out.push((lang.tr("Configuration"), roots.config.clone()));
    }
    out.extend(paths::UserDir::ALL.into_iter().map(|d| (lang.tr(d.label()), roots.dir(d))));
    out
}

/// An "Open folder" button (a Workspace button in the Workspace layout).
pub fn open_button(ui: &mut egui::Ui, lang: &chummer_core::lang::Language, text: &str) -> egui::Response {
    crate::workspace::widgets::button(ui, Some(crate::workspace::icons::FOLDER_OPEN), &lang.tr(text), crate::workspace::widgets::Look::Secondary, 24.0)
}

/// A "Copy path" button; copies `dir` to the clipboard.
fn copy_button(ui: &mut egui::Ui, lang: &chummer_core::lang::Language, dir: &Path) {
    let r = crate::workspace::widgets::button(ui, Some(crate::workspace::icons::COPY), &lang.tr("Copy path"), crate::workspace::widgets::Look::Ghost, 24.0);
    if r.clicked() {
        ui.ctx().copy_text(dir.display().to_string());
    }
}

/// Settings → Files & backups: each folder with its path, Open and Copy
/// path.
pub(crate) fn folders_ui(ui: &mut egui::Ui, lang: &chummer_core::lang::Language) -> Option<PathBuf> {
    use crate::workspace::{icons, widgets};
    let mut open = None;
    ui.add_space(8.0);
    ui.label(widgets::overline(&lang.tr("Folders"), &theme::ws(ui)));
    ui.weak(lang.tr("Your own files live here; nothing in the program's folder needs editing."));
    ui.add_space(4.0);
    let list = folder_list(lang);
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::FontId::monospace(egui::TextStyle::Small.resolve(ui.style()).size);
    // Name, path (what is left of the width, "…" when it is longer), buttons.
    let name_w = list.iter().map(|(l, _)| widgets::text_width(ui, l, &body)).fold(0.0, f32::max).ceil();
    let open_w = widgets::button_width(ui, Some(icons::FOLDER_OPEN), &lang.tr("Open"), 24.0).ceil();
    let copy_w = widgets::button_width(ui, Some(icons::COPY), &lang.tr("Copy path"), 24.0).ceil();
    for (label, dir) in list {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let path_w = (ui.available_width() - name_w - open_w - copy_w - 3.0 * 12.0).max(60.0);
            widgets::cell(ui, name_w, 24.0, |ui| ui.label(label));
            let path = dir.display().to_string();
            widgets::cell(ui, path_w, 24.0, |ui| {
                let shown = widgets::fit_text(ui, &path, &small, path_w);
                ui.label(egui::RichText::new(shown).font(small.clone())).on_hover_text(&path);
            });
            if open_button(ui, lang, "Open").clicked() {
                open = Some(dir.clone());
            }
            copy_button(ui, lang, &dir);
        });
    }
    open
}

/// Open a folder in the desktop's file manager (without waiting).
pub fn open_folder(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(dir).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_round_trip() {
        let p = Prefs::from_config("");
        assert_eq!(p, Prefs::default());
        assert_eq!((p.backup_count, p.check_updates), (5, true));
        let p = Prefs { backup_count: 0, check_updates: false, notice_seen: vec!["de-de".into(), "fr-fr".into()] };
        let text = p.to_config("theme=classic\n");
        assert!(text.starts_with("theme=classic\n"));
        assert!(text.contains("check_updates=false\n"));
        assert_eq!(Prefs::from_config(&text), p);
        for left in [false, true] {
            for always in [false, true] {
                let c = Catalog { left, always };
                assert_eq!(Catalog::from_config(&c.to_config(&text)), c);
            }
        }
        // Out-of-range and broken values.
        let q = Prefs::from_config("autosave_minutes=9999\nbackup_count=x\ncheck_updates=maybe\n");
        assert_eq!((q.backup_count, q.check_updates), (5, true));
    }
}
