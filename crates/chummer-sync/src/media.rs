//! Where a server keeps its campaigns' pictures and files (blobs): any
//! store behind [`MediaStore`], keyed by campaign and content hash
//! (`<campaign>/<hash>`). An authority server keeps them in an
//! S3-compatible bucket (`chummer-authority`); the server in the app, and
//! tests, on disk ([`DiskMedia`], each campaign's `blobs/` folder).
//!
//! The server hands them out itself (`GET /blob/<campaign>/<hash>`), under
//! the campaign's rules: a member never gets a key or a link to the
//! store, and what a player may not see is never sent.

use std::io;
use std::path::{Path, PathBuf};

use chummer_core::blob::{BlobId, Store};
use chummer_net::invite::CampaignId;

/// A store of the campaigns' blobs.
pub trait MediaStore: Send + Sync + std::fmt::Debug {
    /// The blob's bytes (`None`: not there). Checked against its hash.
    fn get(&self, campaign: &CampaignId, id: &BlobId) -> io::Result<Option<Vec<u8>>>;
    /// Keeps `bytes` (their hash is `id`; nothing to do when there).
    fn put(&self, campaign: &CampaignId, id: &BlobId, bytes: &[u8]) -> io::Result<()>;
    /// Every blob of the campaign, with its size.
    fn list(&self, campaign: &CampaignId) -> io::Result<Vec<(BlobId, u64)>>;
    /// Blobs that came as files in `dir` (`<dir>/<xx>/<hash>`: a campaign
    /// imported, its folder now in place) go into the store; the folder
    /// may then go.
    fn adopt(&self, campaign: &CampaignId, dir: &Path) -> io::Result<()>;
    /// Whether blobs live in the campaigns' folders (exports then take
    /// them from there).
    fn in_folders(&self) -> bool {
        false
    }
}

/// Blobs on disk, in each campaign's folder: `<campaigns>/<id>/blobs/`.
#[derive(Debug, Clone)]
pub struct DiskMedia {
    campaigns: PathBuf,
}

impl DiskMedia {
    /// For the campaigns' folders under `campaigns`.
    pub fn new(campaigns: impl Into<PathBuf>) -> DiskMedia {
        DiskMedia { campaigns: campaigns.into() }
    }

    fn store(&self, campaign: &CampaignId) -> Store {
        Store::new(self.campaigns.join(campaign.to_string()).join("blobs"))
    }
}

impl MediaStore for DiskMedia {
    fn get(&self, campaign: &CampaignId, id: &BlobId) -> io::Result<Option<Vec<u8>>> {
        Ok(self.store(campaign).get(id))
    }

    fn put(&self, campaign: &CampaignId, id: &BlobId, bytes: &[u8]) -> io::Result<()> {
        let got = self.store(campaign).put(bytes)?;
        if got != *id {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the bytes are not those of the blob named"));
        }
        Ok(())
    }

    fn list(&self, campaign: &CampaignId) -> io::Result<Vec<(BlobId, u64)>> {
        Ok(files_in(self.store(campaign).dir()))
    }

    fn adopt(&self, campaign: &CampaignId, dir: &Path) -> io::Result<()> {
        let own = self.store(campaign);
        if std::path::absolute(dir).ok() == std::path::absolute(own.dir()).ok() {
            return Ok(());
        }
        for (id, _) in files_in(dir) {
            if let Some(bytes) = Store::new(dir).get(&id) {
                own.put(&bytes)?;
            }
        }
        Ok(())
    }

    fn in_folders(&self) -> bool {
        true
    }
}

/// The blobs in a `<dir>/<xx>/<hash>` folder, with their sizes.
pub fn files_in(dir: &Path) -> Vec<(BlobId, u64)> {
    let mut out = Vec::new();
    for sub in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(sub.path()).into_iter().flatten().flatten() {
            let id = BlobId(f.file_name().to_string_lossy().into_owned());
            if id.is_valid() {
                out.push((id, f.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    out.sort();
    out
}

/// A blob's path in an export (`blobs/<xx>/<hash>`, as on disk).
pub fn archive_path(id: &BlobId) -> String {
    format!("blobs/{}/{}", &id.0[..2.min(id.0.len())], id.0)
}
