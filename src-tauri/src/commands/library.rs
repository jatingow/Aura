use crate::artwork_cache::{ArtworkVariant, DiskArtworkCache};
use crate::database::repositories::{library_repo, settings_repo};
use crate::database::Database;
use crate::fs_security::AuthorizedLibraryState;
use crate::library::{get_album_art_blocking, scan_folder_into_db, ScanControlState};
use crate::models::{
    AlbumSummary, ArtistSummary, GenreSummary, LibraryQuery, MusicFolderRecord, PaginatedTracks,
    ScanProgressEvent,
};
use crate::watcher::LibraryWatcherState;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

#[tauri::command]
pub async fn authorize_music_directory(
    state: State<'_, Arc<AuthorizedLibraryState>>,
    db: State<'_, Arc<Database>>,
    watcher: State<'_, Arc<LibraryWatcherState>>,
    app: AppHandle,
) -> Result<Option<String>, String> {
    let picker_app = app.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        picker_app
            .dialog()
            .file()
            .set_title("Add authorized music folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|_| "Folder picker failed.".to_string())?;
    let Some(selected) = selected else {
        return Ok(None);
    };
    let path = selected.into_path().map_err(|e| e.to_string())?;
    let prior = state.authorized_directories()?;
    let canonical = state.authorize_directory(&path.to_string_lossy())?;
    let canonical_str = canonical.to_string_lossy().into_owned();
    if let Err(err) = library_repo::add_music_folder(&db, &canonical_str) {
        if !prior.contains(&canonical_str) {
            let _ = state.revoke_directory(&canonical_str);
        }
        return Err(err.message);
    }
    watcher.restart(&db, state.inner(), Some(app));
    Ok(Some(canonical_str))
}

#[tauri::command]
pub fn get_authorized_directories(
    state: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<Vec<String>, String> {
    state.authorized_directories()
}

#[tauri::command]
pub fn list_music_folders(db: State<'_, Arc<Database>>) -> Result<Vec<MusicFolderRecord>, String> {
    library_repo::list_music_folders(&db).map_err(|e| e.message)
}

#[tauri::command]
pub fn remove_music_folder(
    folder_id: i64,
    db: State<'_, Arc<Database>>,
    state: State<'_, Arc<AuthorizedLibraryState>>,
    watcher: State<'_, Arc<LibraryWatcherState>>,
    scan: State<'_, Arc<ScanControlState>>,
    app: AppHandle,
) -> Result<(), String> {
    let _operation = scan.begin_scan()?;
    watcher.stop();
    let result = library_repo::remove_music_folder(&db, folder_id)
        .map_err(|e| e.message)
        .and_then(|removed_path| state.revoke_directory(&removed_path));
    watcher.restart(&db, state.inner(), Some(app));
    result
}

#[tauri::command]
pub async fn scan_directory(
    path: String,
    state: State<'_, Arc<AuthorizedLibraryState>>,
    db: State<'_, Arc<Database>>,
    scan_ctrl: State<'_, Arc<ScanControlState>>,
    app: AppHandle,
) -> Result<ScanProgressEvent, String> {
    let lib = Arc::clone(state.inner());
    let db_arc = Arc::clone(db.inner());
    let ctrl = Arc::clone(scan_ctrl.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _scan = ctrl.begin_scan()?;
        let canonical = lib.resolve_authorized_directory(&path)?;
        let canonical_str = canonical.to_string_lossy().into_owned();
        if !lib.authorized_directories()?.contains(&canonical_str) {
            return Err("Select this folder through the native folder picker first.".into());
        }
        let folder =
            library_repo::add_music_folder(&db_arc, &canonical_str).map_err(|e| e.message)?;
        scan_folder_into_db(&lib, &db_arc, &ctrl, folder.id, &canonical_str, Some(&app))
    })
    .await
    .map_err(|_| "Background directory scan task failed.".to_string())?
}

#[tauri::command]
pub async fn scan_all_folders(
    state: State<'_, Arc<AuthorizedLibraryState>>,
    db: State<'_, Arc<Database>>,
    scan_ctrl: State<'_, Arc<ScanControlState>>,
    app: AppHandle,
) -> Result<Vec<ScanProgressEvent>, String> {
    let lib = Arc::clone(state.inner());
    let db_arc = Arc::clone(db.inner());
    let ctrl = Arc::clone(scan_ctrl.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _scan = ctrl.begin_scan()?;
        let folders = library_repo::list_music_folders(&db_arc).map_err(|e| e.message)?;
        let mut results = Vec::new();
        for folder in folders {
            if !folder.enabled || ctrl.is_cancelled() {
                continue;
            }
            match scan_folder_into_db(&lib, &db_arc, &ctrl, folder.id, &folder.path, Some(&app)) {
                Ok(ev) => results.push(ev),
                Err(err) => return Err(err),
            }
        }
        Ok(results)
    })
    .await
    .map_err(|_| "Background scan task failed.".to_string())?
}

#[tauri::command]
pub fn cancel_scan(scan_ctrl: State<'_, Arc<ScanControlState>>) -> Result<(), String> {
    scan_ctrl.request_cancel();
    Ok(())
}

#[tauri::command]
pub fn set_auto_watch(
    enabled: bool,
    db: State<'_, Arc<Database>>,
    state: State<'_, Arc<AuthorizedLibraryState>>,
    watcher: State<'_, Arc<LibraryWatcherState>>,
    app: AppHandle,
) -> Result<(), String> {
    settings_repo::set_setting(
        &db,
        "auto_watch_enabled",
        if enabled { "true" } else { "false" },
    )
    .map_err(|e| e.message)?;
    watcher.set_enabled(enabled, db.inner(), state.inner(), Some(app));
    Ok(())
}

#[tauri::command]
pub fn get_auto_watch(watcher: State<'_, Arc<LibraryWatcherState>>) -> bool {
    watcher.is_enabled()
}

#[tauri::command]
pub async fn query_tracks(
    query: LibraryQuery,
    db: State<'_, Arc<Database>>,
) -> Result<PaginatedTracks, String> {
    let db_arc = Arc::clone(db.inner());
    tauri::async_runtime::spawn_blocking(move || {
        library_repo::query_tracks(&db_arc, &query).map_err(|e| e.message)
    })
    .await
    .map_err(|_| "Database query task failed.".to_string())?
}

#[tauri::command]
pub async fn list_artists(db: State<'_, Arc<Database>>) -> Result<Vec<ArtistSummary>, String> {
    let db_arc = Arc::clone(db.inner());
    tauri::async_runtime::spawn_blocking(move || {
        library_repo::list_artists(&db_arc).map_err(|e| e.message)
    })
    .await
    .map_err(|_| "Database query task failed.".to_string())?
}

#[tauri::command]
pub async fn list_albums(db: State<'_, Arc<Database>>) -> Result<Vec<AlbumSummary>, String> {
    let db_arc = Arc::clone(db.inner());
    tauri::async_runtime::spawn_blocking(move || {
        library_repo::list_albums(&db_arc).map_err(|e| e.message)
    })
    .await
    .map_err(|_| "Database query task failed.".to_string())?
}

#[tauri::command]
pub async fn list_genres(db: State<'_, Arc<Database>>) -> Result<Vec<GenreSummary>, String> {
    let db_arc = Arc::clone(db.inner());
    tauri::async_runtime::spawn_blocking(move || {
        library_repo::list_genres(&db_arc).map_err(|e| e.message)
    })
    .await
    .map_err(|_| "Database query task failed.".to_string())?
}

#[tauri::command]
pub async fn get_album_art(
    track_id: Option<String>,
    path: Option<String>,
    variant: Option<String>,
    state: State<'_, Arc<AuthorizedLibraryState>>,
    disk_cache: State<'_, Arc<DiskArtworkCache>>,
) -> Result<Option<String>, String> {
    let lib = Arc::clone(state.inner());
    let cache = Arc::clone(disk_cache.inner());
    let art_variant = ArtworkVariant::from_opt(variant.as_deref());
    tauri::async_runtime::spawn_blocking(move || {
        get_album_art_blocking(
            &lib,
            Some(&cache),
            track_id.as_deref(),
            path.as_deref(),
            art_variant,
        )
    })
    .await
    .map_err(|_| "Background album art task failed.".to_string())?
}

#[tauri::command]
pub fn clear_artwork_cache(disk_cache: State<'_, Arc<DiskArtworkCache>>) -> Result<usize, String> {
    disk_cache.clear().map_err(|e| e.message)
}

#[tauri::command]
pub async fn update_track_metadata(
    request: crate::metadata::MetadataEditRequest,
    state: State<'_, Arc<AuthorizedLibraryState>>,
    db: State<'_, Arc<Database>>,
    watcher: State<'_, Arc<LibraryWatcherState>>,
    scan: State<'_, Arc<ScanControlState>>,
    disk_cache: State<'_, Arc<DiskArtworkCache>>,
    app: AppHandle,
) -> Result<crate::models::TrackInfo, String> {
    let lib = Arc::clone(state.inner());
    let db = Arc::clone(db.inner());
    let watcher = Arc::clone(watcher.inner());
    let scan = Arc::clone(scan.inner());
    let cache = Arc::clone(disk_cache.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let _operation = scan.begin_scan()?;
        watcher.stop();
        let result = crate::metadata::update_track_metadata(
            &db,
            &lib,
            &request.track_id,
            request.expected_file_size,
            request.expected_modified_at,
            &request.edit,
        );
        if let Ok(updated) = &result {
            cache.invalidate_fingerprint(
                &updated.id,
                request.expected_file_size,
                request.expected_modified_at,
            );
            cache.invalidate_fingerprint(&updated.id, updated.file_size, updated.modified_at);
        }
        watcher.restart(&db, &lib, Some(app));
        result
    })
    .await
    .map_err(|_| "Metadata editing task failed.".to_string())?
}
