use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

pub const SUPPORTED_AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "m4a", "wav", "ogg"];
pub const SUPPORTED_LYRICS_EXTENSIONS: &[&str] = &["lrc", "txt"];
pub const MAX_PATH_LEN: usize = 4096;
pub const MAX_LYRICS_BYTES: usize = 512 * 1024; // 512 KB
pub const MAX_ARTWORK_INPUT_BYTES: usize = 10 * 1024 * 1024; // 10 MB
pub const MAX_AUDIO_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024; // 2 GB
pub const MAX_SCANNED_TRACKS: usize = 50_000;

/// Simple bounded concurrency limiter using standard library primitives.
pub struct ConcurrencyLimiter {
    max_permits: usize,
    active: Mutex<usize>,
    cvar: Condvar,
}

pub struct LimiterGuard<'a> {
    limiter: &'a ConcurrencyLimiter,
}

impl ConcurrencyLimiter {
    pub fn new(max_permits: usize) -> Self {
        Self {
            max_permits: max_permits.max(1),
            active: Mutex::new(0),
            cvar: Condvar::new(),
        }
    }

    pub fn acquire(&self) -> Result<LimiterGuard<'_>, String> {
        let mut guard = self
            .active
            .lock()
            .map_err(|_| "Concurrency limiter lock error.".to_string())?;
        while *guard >= self.max_permits {
            guard = self
                .cvar
                .wait(guard)
                .map_err(|_| "Concurrency limiter wait error.".to_string())?;
        }
        *guard += 1;
        Ok(LimiterGuard { limiter: self })
    }
}

impl Drop for LimiterGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.limiter.active.lock() {
            *guard = guard.saturating_sub(1);
            self.limiter.cvar.notify_one();
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct PersistedRegistry {
    authorized_dirs: Vec<String>,
}

#[derive(Default)]
struct LibraryRegistry {
    authorized_dirs: Vec<PathBuf>,
    tracks_by_id: HashMap<String, PathBuf>,
    id_by_path: HashMap<PathBuf, String>,
}

pub struct AuthorizedLibraryState {
    storage_path: Option<PathBuf>,
    registry: Mutex<LibraryRegistry>,
    pub scan_limiter: ConcurrencyLimiter,
    pub artwork_limiter: ConcurrencyLimiter,
}

impl Default for AuthorizedLibraryState {
    fn default() -> Self {
        Self {
            storage_path: None,
            registry: Mutex::new(LibraryRegistry::default()),
            scan_limiter: ConcurrencyLimiter::new(2),
            artwork_limiter: ConcurrencyLimiter::new(6),
        }
    }
}

impl AuthorizedLibraryState {
    pub fn with_storage(storage_path: PathBuf) -> Self {
        let mut initial_dirs = Vec::new();
        if let Ok(content) = fs::read_to_string(&storage_path) {
            if let Ok(persisted) = serde_json::from_str::<PersistedRegistry>(&content) {
                for raw in persisted.authorized_dirs {
                    if let Ok(canonical) = validate_directory_for_authorization(&raw) {
                        if !initial_dirs.contains(&canonical) {
                            initial_dirs.push(canonical);
                        }
                    }
                }
            }
        }

        Self {
            storage_path: Some(storage_path),
            registry: Mutex::new(LibraryRegistry {
                authorized_dirs: initial_dirs,
                tracks_by_id: HashMap::new(),
                id_by_path: HashMap::new(),
            }),
            scan_limiter: ConcurrencyLimiter::new(2),
            artwork_limiter: ConcurrencyLimiter::new(6),
        }
    }

    fn persist_locked(&self, reg: &LibraryRegistry) -> Result<(), String> {
        let Some(ref path) = self.storage_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|_| "Could not initialize authorization storage directory.".to_string())?;
        }
        let persisted = PersistedRegistry {
            authorized_dirs: reg
                .authorized_dirs
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        };
        let json = serde_json::to_string_pretty(&persisted)
            .map_err(|_| "Could not serialize authorized directories.".to_string())?;
        fs::write(path, json)
            .map_err(|_| "Could not persist authorized directories.".to_string())?;
        Ok(())
    }

    pub fn authorize_directory(&self, raw_path: &str) -> Result<PathBuf, String> {
        let canonical = validate_directory_for_authorization(raw_path)?;
        let mut reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;
        if !reg.authorized_dirs.contains(&canonical) {
            reg.authorized_dirs.push(canonical.clone());
            if let Err(err) = self.persist_locked(&reg) {
                reg.authorized_dirs.pop();
                return Err(err);
            }
        }
        Ok(canonical)
    }

    pub fn revoke_directory(&self, raw_path: &str) -> Result<(), String> {
        let path = Path::new(raw_path);
        let mut reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;
        reg.authorized_dirs.retain(|root| root != path);
        let persisted = self.persist_locked(&reg);
        let roots = reg.authorized_dirs.clone();
        reg.tracks_by_id
            .retain(|_, path| is_path_within_authorized_dirs(path, &roots));
        reg.id_by_path
            .retain(|path, _| is_path_within_authorized_dirs(path, &roots));
        persisted
    }

    pub fn authorized_directories(&self) -> Result<Vec<String>, String> {
        let reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;
        Ok(reg
            .authorized_dirs
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect())
    }

    pub fn resolve_authorized_directory(&self, raw_path: &str) -> Result<PathBuf, String> {
        let trimmed = validate_raw_path_input(raw_path)?;
        let candidate = Path::new(trimmed);
        ensure_not_symlink(candidate)?;
        let canonical = fs::canonicalize(candidate).map_err(|_| {
            "The selected music folder does not exist or is not accessible.".to_string()
        })?;
        if !canonical.is_dir() {
            return Err("The selected path is not a directory.".to_string());
        }

        let reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;
        if !is_path_within_authorized_dirs(&canonical, &reg.authorized_dirs) {
            return Err(
                "UNAUTHORIZED_DIRECTORY: This folder has not been authorized. Please re-authorize it via the folder picker."
                    .to_string(),
            );
        }
        Ok(canonical)
    }

    pub fn register_scanned_tracks(
        &self,
        canonical_paths: &[PathBuf],
    ) -> Result<Vec<(String, PathBuf)>, String> {
        let mut reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;

        let mut result = Vec::with_capacity(canonical_paths.len());
        for path in canonical_paths {
            if !is_path_within_authorized_dirs(path, &reg.authorized_dirs) {
                continue;
            }
            let id = if let Some(existing) = reg.id_by_path.get(path) {
                existing.clone()
            } else {
                let new_id = compute_track_id(path);
                reg.id_by_path.insert(path.clone(), new_id.clone());
                reg.tracks_by_id.insert(new_id.clone(), path.clone());
                new_id
            };
            result.push((id, path.clone()));
        }
        Ok(result)
    }

    pub fn resolve_authorized_track(
        &self,
        track_id: Option<&str>,
        raw_path: Option<&str>,
    ) -> Result<(String, PathBuf), String> {
        let mut reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;

        if let Some(id) = track_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(stored_path) = reg.tracks_by_id.get(id).cloned() {
                let canonical = validate_existing_audio_file(&stored_path, &reg.authorized_dirs)?;
                return Ok((id.to_string(), canonical));
            }
            // Fall through to raw_path if track_id isn't in current session map yet
            // (still strictly validated against authorized_dirs).
        }

        let path_str = raw_path
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Track identifier or path is required.".to_string())?;
        let trimmed = validate_raw_path_input(path_str)?;
        let canonical = validate_existing_audio_file(Path::new(trimmed), &reg.authorized_dirs)?;

        let id = if let Some(existing) = reg.id_by_path.get(&canonical) {
            existing.clone()
        } else {
            let new_id = compute_track_id(&canonical);
            reg.id_by_path.insert(canonical.clone(), new_id.clone());
            reg.tracks_by_id.insert(new_id.clone(), canonical.clone());
            new_id
        };
        Ok((id, canonical))
    }

    pub fn validate_cover_file(
        &self,
        cover_path: &Path,
        expected_parent: &Path,
    ) -> Result<PathBuf, String> {
        ensure_not_symlink(cover_path)?;
        let canonical = fs::canonicalize(cover_path)
            .map_err(|_| "Cover artwork file is not accessible.".to_string())?;
        if !canonical.starts_with(expected_parent) {
            return Err("Cover artwork path escapes the track directory.".to_string());
        }
        let reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;
        if !is_path_within_authorized_dirs(&canonical, &reg.authorized_dirs) {
            return Err("Cover artwork is outside authorized music directories.".to_string());
        }
        let meta = fs::metadata(&canonical)
            .map_err(|_| "Cover artwork metadata could not be read.".to_string())?;
        if !meta.is_file() {
            return Err("Cover artwork path is not a regular file.".to_string());
        }
        if meta.len() > MAX_ARTWORK_INPUT_BYTES as u64 {
            return Err("Cover artwork file exceeds the maximum allowed size.".to_string());
        }
        Ok(canonical)
    }

    pub fn validate_sidecar_read(&self, canonical_track_path: &Path) -> Result<PathBuf, String> {
        let lrc_path = canonical_track_path.with_extension("lrc");
        ensure_not_symlink(&lrc_path)?;
        let canonical_lrc = fs::canonicalize(&lrc_path)
            .map_err(|_| "Lyrics sidecar file is not accessible.".to_string())?;
        let reg = self
            .registry
            .lock()
            .map_err(|_| "Library authorization state lock error.".to_string())?;
        if !is_path_within_authorized_dirs(&canonical_lrc, &reg.authorized_dirs) {
            return Err("Lyrics sidecar is outside authorized music directories.".to_string());
        }
        let meta = fs::metadata(&canonical_lrc)
            .map_err(|_| "Lyrics sidecar metadata could not be read.".to_string())?;
        if !meta.is_file() {
            return Err("Lyrics sidecar is not a regular file.".to_string());
        }
        if meta.len() > MAX_LYRICS_BYTES as u64 {
            return Err("Lyrics sidecar file exceeds maximum allowed size.".to_string());
        }
        Ok(canonical_lrc)
    }

    pub fn save_authorized_sidecar(
        &self,
        track_id: Option<&str>,
        raw_path: Option<&str>,
        lyrics: &str,
        overwrite: bool,
    ) -> Result<(), String> {
        if lyrics.contains('\0') {
            return Err("Lyrics content contains invalid null bytes.".to_string());
        }
        if lyrics.trim().is_empty() {
            return Err("Lyrics content cannot be empty.".to_string());
        }
        if lyrics.len() > MAX_LYRICS_BYTES {
            return Err(format!(
                "Lyrics content exceeds maximum allowed size of {} KB.",
                MAX_LYRICS_BYTES / 1024
            ));
        }

        let (_, canonical_track_path) = self.resolve_authorized_track(track_id, raw_path)?;
        let lrc_path = canonical_track_path.with_extension("lrc");
        let parent = lrc_path
            .parent()
            .ok_or_else(|| "Invalid track directory.".to_string())?;

        {
            let reg = self
                .registry
                .lock()
                .map_err(|_| "Library authorization state lock error.".to_string())?;
            if !is_path_within_authorized_dirs(parent, &reg.authorized_dirs) {
                return Err(
                    "Destination directory is outside authorized music folders.".to_string()
                );
            }
        }

        match fs::symlink_metadata(&lrc_path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err("Refusing to write through a symbolic link.".to_string());
                }
                if !meta.is_file() {
                    return Err("Destination path exists and is not a regular file.".to_string());
                }
                if !overwrite {
                    return Err(
                        "LYRICS_FILE_EXISTS: A lyrics file already exists for this track. Confirm overwrite to replace it."
                            .to_string(),
                    );
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err("Could not inspect destination lyrics file.".to_string());
            }
        }

        if !overwrite {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lrc_path)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        "LYRICS_FILE_EXISTS: A lyrics file already exists for this track. Confirm overwrite to replace it."
                            .to_string()
                    } else {
                        "Could not create lyrics sidecar file.".to_string()
                    }
                })?;
            file.write_all(lyrics.as_bytes())
                .map_err(|_| "Could not write lyrics sidecar file.".to_string())?;
            file.sync_all()
                .map_err(|_| "Could not flush lyrics sidecar file.".to_string())?;
            return Ok(());
        }

        // Atomic replacement via temporary file in the same directory
        let file_name = lrc_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| "Invalid sidecar filename.".to_string())?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_name = format!(".{}.{}.{}.tmp", file_name, std::process::id(), nonce);
        let tmp_path = parent.join(tmp_name);

        let mut tmp_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|_| "Could not create temporary lyrics file.".to_string())?;

        if let Err(err) = tmp_file
            .write_all(lyrics.as_bytes())
            .and_then(|_| tmp_file.sync_all())
        {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Could not write temporary lyrics file: {err}"));
        }
        drop(tmp_file);

        if let Err(err) = fs::rename(&tmp_path, &lrc_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Could not replace existing lyrics file: {err}"));
        }

        Ok(())
    }
}

pub fn validate_raw_path_input(raw: &str) -> Result<&str, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Path cannot be empty.".to_string());
    }
    if trimmed.len() > MAX_PATH_LEN {
        return Err("Path exceeds maximum allowed length.".to_string());
    }
    if trimmed.contains('\0') {
        return Err("Path contains invalid null bytes.".to_string());
    }
    Ok(trimmed)
}

pub fn ensure_not_symlink(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Target path does not exist or is not accessible.".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("Symbolic links are not permitted for this operation.".to_string());
    }
    Ok(())
}

pub fn validate_directory_for_authorization(raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = validate_raw_path_input(raw_path)?;
    let candidate = Path::new(trimmed);
    ensure_not_symlink(candidate)?;
    let canonical = fs::canonicalize(candidate)
        .map_err(|_| "The selected folder does not exist or is not accessible.".to_string())?;
    if !canonical.is_dir() {
        return Err("The selected path is not a directory.".to_string());
    }
    Ok(canonical)
}

pub fn is_path_within_authorized_dirs(canonical_path: &Path, authorized_dirs: &[PathBuf]) -> bool {
    authorized_dirs
        .iter()
        .any(|dir| canonical_path.starts_with(dir))
}

pub fn has_supported_extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|ext| allowed.iter().any(|valid| ext.eq_ignore_ascii_case(valid)))
        .unwrap_or(false)
}

pub fn validate_existing_audio_file(
    candidate: &Path,
    authorized_dirs: &[PathBuf],
) -> Result<PathBuf, String> {
    ensure_not_symlink(candidate)?;
    let canonical = fs::canonicalize(candidate)
        .map_err(|_| "Audio file does not exist or is not accessible.".to_string())?;

    if !is_path_within_authorized_dirs(&canonical, authorized_dirs) {
        return Err(
            "UNAUTHORIZED_PATH: Access denied because the track is outside authorized music folders."
                .to_string(),
        );
    }

    let meta =
        fs::metadata(&canonical).map_err(|_| "Could not read audio file metadata.".to_string())?;
    if !meta.is_file() {
        return Err("Target path is not a regular file.".to_string());
    }
    if meta.len() > MAX_AUDIO_FILE_BYTES {
        return Err("Audio file exceeds maximum supported size.".to_string());
    }
    if !has_supported_extension(&canonical, SUPPORTED_AUDIO_EXTENSIONS) {
        return Err("Unsupported audio file extension.".to_string());
    }
    Ok(canonical)
}

pub fn validate_and_read_lyrics_import(raw_path: &str) -> Result<String, String> {
    let trimmed = validate_raw_path_input(raw_path)?;
    let candidate = Path::new(trimmed);
    ensure_not_symlink(candidate)?;
    let canonical = fs::canonicalize(candidate)
        .map_err(|_| "Selected lyrics file does not exist or is not accessible.".to_string())?;

    let meta =
        fs::metadata(&canonical).map_err(|_| "Could not read lyrics file metadata.".to_string())?;
    if !meta.is_file() {
        return Err("Selected lyrics path is not a regular file.".to_string());
    }
    if !has_supported_extension(&canonical, SUPPORTED_LYRICS_EXTENSIONS) {
        return Err("Only .lrc and .txt lyrics files are supported.".to_string());
    }
    if meta.len() > MAX_LYRICS_BYTES as u64 {
        return Err(format!(
            "Lyrics file exceeds maximum allowed size of {} KB.",
            MAX_LYRICS_BYTES / 1024
        ));
    }

    let bytes = fs::read(&canonical).map_err(|_| "Could not read lyrics file.".to_string())?;
    if bytes.contains(&0) {
        return Err("Lyrics file contains invalid binary/null data.".to_string());
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "Lyrics file must be valid UTF-8 text.".to_string())?;
    if text.trim().is_empty() {
        return Err("Selected lyrics file is empty.".to_string());
    }
    Ok(text)
}

pub fn compute_track_id(canonical_path: &Path) -> String {
    // Deterministic 128-bit FNV-1a hash over canonical path bytes
    const FNV_OFFSET_BASIS: u128 = 0x6c62272e07bb0142_62b821756295c58d;
    const FNV_PRIME: u128 = 0x0000000001000000_000000000000013b;
    let mut hash = FNV_OFFSET_BASIS;
    for byte in canonical_path.to_string_lossy().as_bytes() {
        hash ^= *byte as u128;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:032x}")
}

#[cfg(target_os = "windows")]
pub fn strip_verbatim_prefix(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s.into_owned()
    }
}
