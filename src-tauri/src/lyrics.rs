use crate::fs_security::{AuthorizedLibraryState, MAX_LYRICS_BYTES};
use crate::models::LocalLyrics;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::ItemKey;

pub fn get_lyrics_blocking(
    state: &AuthorizedLibraryState,
    track_id: Option<&str>,
    raw_path: Option<&str>,
) -> Result<Option<LocalLyrics>, String> {
    let (_, file_path) = state.resolve_authorized_track(track_id, raw_path)?;

    if let Ok(lrc_path) = state.validate_sidecar_read(&file_path) {
        if let Ok(content) = std::fs::read_to_string(&lrc_path) {
            if !content.trim().is_empty() && !content.contains('\0') {
                return Ok(Some(LocalLyrics {
                    lyrics: content,
                    source: "sidecar".to_string(),
                }));
            }
        }
    }

    if let Ok(tagged_file) = Probe::open(&file_path).and_then(|p| p.read()) {
        for tag in tagged_file.tags() {
            if let Some(lyrics) = tag
                .get_string(ItemKey::Lyrics)
                .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
            {
                if !lyrics.trim().is_empty() && lyrics.len() <= MAX_LYRICS_BYTES {
                    return Ok(Some(LocalLyrics {
                        lyrics: lyrics.to_string(),
                        source: "embedded".to_string(),
                    }));
                }
            }
        }
    }

    Ok(None)
}
