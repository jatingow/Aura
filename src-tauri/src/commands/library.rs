use crate::fs_security::AuthorizedLibraryState;
use crate::library::{get_album_art_blocking, scan_authorized_directory_blocking};
use crate::models::TrackInfo;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn authorize_music_directory(
    path: String,
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<String, String> {
    let canonical = state.authorize_directory(&path)?;
    Ok(canonical.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn get_authorized_directories(
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<Vec<String>, String> {
    state.authorized_directories()
}

#[tauri::command]
pub async fn scan_directory(
    path: String,
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<Vec<TrackInfo>, String> {
    let lib = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || scan_authorized_directory_blocking(&lib, &path))
        .await
        .map_err(|_| "Background directory scan task failed.".to_string())?
}

#[tauri::command]
pub async fn get_album_art(
    track_id: Option<String>,
    path: Option<String>,
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<Option<String>, String> {
    let lib = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        get_album_art_blocking(&lib, track_id.as_deref(), path.as_deref())
    })
    .await
    .map_err(|_| "Background album art task failed.".to_string())?
}
