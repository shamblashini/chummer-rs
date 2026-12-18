//! Every change to every character, kept by the server for good: the
//! authority keeps only the last [`crate::authority::LOG_WINDOW`] in
//! memory (for pushes and reverts), the history keeps all of them, so a
//! character can be looked back on and set back to any version.
//!
//! Per character, in `<campaign>/history/`:
//! - `<id>.log`: every log entry, appended in version order (a u32 length,
//!   little endian, then the entry: MessagePack when the length has
//!   [`crate::persist::NAMED`], else postcard from before), written with
//!   the journal before the change is acknowledged (by [`crate::hub`]);
//!   [`History::upgrade`] rewrites older logs in the new form;
//! - `<id>.<version>.snap`: the character at that version, written when a
//!   character joins and then every [`SNAPSHOT_EVERY`] versions, so going
//!   back replays at most that many entries.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use chummer_core::character::Character;
use chummer_core::command;
use chummer_core::engine::Engine;

use crate::msg::{CharacterId, Entry};

/// One entry as a log record: its length (with the named mark), then
/// MessagePack.
fn record(e: &Entry) -> Vec<u8> {
    let bytes = crate::persist::encode(e);
    let mut out = crate::persist::record_len(bytes.len()).to_le_bytes().to_vec();
    out.extend(bytes);
    out
}

/// The entries of a log (up to a damaged tail), and whether any was in
/// the older postcard form.
fn read_log(bytes: &[u8]) -> (Vec<Entry>, bool) {
    let (mut out, mut legacy) = (Vec::new(), false);
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let (len, named) = crate::persist::split_len(u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes")));
        at += 4;
        let Some(chunk) = bytes.get(at..at + len) else { break };
        match crate::persist::decode_record::<Entry>(named, chunk) {
            Some(e) => out.push(e),
            None => break,
        }
        legacy |= !named;
        at += len;
    }
    (out, legacy)
}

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
                buf.extend(record(e));
            }
            f.write_all(&buf)?;
            f.sync_data()?;
        }
        Ok(())
    }

    /// Every entry of `id`, oldest first (a damaged tail is ignored).
    pub fn entries(&self, id: &CharacterId) -> Vec<Entry> {
        let Ok(mut f) = std::fs::File::open(self.log_path(id)) else { return Vec::new() };
        let mut bytes = Vec::new();
        if f.read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        let (mut out, _) = read_log(&bytes);
        // In version order; a version written twice (a journal replayed
        // after a crash) is kept once.
        out.sort_by_key(|e| e.version);
        out.dedup_by_key(|e| e.version);
        out
    }

    /// Rewrites logs that hold postcard entries (from before) in the
    /// MessagePack form, so they stay readable when entries change.
    /// Returns how many logs it rewrote.
    pub fn upgrade(&self) -> io::Result<usize> {
        let mut n = 0;
        let Ok(dir) = std::fs::read_dir(&self.dir) else { return Ok(0) };
        for e in dir.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "log") {
                continue;
            }
            let bytes = std::fs::read(&p)?;
            let (entries, legacy) = read_log(&bytes);
            if !legacy {
                continue;
            }
            let body: Vec<u8> = entries.iter().flat_map(record).collect();
            crate::persist::write_atomic_private(&p, &body)?;
            n += 1;
        }
        Ok(n)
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
    /// `scope`: the campaign's rulesets ([`Character::settings_scope`]).
    pub fn state_at(&self, engine: &Engine, id: &CharacterId, version: u64, scope: Option<&str>) -> Result<Character, String> {
        let snap = self.snapshots(id).into_iter().rfind(|v| *v <= version).ok_or("this version is older than the character's history")?;
        let bytes = std::fs::read(self.dir.join(format!("{}.{snap}.snap", stem(id)))).map_err(|e| e.to_string())?;
        let mut ch = command::restore(&bytes).map_err(|e| e.to_string())?;
        ch.settings_scope = scope.map(str::to_owned);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::msg::OpId;
    use chummer_core::command::{Command, Envelope};

    fn entry(v: u64) -> Entry {
        let cmd = Command::ManualExpense { karma: true, gain: true, expense: Default::default() };
        Entry { version: v, op: OpId { origin: [1; 16], seq: v }, env: Envelope::new(cmd, v, 0, "GM"), author: chummer_net::SecretKey::generate().public(), description: format!("change {v}") }
    }

    #[test]
    fn older_logs_still_read_and_upgrade() {
        let dir = std::env::temp_dir().join(format!("chummer-history-upgrade-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = History::new(dir.clone());
        let id = CharacterId::new("c1");
        // A log as 0.8.0-delta.1 wrote it: postcard, plain lengths.
        let mut old = Vec::new();
        for v in [1, 2] {
            let b = postcard::to_stdvec(&entry(v)).unwrap();
            old.extend((b.len() as u32).to_le_bytes());
            old.extend(b);
        }
        std::fs::write(h.log_path(&id), &old).unwrap();
        // New entries go after them in the new form; all read back.
        h.append(&[(id.clone(), entry(3))]).unwrap();
        assert_eq!(h.entries(&id).iter().map(|e| e.version).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(h.upgrade().unwrap(), 1);
        assert_eq!(h.upgrade().unwrap(), 0, "once");
        let (all, legacy) = read_log(&std::fs::read(h.log_path(&id)).unwrap());
        assert_eq!((all.len(), legacy), (3, false));
        assert_eq!(all[1].description, "change 2");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
