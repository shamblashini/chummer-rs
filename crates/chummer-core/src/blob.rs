//! Images and other files that boards and maps refer to, stored by their
//! content: a blob's name is the BLAKE3 hash of its bytes (64 hex digits),
//! so the same file is stored and sent once, and a cached copy never goes
//! stale. Scenes hold [`BlobRef`]s, never the bytes.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The largest blob accepted (an image pasted into a board, a map tile).
pub const MAX_BLOB: usize = 48 << 20;

/// The hash of a blob: 64 lower-case hex digits.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(transparent)]
pub struct BlobId(pub String);

impl BlobId {
    pub fn of(bytes: &[u8]) -> BlobId {
        BlobId(blake3::hash(bytes).to_hex().to_string())
    }

    /// 64 lower-case hex digits (also keeps a name from escaping the store's folder).
    pub fn is_valid(&self) -> bool {
        self.0.len() == 64 && self.0.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}

impl std::fmt::Display for BlobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// An image a scene shows: its blob and its size in pixels.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct BlobRef {
    pub id: BlobId,
    pub width: u32,
    pub height: u32,
}

/// A folder of blobs, `<dir>/<first two digits>/<hash>`.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into() }
    }

    /// The user's image store (`None` without a data folder).
    pub fn user() -> Option<Store> {
        crate::paths::user_dir(crate::paths::UserDir::Images).map(Store::new)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn path(&self, id: &BlobId) -> Option<PathBuf> {
        id.is_valid().then(|| self.dir.join(&id.0[..2]).join(&id.0))
    }

    pub fn has(&self, id: &BlobId) -> bool {
        self.path(id).is_some_and(|p| p.is_file())
    }

    /// Store `bytes` (nothing to do when they are there already).
    pub fn put(&self, bytes: &[u8]) -> io::Result<BlobId> {
        if bytes.len() > MAX_BLOB {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("larger than {} MB", MAX_BLOB >> 20)));
        }
        let id = BlobId::of(bytes);
        let path = self.path(&id).expect("a hash is a valid id");
        if !path.is_file() {
            if let Some(d) = path.parent() {
                std::fs::create_dir_all(d)?;
            }
            crate::container::atomic_write(&path, bytes)?;
        }
        Ok(id)
    }

    /// The blob's bytes, checked against its name (a damaged file is
    /// treated as missing).
    pub fn get(&self, id: &BlobId) -> Option<Vec<u8>> {
        let bytes = std::fs::read(self.path(id)?).ok()?;
        (BlobId::of(&bytes) == *id).then_some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blobs_are_stored_by_their_hash_and_checked_on_read() {
        let dir = std::env::temp_dir().join(format!("chummer-blob-test-{}", std::process::id()));
        let s = Store::new(&dir);
        let id = s.put(b"hello").unwrap();
        assert!(id.is_valid());
        assert_eq!(s.put(b"hello").unwrap(), id);
        assert_eq!(s.get(&id).as_deref(), Some(&b"hello"[..]));
        std::fs::write(s.path(&id).unwrap(), b"tampered").unwrap();
        assert_eq!(s.get(&id), None);
        assert_eq!(s.path(&BlobId("../../etc/passwd".into())), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
