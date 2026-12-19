//! Local characters are stored as they change: no Save. A change is
//! written to the character's `.chumrs` once nothing changed for a moment
//! ([`DEBOUNCE`]), at once when the window loses focus, and before its tab
//! closes or the app quits. Writes are atomic (`chumrs::write`).
//!
//! The file may change behind the app's back: another install of the app
//! (stable, delta and dev side by side), a sync tool. Before each write
//! the file's size and time are compared with what the app last read or
//! wrote ([`Stamp`]); when they differ the app never writes over it: the
//! character is written to `<name> (conflict <time>).chumrs` beside it and
//! goes on in that file, and the header chip says so.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Seconds without a change before a change is written.
pub const DEBOUNCE: f64 = 0.8;

/// Minutes between two backups of the same file (`crate::backups`): a
/// write a second does not make a backup a second.
pub const BACKUP_EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// A file as the app last read or wrote it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub modified: SystemTime,
    pub len: u64,
}

impl Stamp {
    /// The file's stamp now (`None`: no such file).
    pub fn of(path: &Path) -> Option<Stamp> {
        let m = std::fs::metadata(path).ok()?;
        Some(Stamp { modified: m.modified().ok()?, len: m.len() })
    }
}

/// Whether writing to `path` would write over a change made elsewhere:
/// the file is there and is not as `known` says (a file the app never
/// read is not guarded).
pub fn changed_elsewhere(path: &Path, known: Option<Stamp>) -> bool {
    match (known, Stamp::of(path)) {
        (Some(k), Some(now)) => k != now,
        _ => false,
    }
}

/// Where a character goes when its file changed elsewhere:
/// `<stem> (conflict <date> <time>).chumrs` beside it (UTC; a free name).
pub fn conflict_path(path: &Path, now_ms: i64) -> PathBuf {
    let dir = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // "2026-12-19T14:05:09" → "2026-12-19 1405".
    let iso = chummer_core::chargen::iso_from_unix(now_ms.div_euclid(1000));
    let when = format!("{} {}", iso.get(0..10).unwrap_or(""), iso.get(11..16).unwrap_or("").replace(':', ""));
    let stem = format!("{stem} (conflict {when})");
    chummer_core::paths::free_name(&dir, &stem, chummer_core::chumrs::EXTENSION)
}

/// How a character's file stands (the header chip).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Saved,
    Saving,
    /// The last write failed: why.
    Failed(String),
    /// The file changed elsewhere: the character went on in `copy`;
    /// `other` is the file as the other app left it.
    Conflict { copy: PathBuf, other: PathBuf },
}

/// One character's autosave.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// `Doc::revision` last seen, and when it moved (app time, seconds).
    pub seen: u64,
    pub changed_at: f64,
    /// The file as last read or written.
    pub stamp: Option<Stamp>,
    pub state: State,
    /// Write now (the window lost focus), not after the pause.
    pub now: bool,
    /// When this file's last backup was made.
    pub backed_up: Option<std::time::Instant>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changed_elsewhere_is_not_written_over() {
        let dir = std::env::temp_dir().join(format!("autosave-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Munin.chumrs");
        std::fs::write(&p, b"one").unwrap();
        let known = Stamp::of(&p);
        assert!(!changed_elsewhere(&p, known));
        assert!(!changed_elsewhere(&p, None), "never read: not guarded");
        std::fs::write(&p, b"another app").unwrap();
        assert!(changed_elsewhere(&p, known), "a different size");
        let c = conflict_path(&p, 1_766_150_000_000);
        assert!(c.file_name().unwrap().to_string_lossy().starts_with("Munin (conflict "));
        assert_eq!(c.extension().unwrap(), "chumrs");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
