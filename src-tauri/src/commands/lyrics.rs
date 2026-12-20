use crate::fs_security::{validate_and_read_lyrics_import, AuthorizedLibraryState};
use crate::lyrics::get_lyrics_blocking;
use crate::models::LocalLyrics;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub async fn get_lyrics(
    track_id: Option<String>,
    path: Option<String>,
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<Option<LocalLyrics>, String> {
    let lib = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        get_lyrics_blocking(&lib, track_id.as_deref(), path.as_deref())
    })
    .await
    .map_err(|_| "Background lyrics lookup task failed.".to_string())?
}

#[tauri::command]
pub async fn save_lyrics_sidecar(
    track_id: Option<String>,
    path: Option<String>,
    lyrics: String,
    overwrite: Option<bool>,
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<(), String> {
    let lib = Arc::clone(state.inner());
    let allow_overwrite = overwrite.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || {
        lib.save_authorized_sidecar(
            track_id.as_deref(),
            path.as_deref(),
            &lyrics,
            allow_overwrite,
        )
    })
    .await
    .map_err(|_| "Background lyrics save task failed.".to_string())?
}

#[tauri::command]
pub async fn import_lyrics_file(file_path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || validate_and_read_lyrics_import(&file_path))
        .await
        .map_err(|_| "Background lyrics import task failed.".to_string())?
}
