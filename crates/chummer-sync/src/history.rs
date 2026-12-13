//! Every change to every character, kept by the server for good: the
//! authority keeps only the last [`crate::authority::LOG_WINDOW`] in
//! memory (for pushes and reverts), the history keeps all of them, so a
//! character can be looked back on and set back to any version.
//!
//! Per character, in `<campaign>/history/`:
//! - `<id>.log`: every log entry, appended in version order (a u32 length,
//!   then postcard), written with the journal before the change is
//!   acknowledged (by [`crate::hub`]);
//! - `<id>.<version>.snap`: the character at that version, written when a
//!   character joins and then every [`SNAPSHOT_EVERY`] versions, so going
//!   back replays at most that many entries.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use chummer_core::character::Character;
use chummer_core::command;
use chummer_core::engine::Engine;

use crate::msg::{CharacterId, Entry};

/// A snapshot every this many versions.
pub const SNAPSHOT_EVERY: u64 = 100;

/// A character's file name part: its id with anything but letters,
/// digits, `-` and `_` replaced (ids are hex or GUIDs, so nothing is).
fn stem(id: &CharacterId) -> String {
    id.0.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// The history of one campaign's characters.
#[derive(Debug, Clone)]
pub struct History {
    dir: PathBuf,
}

impl History {
    pub fn new(dir: PathBuf) -> History {
        History { dir }
    }

    fn log_path(&self, id: &CharacterId) -> PathBuf {
        self.dir.join(format!("{}.log", stem(id)))
    }

    /// Appends entries (oldest first) and syncs.
    pub fn append(&self, entries: &[(CharacterId, Entry)]) -> io::Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.dir)?;
        let mut by_char: std::collections::BTreeMap<&CharacterId, Vec<&Entry>> = Default::default();
        for (id, e) in entries {
            by_char.entry(id).or_default().push(e);
        }
        for (id, list) in by_char {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(self.log_path(id))?;
            let mut buf = Vec::new();
            for e in list {
                let bytes = postcard::to_stdvec(e).map_err(io::Error::other)?;
                buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                buf.extend_from_slice(&bytes);
            }
            f.write_all(&buf)?;
            f.sync_data()?;
        }
        Ok(())
    }

    /// Every entry of `id`, oldest first (a damaged tail is ignored).
    pub fn entries(&self, id: &CharacterId) -> Vec<Entry> {
        let mut out = Vec::new();
        let Ok(mut f) = std::fs::File::open(self.log_path(id)) else { return out };
        let mut bytes = Vec::new();
        if f.read_to_end(&mut bytes).is_err() {
            return out;
        }
        let mut at = 0;
        while at + 4 <= bytes.len() {
            let len = u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize;
            at += 4;
            let Some(chunk) = bytes.get(at..at + len) else { break };
            match postcard::from_bytes::<Entry>(chunk) {
                // A version written twice (a journal replayed after a crash)
                // is kept once.
                Ok(e) if out.last().is_none_or(|l: &Entry| l.version < e.version) => out.push(e),
                Ok(_) => {}
                Err(_) => break,
            }
            at += len;
        }
        out
    }

    /// Keeps `ch` as `id` at `version`.
    pub fn snapshot(&self, id: &CharacterId, version: u64, bytes: &[u8]) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        crate::persist::write_atomic_private(&self.dir.join(format!("{}.{version}.snap", stem(id))), bytes)
    }

    /// The versions snapshots exist of, ascending.
    pub fn snapshots(&self, id: &CharacterId) -> Vec<u64> {
        let prefix = format!("{}.", stem(id));
        let mut v: Vec<u64> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.strip_prefix(&prefix)?.strip_suffix(".snap")?.parse().ok()
            })
            .collect();
        v.sort_unstable();
        v
    }

    /// The newest snapshot's version (to know when the next is due).
    pub fn last_snapshot(&self, id: &CharacterId) -> Option<u64> {
        self.snapshots(id).last().copied()
    }

    /// The character as it was at `version`: the newest snapshot not after
    /// it, with the entries after the snapshot applied again.
    pub fn state_at(&self, engine: &Engine, id: &CharacterId, version: u64) -> Result<Character, String> {
        let snap = self.snapshots(id).into_iter().rfind(|v| *v <= version).ok_or("this version is older than the character's history")?;
        let bytes = std::fs::read(self.dir.join(format!("{}.{snap}.snap", stem(id)))).map_err(|e| e.to_string())?;
        let mut ch = command::restore(&bytes).map_err(|e| e.to_string())?;
        for e in self.entries(id).into_iter().filter(|e| e.version > snap && e.version <= version) {
            command::apply(&mut ch, engine, &e.env).map_err(|r| format!("version {} did not apply again: {}", e.version, r.reason))?;
        }
        Ok(ch)
    }

    /// Takes a character's files out (it left the campaign): they move to
    /// `removed/` next to the others.
    pub fn retire(&self, id: &CharacterId) {
        let gone = self.dir.join("removed");
        let prefix = format!("{}.", stem(id));
        for e in std::fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::create_dir_all(&gone);
                let _ = std::fs::rename(e.path(), gone.join(e.file_name()));
            }
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}
