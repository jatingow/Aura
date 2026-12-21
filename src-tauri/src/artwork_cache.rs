use crate::error::AppError;
use base64::{engine::general_purpose, Engine as _};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const MAX_DISK_CACHE_BYTES: u64 = 64 * 1024 * 1024; // 64 MB

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtworkVariant {
    Thumb, // 240x240 for lists/grids/dock
    Full,  // 720x720 for fullscreen player
}

impl ArtworkVariant {
    pub fn from_opt(raw: Option<&str>) -> Self {
        match raw {
            Some("thumb") => Self::Thumb,
            _ => Self::Full,
        }
    }

    pub fn max_dimension(self) -> u32 {
        match self {
            Self::Thumb => 240,
            Self::Full => 720,
        }
    }

    pub fn quality(self) -> u8 {
        match self {
            Self::Thumb => 80,
            Self::Full => 85,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Full => "full",
        }
    }
}

pub struct DiskArtworkCache {
    cache_dir: PathBuf,
}

impl DiskArtworkCache {
    pub fn new(cache_dir: PathBuf) -> Self {
        let _ = fs::create_dir_all(&cache_dir);
        Self { cache_dir }
    }

    fn safe_cache_path(
        &self,
        track_id: &str,
        file_size: u64,
        modified_at: i64,
        variant: ArtworkVariant,
    ) -> Option<PathBuf> {
        // Only allow hex/alphanumeric track_id characters to prevent path traversal
        if track_id.is_empty()
            || !track_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return None;
        }
        let filename = format!(
            "{track_id}_{file_size}_{modified_at}_{}.jpg",
            variant.suffix()
        );
        Some(self.cache_dir.join(filename))
    }

    pub fn get_file_uri(
        &self,
        track_id: &str,
        file_size: u64,
        modified_at: i64,
        variant: ArtworkVariant,
    ) -> Option<String> {
        let path = self.safe_cache_path(track_id, file_size, modified_at, variant)?;
        if path.is_file() {
            Some(format!("file://{}", path.to_string_lossy()))
        } else {
            None
        }
    }

    pub fn get(
        &self,
        track_id: &str,
        file_size: u64,
        modified_at: i64,
        variant: ArtworkVariant,
    ) -> Option<String> {
        let path = self.safe_cache_path(track_id, file_size, modified_at, variant)?;
        let bytes = fs::read(&path).ok()?;
        if bytes.is_empty() {
            return None;
        }
        let b64 = general_purpose::STANDARD.encode(&bytes);
        Some(format!("data:image/jpeg;base64,{b64}"))
    }

    pub fn put_jpeg(
        &self,
        track_id: &str,
        file_size: u64,
        modified_at: i64,
        variant: ArtworkVariant,
        jpeg_bytes: &[u8],
    ) {
        let Some(path) = self.safe_cache_path(track_id, file_size, modified_at, variant) else {
            return;
        };
        let _ = fs::create_dir_all(&self.cache_dir);
        if fs::write(&path, jpeg_bytes).is_ok() {
            self.prune_if_needed();
        }
    }

    pub fn invalidate_fingerprint(&self, track_id: &str, file_size: u64, modified_at: i64) {
        for variant in [ArtworkVariant::Thumb, ArtworkVariant::Full] {
            if let Some(path) = self.safe_cache_path(track_id, file_size, modified_at, variant) {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn clear(&self) -> Result<usize, AppError> {
        if !self.cache_dir.exists() {
            return Ok(0);
        }
        let mut removed = 0usize;
        let entries = fs::read_dir(&self.cache_dir)
            .map_err(|e| AppError::io(format!("Could not read artwork cache directory: {e}")))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
        Ok(removed)
    }

    fn prune_if_needed(&self) {
        let Ok(entries) = fs::read_dir(&self.cache_dir) else {
            return;
        };
        let mut files: Vec<(PathBuf, u64, u64)> = Vec::new();
        let mut total_bytes: u64 = 0;

        for entry in entries.flatten() {
            let p = entry.path();
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    let len = meta.len();
                    let mtime = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0);
                    total_bytes = total_bytes.saturating_add(len);
                    files.push((p, len, mtime));
                }
            }
        }

        if total_bytes <= MAX_DISK_CACHE_BYTES {
            return;
        }

        // Evict oldest files first until below 80% of cap
        files.sort_by_key(|(_, _, mtime)| *mtime);
        let target = (MAX_DISK_CACHE_BYTES * 80) / 100;
        for (path, len, _) in files {
            if total_bytes <= target {
                break;
            }
            if fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(len);
            }
        }
    }
}

pub fn file_fingerprint(path: &Path) -> (u64, i64) {
    match fs::metadata(path) {
        Ok(meta) => {
            let size = meta.len();
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            (size, mtime)
        }
        Err(_) => (0, 0),
    }
}
