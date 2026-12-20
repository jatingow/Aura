use crate::fs_security::{
    has_supported_extension, AuthorizedLibraryState, MAX_ARTWORK_INPUT_BYTES, MAX_AUDIO_FILE_BYTES,
    MAX_SCANNED_TRACKS, SUPPORTED_AUDIO_EXTENSIONS,
};
use crate::models::TrackInfo;
use base64::{engine::general_purpose, Engine as _};
use image::{ImageFormat, ImageReader, Limits};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use std::io::Cursor;
use std::path::PathBuf;
use walkdir::WalkDir;

pub fn scan_authorized_directory_blocking(
    state: &AuthorizedLibraryState,
    raw_path: &str,
) -> Result<Vec<TrackInfo>, String> {
    let _permit = state.scan_limiter.acquire()?;
    let canonical_root = state.resolve_authorized_directory(raw_path)?;

    let mut scanned_entries: Vec<(PathBuf, String, String, String, f64)> = Vec::new();
    let mut canonical_paths: Vec<PathBuf> = Vec::new();

    for entry in WalkDir::new(&canonical_root)
        .follow_links(false)
        .max_depth(32)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if scanned_entries.len() >= MAX_SCANNED_TRACKS {
            break;
        }
        if entry.file_type().is_symlink() || !entry.file_type().is_file() {
            continue;
        }

        let file_path = entry.path();
        if !has_supported_extension(file_path, SUPPORTED_AUDIO_EXTENSIONS) {
            continue;
        }

        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > MAX_AUDIO_FILE_BYTES {
            continue;
        }

        let Ok(canonical_file) = std::fs::canonicalize(file_path) else {
            continue;
        };
        if !canonical_file.starts_with(&canonical_root) {
            continue;
        }

        if let Ok(tagged_file) = Probe::open(&canonical_file).and_then(|p| p.read()) {
            let tag = tagged_file
                .primary_tag()
                .or_else(|| tagged_file.first_tag());

            let title = tag
                .and_then(|t| t.title().map(|s| s.into_owned()))
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Unknown Title".to_string());
            let artist = tag
                .and_then(|t| t.artist().map(|s| s.into_owned()))
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Unknown Artist".to_string());
            let album = tag
                .and_then(|t| t.album().map(|s| s.into_owned()))
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Unknown Album".to_string());
            let duration = tagged_file.properties().duration().as_secs_f64();

            canonical_paths.push(canonical_file.clone());
            scanned_entries.push((canonical_file, title, artist, album, duration));
        }
    }

    let registered = state.register_scanned_tracks(&canonical_paths)?;
    let mut tracks = Vec::with_capacity(scanned_entries.len());
    for ((id, registered_path), (_, title, artist, album, duration)) in
        registered.into_iter().zip(scanned_entries)
    {
        tracks.push(TrackInfo {
            id,
            title,
            artist,
            album,
            path: registered_path.to_string_lossy().into_owned(),
            duration,
        });
    }

    Ok(tracks)
}

pub fn encode_optimized_image(raw_bytes: &[u8]) -> Option<String> {
    const MAX_DIMENSION: u32 = 720;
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

    if raw_bytes.len() <= MAX_DIRECT_BYTES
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
        return Some(format!("data:{mime};base64,{b64}"));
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

    let resized = if width > MAX_DIMENSION || height > MAX_DIMENSION {
        img.resize(
            MAX_DIMENSION,
            MAX_DIMENSION,
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };

    let mut output = Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 85);
    if encoder.encode_image(&resized).is_ok() {
        let optimized_bytes = output.into_inner();
        let b64 = general_purpose::STANDARD.encode(&optimized_bytes);
        return Some(format!("data:image/jpeg;base64,{b64}"));
    }

    None
}

pub fn get_album_art_blocking(
    state: &AuthorizedLibraryState,
    track_id: Option<&str>,
    raw_path: Option<&str>,
) -> Result<Option<String>, String> {
    let _permit = state.artwork_limiter.acquire()?;
    let (_, file_path) = state.resolve_authorized_track(track_id, raw_path)?;

    if let Ok(tagged_file) = Probe::open(&file_path).and_then(|p| p.read()) {
        if let Some(tag) = tagged_file.primary_tag() {
            if let Some(picture) = tag.pictures().first() {
                if let Some(art) = encode_optimized_image(picture.data()) {
                    return Ok(Some(art));
                }
            }
        }

        for tag in tagged_file.tags() {
            if let Some(picture) = tag.pictures().first() {
                if let Some(art) = encode_optimized_image(picture.data()) {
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
                    if let Some(art) = encode_optimized_image(&bytes) {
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
                                if let Some(art) = encode_optimized_image(&bytes) {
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
