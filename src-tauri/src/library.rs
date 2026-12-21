use crate::artwork_cache::{file_fingerprint, ArtworkVariant, DiskArtworkCache};
use crate::database::repositories::library_repo::{
    check_track_unchanged, mark_missing_tracks_unavailable, set_folder_last_scanned,
    upsert_scanned_tracks_batch, ScannedTrackRecord,
};
use crate::database::Database;
use crate::fs_security::{
    compute_track_id, has_supported_extension, AuthorizedLibraryState, MAX_ARTWORK_INPUT_BYTES,
    MAX_AUDIO_FILE_BYTES, MAX_SCANNED_TRACKS, SUPPORTED_AUDIO_EXTENSIONS,
};
use crate::models::ScanProgressEvent;
#[cfg(test)]
use crate::models::{LibraryQuery, TrackInfo};
use base64::{engine::general_purpose, Engine as _};
use image::{ImageFormat, ImageReader, Limits};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;

pub struct ScanControlState {
    pub cancel_requested: AtomicBool,
    pub operation: Mutex<()>,
    pub restoring: AtomicBool,
}

impl Default for ScanControlState {
    fn default() -> Self {
        Self {
            cancel_requested: AtomicBool::new(false),
            operation: Mutex::new(()),
            restoring: AtomicBool::new(false),
        }
    }
}

impl ScanControlState {
    pub fn begin_scan(&self) -> Result<MutexGuard<'_, ()>, String> {
        let guard = self
            .operation
            .try_lock()
            .map_err(|_| "A library operation is already running.".to_string())?;
        if self.restoring.load(Ordering::Acquire) {
            return Err("Database restore is in progress.".into());
        }
        self.reset();
        Ok(guard)
    }

    pub fn request_cancel(&self) {
        self.cancel_requested.store(true, Ordering::SeqCst);
    }

    pub fn reset(&self) {
        self.cancel_requested.store(false, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_requested.load(Ordering::SeqCst)
    }
}

fn split_multi_values(raw: &str) -> Vec<String> {
    raw.split([';', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

pub fn extract_track_metadata(
    canonical_file: &Path,
    file_size: u64,
    modified_at: i64,
) -> Option<ScannedTrackRecord> {
    let tagged_file = Probe::open(canonical_file).and_then(|p| p.read()).ok()?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());

    let fallback_title = canonical_file
        .file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Title")
        .to_string();

    let title = tag
        .and_then(|t| t.title().map(|s| s.into_owned()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_title);

    let artist_display = tag
        .and_then(|t| t.artist().map(|s| s.into_owned()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown Artist".to_string());

    let mut artists: Vec<String> = tag
        .map(|t| {
            t.get_strings(ItemKey::TrackArtist)
                .flat_map(split_multi_values)
                .collect()
        })
        .unwrap_or_default();
    if artists.is_empty() && artist_display != "Unknown Artist" {
        artists = split_multi_values(&artist_display);
    }
    if artists.is_empty() {
        artists.push(artist_display.clone());
    }

    let album_title = tag
        .and_then(|t| t.album().map(|s| s.into_owned()))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Unknown Album".to_string());

    let album_artist = tag
        .and_then(|t| t.get_string(ItemKey::AlbumArtist).map(str::to_string))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let mut genres: Vec<String> = tag
        .map(|t| {
            t.get_strings(ItemKey::Genre)
                .flat_map(split_multi_values)
                .collect()
        })
        .unwrap_or_default();
    if genres.is_empty() {
        if let Some(g) = tag.and_then(|t| t.genre().map(|s| s.into_owned())) {
            genres = split_multi_values(&g);
        }
    }
    let genre_display = if genres.is_empty() {
        None
    } else {
        Some(genres.join(", "))
    };

    let year = tag.and_then(|t| {
        t.get_string(ItemKey::Year)
            .or_else(|| t.get_string(ItemKey::RecordingDate))
            .and_then(|s| s.trim().get(..4)?.parse::<u32>().ok())
    });
    let track_number = tag.and_then(|t| t.track());
    let disc_number = tag.and_then(|t| t.disk());

    let props = tagged_file.properties();
    let duration_ms = props.duration().as_millis() as u64;
    let bitrate = props.audio_bitrate().or_else(|| props.overall_bitrate());
    let sample_rate = props.sample_rate();
    let channels = props.channels();

    let format = canonical_file
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_uppercase());

    let path_str = canonical_file.to_string_lossy().into_owned();
    let id = compute_track_id(canonical_file);

    Some(ScannedTrackRecord {
        id,
        path: path_str,
        title,
        artist_display,
        artists,
        album_title,
        album_artist,
        genre_display,
        genres,
        year,
        track_number,
        disc_number,
        duration_ms,
        bitrate,
        sample_rate,
        channels,
        format,
        file_size,
        modified_at,
    })
}

pub fn scan_folder_into_db(
    lib_state: &AuthorizedLibraryState,
    db: &Database,
    scan_ctrl: &ScanControlState,
    folder_id: i64,
    raw_path: &str,
    app: Option<&AppHandle>,
) -> Result<ScanProgressEvent, String> {
    let _permit = lib_state.scan_limiter.acquire()?;
    let canonical_root = lib_state.resolve_authorized_directory(raw_path)?;

    let mut progress = ScanProgressEvent {
        folder_id,
        scanned: 0,
        added: 0,
        updated: 0,
        unchanged: 0,
        missing: 0,
        finished: false,
        cancelled: false,
    };

    let mut seen_paths: Vec<String> = Vec::new();
    let mut canonical_paths: Vec<PathBuf> = Vec::new();
    let mut pending_batch: Vec<ScannedTrackRecord> = Vec::with_capacity(100);
    let mut partial_error = false;

    for entry_res in WalkDir::new(&canonical_root)
        .follow_links(false)
        .max_depth(32)
    {
        if scan_ctrl.is_cancelled() {
            progress.cancelled = true;
            break;
        }
        if seen_paths.len() >= MAX_SCANNED_TRACKS {
            partial_error = true;
            break;
        }

        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => {
                partial_error = true;
                continue;
            }
        };

        if entry.file_type().is_symlink() || !entry.file_type().is_file() {
            continue;
        }

        let file_path = entry.path();
        if !has_supported_extension(file_path, SUPPORTED_AUDIO_EXTENSIONS) {
            continue;
        }

        let Ok(meta) = entry.metadata() else {
            partial_error = true;
            continue;
        };
        let file_size = meta.len();
        if file_size > MAX_AUDIO_FILE_BYTES {
            continue;
        }

        let modified_at = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        let Ok(canonical_file) = std::fs::canonicalize(file_path) else {
            partial_error = true;
            continue;
        };
        if !canonical_file.starts_with(&canonical_root) {
            continue;
        }

        let path_str = canonical_file.to_string_lossy().into_owned();
        seen_paths.push(path_str.clone());
        canonical_paths.push(canonical_file.clone());
        progress.scanned += 1;

        // Fast incremental skip if file_size and modified_at match DB
        if let Ok(Some(_)) = check_track_unchanged(db, &path_str, file_size, modified_at) {
            progress.unchanged += 1;
        } else if let Some(rec) = extract_track_metadata(&canonical_file, file_size, modified_at) {
            pending_batch.push(rec);
            if pending_batch.len() >= 100 {
                match upsert_scanned_tracks_batch(db, Some(folder_id), &pending_batch) {
                    Ok((ins, upd, unch)) => {
                        progress.added += ins;
                        progress.updated += upd;
                        progress.unchanged += unch;
                    }
                    Err(_) => partial_error = true,
                }
                pending_batch.clear();
            }
        }

        if progress.scanned.is_multiple_of(25) {
            if let Some(handle) = app {
                let _ = handle.emit("scan-progress", &progress);
            }
        }
    }

    if !pending_batch.is_empty() {
        match upsert_scanned_tracks_batch(db, Some(folder_id), &pending_batch) {
            Ok((ins, upd, unch)) => {
                progress.added += ins;
                progress.updated += upd;
                progress.unchanged += unch;
            }
            Err(_) => partial_error = true,
        }
    }

    let _ = lib_state.register_scanned_tracks(&canonical_paths);

    // Only mark missing files unavailable if scan completed without cancellation or root/traversal errors
    if !progress.cancelled && !partial_error {
        if let Ok(marked) = mark_missing_tracks_unavailable(db, folder_id, &seen_paths) {
            progress.missing = marked;
        }
        let _ = set_folder_last_scanned(db, folder_id);
    }

    progress.finished = true;
    if let Some(handle) = app {
        let _ = handle.emit("scan-progress", &progress);
    }

    Ok(progress)
}

/// Legacy/test helper that scans an authorized directory into an in-memory DB and returns `Vec<TrackInfo>`.
#[cfg(test)]
pub fn scan_authorized_directory_blocking(
    state: &AuthorizedLibraryState,
    raw_path: &str,
) -> Result<Vec<TrackInfo>, String> {
    let db = Database::open_in_memory().map_err(|e| e.message)?;
    let ctrl = ScanControlState::default();
    let canonical_root = state.resolve_authorized_directory(raw_path)?;
    let folder = crate::database::repositories::library_repo::add_music_folder(
        &db,
        &canonical_root.to_string_lossy(),
    )
    .map_err(|e| e.message)?;
    scan_folder_into_db(state, &db, &ctrl, folder.id, raw_path, None)?;
    let page = crate::database::repositories::library_repo::query_tracks(
        &db,
        &LibraryQuery {
            limit: Some(5000),
            ..Default::default()
        },
    )
    .map_err(|e| e.message)?;
    Ok(page.tracks)
}

#[cfg(test)]
pub fn encode_optimized_image(raw_bytes: &[u8]) -> Option<String> {
    encode_optimized_image_with_variant(raw_bytes, ArtworkVariant::Full).map(|(uri, _)| uri)
}

pub fn encode_optimized_image_with_variant(
    raw_bytes: &[u8],
    variant: ArtworkVariant,
) -> Option<(String, Option<Vec<u8>>)> {
    let max_dimension = variant.max_dimension();
    let quality = variant.quality();
    const MAX_DECODE_DIMENSION: u32 = 8192;
    const MAX_DECODE_ALLOC_BYTES: u64 = 64 * 1024 * 1024; // 64 MB
    const MAX_DIRECT_BYTES: usize = 350 * 1024; // 350 KB

    if raw_bytes.is_empty() || raw_bytes.len() > MAX_ARTWORK_INPUT_BYTES {
        return None;
    }

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODE_DIMENSION);
    limits.max_image_height = Some(MAX_DECODE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOC_BYTES);

    let mut reader = ImageReader::new(Cursor::new(raw_bytes))
        .with_guessed_format()
        .ok()?;
    let format = reader.format()?;
    reader.limits(limits.clone());

    if variant == ArtworkVariant::Full
        && raw_bytes.len() <= MAX_DIRECT_BYTES
        && matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
        )
    {
        let (width, height) = reader.into_dimensions().ok()?;
        if width == 0
            || height == 0
            || width > MAX_DECODE_DIMENSION
            || height > MAX_DECODE_DIMENSION
        {
            return None;
        }
        let mime = match format {
            ImageFormat::Png => "image/png",
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::WebP => "image/webp",
            _ => return None,
        };
        let b64 = general_purpose::STANDARD.encode(raw_bytes);
        let cacheable_jpeg = if format == ImageFormat::Jpeg {
            Some(raw_bytes.to_vec())
        } else {
            None
        };
        return Some((format!("data:{mime};base64,{b64}"), cacheable_jpeg));
    }

    let mut decode_reader = ImageReader::new(Cursor::new(raw_bytes))
        .with_guessed_format()
        .ok()?;
    decode_reader.limits(limits);

    let img = decode_reader.decode().ok()?;
    let (width, height) = (img.width(), img.height());
    if width == 0 || height == 0 {
        return None;
    }

    let resized = if width > max_dimension || height > max_dimension {
        img.resize(
            max_dimension,
            max_dimension,
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };

    let mut output = Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, quality);
    if encoder.encode_image(&resized).is_ok() {
        let optimized_bytes = output.into_inner();
        let b64 = general_purpose::STANDARD.encode(&optimized_bytes);
        return Some((
            format!("data:image/jpeg;base64,{b64}"),
            Some(optimized_bytes),
        ));
    }

    None
}

pub fn get_album_art_blocking(
    state: &AuthorizedLibraryState,
    disk_cache: Option<&DiskArtworkCache>,
    track_id: Option<&str>,
    raw_path: Option<&str>,
    variant: ArtworkVariant,
) -> Result<Option<String>, String> {
    let _permit = state.artwork_limiter.acquire()?;
    let (resolved_id, file_path) = state.resolve_authorized_track(track_id, raw_path)?;
    let (file_size, modified_at) = file_fingerprint(&file_path);

    if let Some(cache) = disk_cache {
        if let Some(hit) = cache.get(&resolved_id, file_size, modified_at, variant) {
            return Ok(Some(hit));
        }
    }

    let extract_and_cache = |raw: &[u8]| -> Option<String> {
        let (uri, jpeg_opt) = encode_optimized_image_with_variant(raw, variant)?;
        if let (Some(cache), Some(jpeg)) = (disk_cache, jpeg_opt) {
            cache.put_jpeg(&resolved_id, file_size, modified_at, variant, &jpeg);
        }
        Some(uri)
    };

    if let Ok(tagged_file) = Probe::open(&file_path).and_then(|p| p.read()) {
        if let Some(tag) = tagged_file.primary_tag() {
            if let Some(picture) = tag
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first())
            {
                if let Some(art) = extract_and_cache(picture.data()) {
                    return Ok(Some(art));
                }
            }
        }

        for tag in tagged_file.tags() {
            if let Some(picture) = tag
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| tag.pictures().first())
            {
                if let Some(art) = extract_and_cache(picture.data()) {
                    return Ok(Some(art));
                }
            }
        }
    }

    if let Some(parent) = file_path.parent() {
        let cover_names = [
            "cover.jpg",
            "cover.png",
            "cover.jpeg",
            "cover.webp",
            "folder.jpg",
            "folder.png",
            "folder.jpeg",
            "folder.webp",
            "front.jpg",
            "front.png",
            "front.jpeg",
            "front.webp",
            "album.jpg",
            "album.png",
            "album.jpeg",
            "album.webp",
            "albumart.jpg",
            "albumartsmall.jpg",
        ];

        for name in &cover_names {
            let candidate = parent.join(name);
            if let Ok(valid_cover) = state.validate_cover_file(&candidate, parent) {
                if let Ok(bytes) = std::fs::read(&valid_cover) {
                    if let Some(art) = extract_and_cache(&bytes) {
                        return Ok(Some(art));
                    }
                }
            }
        }

        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.filter_map(|e| e.ok()) {
                let p = entry.path();
                if let Some(file_name) = p.file_name().and_then(|s| s.to_str()) {
                    let lower_name = file_name.to_lowercase();
                    if cover_names
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&lower_name))
                    {
                        if let Ok(valid_cover) = state.validate_cover_file(&p, parent) {
                            if let Ok(bytes) = std::fs::read(&valid_cover) {
                                if let Some(art) = extract_and_cache(&bytes) {
                                    return Ok(Some(art));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(None)
}
