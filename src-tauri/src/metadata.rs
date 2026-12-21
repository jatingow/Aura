//! Explicit, local tag editing. Work on a staged copy and only replace the
//! selected audio file once Lofty can read the resulting tags again.
use crate::artwork_cache::file_fingerprint;
use crate::database::{repositories::library_repo, Database};
use crate::fs_security::{AuthorizedLibraryState, MAX_ARTWORK_INPUT_BYTES};
use crate::library::extract_track_metadata;
use crate::models::TrackInfo;
use base64::{engine::general_purpose, Engine as _};
use image::{ImageFormat, ImageReader, Limits};
use lofty::{
    config::WriteOptions,
    file::{AudioFile, TaggedFileExt},
    picture::{Picture, PictureType},
    probe::Probe,
    tag::{Accessor, ItemKey, Tag, TagExt, TagType},
};
use serde::Deserialize;
use std::{
    fs,
    io::{Cursor, Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataEdit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    /// Zero clears a number; omitted fields are left untouched.
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub cover_base64: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataEditRequest {
    pub track_id: String,
    pub expected_file_size: u64,
    pub expected_modified_at: i64,
    pub edit: MetadataEdit,
}

fn validated_text(value: &str, required: bool) -> Result<&str, String> {
    let text = value.trim();
    if text.len() > 4096 || text.chars().any(char::is_control) || (required && text.is_empty()) {
        return Err("Metadata must be at most 4096 bytes, without control characters. Title cannot be empty.".into());
    }
    Ok(text)
}

fn cover_picture(encoded: &str) -> Result<Picture, String> {
    if encoded.len() > MAX_ARTWORK_INPUT_BYTES.div_ceil(3) * 4 {
        return Err("Cover image must be smaller than 10 MB.".into());
    }
    let raw = general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| "Invalid cover image data.")?;
    if raw.is_empty() || raw.len() > MAX_ARTWORK_INPUT_BYTES {
        return Err("Cover image must be smaller than 10 MB.".into());
    }
    let mut reader = ImageReader::new(Cursor::new(raw))
        .with_guessed_format()
        .map_err(|_| "Could not identify cover image.")?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err("Choose a PNG or JPEG image.".into());
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| "Invalid or oversized cover image.")?;
    // Normalize and discard unrelated image metadata before embedding.
    let image = if image.width() > 2048 || image.height() > 2048 {
        image.resize(2048, 2048, image::imageops::FilterType::Lanczos3)
    } else {
        image
    };
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92)
        .encode_image(&image)
        .map_err(|_| "Could not encode cover image.")?;
    let mut picture = Picture::from_reader(&mut Cursor::new(jpeg)).map_err(|e| e.to_string())?;
    picture.set_pic_type(PictureType::CoverFront);
    Ok(picture)
}

fn apply_edit(tag: &mut Tag, edit: &MetadataEdit) -> Result<Option<Vec<u8>>, String> {
    for (key, value) in [
        (ItemKey::TrackTitle, &edit.title),
        (ItemKey::TrackArtist, &edit.artist),
        (ItemKey::AlbumTitle, &edit.album),
        (ItemKey::AlbumArtist, &edit.album_artist),
        (ItemKey::Genre, &edit.genre),
    ] {
        if let Some(value) = value {
            let value = validated_text(value, key == ItemKey::TrackTitle)?;
            if value.is_empty() {
                tag.remove_key(key);
            } else if !tag.insert_text(key, value.to_owned()) {
                return Err(
                    "This audio format does not support one of the requested fields.".into(),
                );
            }
        }
    }
    if [edit.track_number, edit.disc_number]
        .into_iter()
        .flatten()
        .any(|n| n > 9999)
    {
        return Err("Track and disc numbers must be between 1 and 9999 (or blank).".into());
    }
    if let Some(number) = edit.track_number {
        if number == 0 {
            tag.remove_track();
        } else {
            tag.set_track(number);
        }
    }
    if let Some(number) = edit.disc_number {
        if number == 0 {
            tag.remove_disk();
        } else {
            tag.set_disk(number);
        }
    }
    if let Some(encoded) = &edit.cover_base64 {
        let picture = cover_picture(encoded)?;
        let bytes = picture.data().to_vec();
        tag.remove_picture_type(PictureType::CoverFront);
        // MP4 cover atoms do not store picture types; all are read as Other.
        if tag.tag_type() == TagType::Mp4Ilst {
            tag.remove_picture_type(PictureType::Other);
        }
        tag.push_picture(picture);
        return Ok(Some(bytes));
    }
    Ok(None)
}

fn verify_edit(
    tag: &Tag,
    edit: &MetadataEdit,
    expected_cover: Option<&[u8]>,
) -> Result<(), String> {
    for (key, expected) in [
        (ItemKey::TrackTitle, &edit.title),
        (ItemKey::TrackArtist, &edit.artist),
        (ItemKey::AlbumTitle, &edit.album),
        (ItemKey::AlbumArtist, &edit.album_artist),
        (ItemKey::Genre, &edit.genre),
    ] {
        if let Some(expected) = expected {
            if tag.get_string(key).unwrap_or("").trim() != expected.trim() {
                return Err("The audio format could not preserve the requested metadata.".into());
            }
        }
    }
    if edit
        .track_number
        .is_some_and(|n| tag.track().unwrap_or(0) != n)
        || edit
            .disc_number
            .is_some_and(|n| tag.disk().unwrap_or(0) != n)
        || expected_cover
            .is_some_and(|expected| !tag.pictures().iter().any(|p| p.data() == expected))
    {
        return Err(
            "The audio format could not preserve the requested track numbers or cover.".into(),
        );
    }
    Ok(())
}

pub fn update_track_metadata(
    db: &Database,
    security: &AuthorizedLibraryState,
    track_id: &str,
    expected_file_size: u64,
    expected_modified_at: i64,
    edit: &MetadataEdit,
) -> Result<TrackInfo, String> {
    let original = library_repo::get_track_by_id(db, track_id)
        .map_err(|e| e.message)?
        .filter(|track| track.is_available)
        .ok_or("Track is not in the available music library.")?;
    let (_, path) = security.resolve_authorized_track(None, Some(&original.path))?;
    if path != Path::new(&original.path) {
        return Err("The stored track path changed. Rescan the music folder.".into());
    }
    let before = fs::metadata(&path).map_err(|e| e.to_string())?;
    let fingerprint = (expected_file_size, expected_modified_at);
    if before.permissions().readonly()
        || (original.file_size, original.modified_at) != fingerprint
        || file_fingerprint(&path) != fingerprint
    {
        return Err(
            "Track is read-only or has changed since the editor opened. Rescan and try again."
                .into(),
        );
    }
    let mut source = fs::File::open(&path).map_err(|e| e.to_string())?;
    // Use a same-directory temporary file with a non-audio extension so scans
    // and watchers will not treat the partial copy as a track.
    let parent = path.parent().ok_or("Track has no parent directory.")?;
    let mut staged = tempfile::Builder::new()
        .prefix(".aura-tag-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|e| format!("Could not stage a writable copy: {e}"))?;
    let copied = std::io::copy(
        &mut (&mut source).take(expected_file_size.saturating_add(1)),
        staged.as_file_mut(),
    )
    .map_err(|e| e.to_string())?;
    if copied != expected_file_size {
        return Err("Track changed during copy. Original preserved.".into());
    }
    drop(source);
    staged
        .as_file_mut()
        .seek(SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    let mut tagged = Probe::new(staged.as_file_mut())
        .guess_file_type()
        .map_err(|e| format!("Could not identify audio format: {e}"))?
        .read()
        .map_err(|e| format!("Could not read audio tags: {e}"))?;
    let tag_type = tagged.primary_tag_type();
    if !tagged.tag_support(tag_type).is_writable() {
        return Err("Tag editing is unsupported for this audio format.".into());
    }
    let original_duration = tagged.properties().duration();
    if tagged.primary_tag().is_none() {
        let mut tag = tagged
            .first_tag()
            .cloned()
            .unwrap_or_else(|| Tag::new(tag_type));
        tag.re_map(tag_type);
        tagged.insert_tag(tag);
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or("Could not initialize audio tags.")?;
    let expected_cover = apply_edit(tag, edit)?;
    staged
        .as_file_mut()
        .seek(SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    tag.save_to(staged.as_file_mut(), WriteOptions::default())
        .map_err(|e| format!("Could not write tags: {e}"))?;
    staged
        .as_file_mut()
        .seek(SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    let verified = Probe::new(staged.as_file_mut())
        .guess_file_type()
        .map_err(|e| format!("Edited file format could not be verified: {e}"))?
        .read()
        .map_err(|e| format!("Edited file could not be verified: {e}"))?;
    if verified
        .properties()
        .duration()
        .abs_diff(original_duration)
        .as_millis()
        > 100
    {
        return Err("Edited copy failed audio duration verification; original preserved.".into());
    }
    verify_edit(
        verified
            .primary_tag()
            .ok_or("Edited copy has no readable primary tag.")?,
        edit,
        expected_cover.as_deref(),
    )?;
    staged
        .as_file()
        .set_permissions(before.permissions())
        .map_err(|e| e.to_string())?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    // Re-check the authorization and original fingerprint immediately before replacement.
    let (_, checked) = security.resolve_authorized_track(None, Some(&original.path))?;
    if checked != path || file_fingerprint(&path) != fingerprint {
        return Err(
            "The track changed while its tags were being edited. Original preserved.".into(),
        );
    }
    staged
        .persist(&path)
        .map_err(|e| format!("Could not replace original audio file: {}", e.error))?;
    let (size, modified) = file_fingerprint(&path);
    let record = extract_track_metadata(&path, size, modified)
        .ok_or("Tags were saved, but library refresh failed. Rescan the folder.")?;
    library_repo::refresh_edited_track(db, original.folder_id, &record).map_err(|e| {
        format!(
            "Tags were saved, but library refresh failed: {}. Rescan the folder.",
            e.message
        )
    })?;
    library_repo::get_track_by_id(db, track_id)
        .map_err(|e| e.message)?
        .ok_or("Tags saved, but track could not be reloaded.".into())
}
