//! Files the sync layer keeps: a 4-byte magic, a format version (u16 big
//! endian), then the body. Written atomically (temporary file + rename).
//!
//! Bodies are MessagePack with named fields ([`encode`]): a field added
//! later with `#[serde(default)]` reads from older files, and fields a
//! file has that the program does not know are skipped. Older files are
//! postcard (no names, so no change of type could ever be read back);
//! they still load ([`from_bytes`] with their version) and are written
//! back in the new form at the next save.
//!
//! Logs of records (history, journals, the outbox) prefix each record
//! with its length; [`NAMED`] in the length marks a MessagePack record,
//! its absence a postcard one from before.

use std::io;
use std::path::Path;

use serde::{de::DeserializeOwned, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("i/o error: {0}")]
    Io(#[from] io::Error),
    #[error("not a {0} file")]
    Magic(&'static str),
    #[error("unsupported {what} format version {found}")]
    Version { what: &'static str, found: u16 },
    #[error("damaged file: {0}")]
    Decode(#[from] postcard::Error),
    #[error("damaged file: {0}")]
    Named(#[from] rmp_serde::decode::Error),
    #[error("a stored character could not be read: {0}")]
    Character(#[from] chummer_core::command::RestoreError),
}

/// The bit of a record's length that marks a MessagePack record.
pub(crate) const NAMED: u32 = 0x8000_0000;

/// `value` as MessagePack with named fields.
pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    rmp_serde::to_vec_named(value).expect("sync state serialises")
}

/// A record of a log: `named` (MessagePack) or postcard (older logs).
pub(crate) fn decode_record<T: DeserializeOwned>(named: bool, bytes: &[u8]) -> Option<T> {
    if named {
        rmp_serde::from_slice(bytes).ok()
    } else {
        postcard::from_bytes(bytes).ok()
    }
}

/// A record's length prefix value: its length with [`NAMED`].
pub(crate) fn record_len(len: usize) -> u32 {
    len as u32 | NAMED
}

/// A length prefix read back: the length, and whether it is named.
pub(crate) fn split_len(raw: u32) -> (usize, bool) {
    ((raw & !NAMED) as usize, raw & NAMED != 0)
}

pub(crate) fn to_bytes<T: Serialize>(magic: &[u8; 4], version: u16, value: &T) -> Vec<u8> {
    let mut out = magic.to_vec();
    out.extend(version.to_be_bytes());
    out.extend(encode(value));
    out
}

/// Reads a file of `version` (MessagePack) or of `legacy`, the last
/// postcard version (read with today's types: valid as long as they have
/// not changed since).
pub(crate) fn from_bytes<T: DeserializeOwned>(magic: &[u8; 4], what: &'static str, version: u16, legacy: u16, bytes: &[u8]) -> Result<T, PersistError> {
    if bytes.len() < 6 || &bytes[..4] != magic {
        return Err(PersistError::Magic(what));
    }
    let found = u16::from_be_bytes([bytes[4], bytes[5]]);
    if found == version {
        Ok(rmp_serde::from_slice(&bytes[6..])?)
    } else if found == legacy {
        Ok(postcard::from_bytes(&bytes[6..])?)
    } else {
        Err(PersistError::Version { what, found })
    }
}

/// Writes `bytes` to `path` through a temporary file and a rename, so a
/// crash leaves the old file or the new one, never half of one. Each call
/// has its own temporary file, so saves of one file from several tasks
/// at once do not clash (the last rename wins; callers that care about
/// order hold a lock across taking the state and writing it).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_as(path, bytes, false)
}

/// As [`write_atomic`], readable by the owner only on Unix (files that
/// hold invite member keys: the authority sidecar, the joined list).
pub fn write_atomic_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_as(path, bytes, true)
}

fn write_atomic_as(path: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let tmp = std::path::PathBuf::from(tmp);
    let written = (|| {
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        #[cfg(not(unix))]
        let _ = private;
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct Old {
        a: u32,
        b: String,
    }

    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct New {
        a: u32,
        b: String,
        #[serde(default)]
        c: Option<u32>,
    }

    #[test]
    fn fields_added_later_read_old_files() {
        let old = to_bytes(b"TEST", 2, &Old { a: 1, b: "x".into() });
        let new: New = from_bytes(b"TEST", "test", 2, 1, &old).unwrap();
        assert_eq!(new, New { a: 1, b: "x".into(), c: None });
        // A newer file's extra field is skipped by an older reader.
        let newer = to_bytes(b"TEST", 2, &New { a: 2, b: "y".into(), c: Some(3) });
        assert_eq!(from_bytes::<Old>(b"TEST", "test", 2, 1, &newer).unwrap(), Old { a: 2, b: "y".into() });
        // The postcard version before still loads.
        let mut legacy = b"TEST".to_vec();
        legacy.extend(1u16.to_be_bytes());
        legacy.extend(postcard::to_stdvec(&Old { a: 5, b: "z".into() }).unwrap());
        assert_eq!(from_bytes::<Old>(b"TEST", "test", 2, 1, &legacy).unwrap(), Old { a: 5, b: "z".into() });
        assert!(matches!(from_bytes::<Old>(b"TEST", "test", 3, 2, &legacy), Err(PersistError::Version { found: 1, .. })));
        // Records: the length says which form.
        let (len, named) = split_len(record_len(12));
        assert_eq!((len, named), (12, true));
        assert_eq!(split_len(12), (12, false));
    }
}
