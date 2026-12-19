//! A campaign as files, to move it between servers or keep a backup:
//! everything a server keeps of it (its folder: the authority with the
//! characters, their history, boards, pictures, the knowledge base, the
//! notes vault), as
//! (relative path, bytes). Sent in parts ([`parts`]); a backup file is
//! one [`Backup`].

use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

/// A campaign's files: (relative path, bytes).
pub type Files = Vec<(String, Vec<u8>)>;

/// What a part of a transfer holds at most (a picture bigger goes alone).
pub const PART_BYTES: usize = 16 << 20;

/// Every file under `dir`, as (`/`-separated relative path, bytes),
/// sorted by path.
pub fn read_dir(dir: &Path) -> std::io::Result<Vec<(String, Vec<u8>)>> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                walk(root, &p, out)?;
            } else if p.is_file() {
                let rel = p.strip_prefix(root).expect("under the root").components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
                out.push((rel, std::fs::read(&p)?));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// `files` in parts of at most [`PART_BYTES`] (at least one, maybe
/// empty).
pub fn parts(files: Vec<(String, Vec<u8>)>) -> Vec<Vec<(String, Vec<u8>)>> {
    let mut out: Vec<Vec<(String, Vec<u8>)>> = vec![Vec::new()];
    let mut size = 0;
    for f in files {
        let n = f.1.len() + f.0.len();
        if size > 0 && size + n > PART_BYTES {
            out.push(Vec::new());
            size = 0;
        }
        size += n;
        out.last_mut().expect("one").push(f);
    }
    out
}

/// A relative path made only of plain names (no `..`, no root).
fn safe(rel: &str) -> Option<std::path::PathBuf> {
    let p = Path::new(rel);
    let ok = !rel.is_empty() && !rel.contains('\\') && p.components().all(|c| matches!(c, Component::Normal(_)));
    ok.then(|| p.to_path_buf())
}

/// Writes `files` under `dir` (made if needed); a path that would leave
/// it is refused.
pub fn write_files(dir: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    for (rel, bytes) in files {
        let p = dir.join(safe(rel).ok_or_else(|| format!("not a file of a campaign: {rel}"))?);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

const MAGIC: &[u8] = b"chummer-campaign-backup 1\n";

/// A campaign kept in one file ("Export campaign…").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Backup {
    pub campaign: String,
    pub name: String,
    /// Unix milliseconds.
    pub made: i64,
    pub files: Vec<(String, Vec<u8>)>,
}

impl Backup {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        // (postcard: the pictures' bytes stay as they are.)
        out.extend(postcard::to_allocvec(self).expect("backups serialise"));
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Backup, String> {
        let body = bytes.strip_prefix(MAGIC).ok_or("not a campaign backup")?;
        postcard::from_bytes(body).map_err(|e| format!("the backup is damaged: {e}"))
    }

    /// Whether `bytes` start as a backup.
    pub fn is_backup(bytes: &[u8]) -> bool {
        bytes.starts_with(MAGIC)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside() {
        assert!(safe("blobs/ab/cd").is_some());
        for bad in ["../x", "/etc/passwd", "a/../../b", "", "a\\..\\b"] {
            assert!(safe(bad).is_none(), "{bad}");
        }
        let dir = std::env::temp_dir().join(format!("chummer-archive-{}", std::process::id()));
        assert!(write_files(&dir, &[("../evil".into(), vec![1])]).is_err());
        write_files(&dir, &[("a/b".into(), vec![1, 2])]).unwrap();
        assert_eq!(read_dir(&dir).unwrap(), vec![("a/b".to_owned(), vec![1, 2])]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parts_keep_every_file() {
        let files: Vec<(String, Vec<u8>)> = (0..5).map(|i| (format!("f{i}"), vec![0; PART_BYTES / 2])).collect();
        let p = parts(files.clone());
        assert!(p.len() >= 3);
        assert_eq!(p.into_iter().flatten().collect::<Vec<_>>(), files);
    }
}
