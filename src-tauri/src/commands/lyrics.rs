use crate::fs_security::{validate_and_read_lyrics_import, AuthorizedLibraryState};
use crate::lyrics::get_lyrics_blocking;
use crate::models::LocalLyrics;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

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
pub async fn import_lyrics_file(app: AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(selected) = app
            .dialog()
            .file()
            .set_title("Import lyrics")
            .add_filter("Lyrics", &["lrc", "txt"])
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|e| e.to_string())?;
        validate_and_read_lyrics_import(&path.to_string_lossy()).map(Some)
    })
    .await
    .map_err(|_| "Background lyrics import task failed.".to_string())?
}
