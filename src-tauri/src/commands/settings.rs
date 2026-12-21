use crate::database::repositories::settings_repo::{self, CachedLyricsRecord};
use crate::database::Database;
use crate::fs_security::{has_supported_extension, AuthorizedLibraryState};
use crate::models::{LegacyMigrationPayload, MigrationReport};
use std::collections::HashMap;
use std::sync::Arc;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

#[tauri::command]
pub fn get_setting(key: String, db: State<'_, Arc<Database>>) -> Result<Option<String>, String> {
    settings_repo::get_setting(&db, &key).map_err(|e| e.message)
}

#[tauri::command]
pub fn set_setting(key: String, value: String, db: State<'_, Arc<Database>>) -> Result<(), String> {
    if !settings_repo::is_user_setting(&key) || value.len() > 16_384 {
        return Err("Invalid or read-only setting.".into());
    }
    settings_repo::set_setting(&db, &key, &value).map_err(|e| e.message)
}

#[tauri::command]
pub fn get_all_settings(db: State<'_, Arc<Database>>) -> Result<HashMap<String, String>, String> {
    settings_repo::get_all_settings(&db).map_err(|e| e.message)
}

#[tauri::command]
pub fn get_cached_lyrics_db(
    track_id: String,
    db: State<'_, Arc<Database>>,
) -> Result<Option<CachedLyricsRecord>, String> {
    settings_repo::get_cached_lyrics(&db, &track_id).map_err(|e| e.message)
}

#[tauri::command]
pub fn save_cached_lyrics_db(
    track_id: String,
    source: String,
    is_synced: bool,
    raw_lrc: Option<String>,
    plain_lyrics: Option<String>,
    db: State<'_, Arc<Database>>,
) -> Result<(), String> {
    settings_repo::save_cached_lyrics(
        &db,
        &track_id,
        &source,
        is_synced,
        raw_lrc.as_deref(),
        plain_lyrics.as_deref(),
    )
    .map_err(|e| e.message)
}

#[tauri::command]
pub fn get_cached_lyrics_count_db(db: State<'_, Arc<Database>>) -> Result<usize, String> {
    settings_repo::get_cached_lyrics_count(&db).map_err(String::from)
}

#[tauri::command]
pub fn set_lyrics_offset_db(
    track_id: String,
    offset_ms: i64,
    db: State<'_, Arc<Database>>,
) -> Result<(), String> {
    settings_repo::set_lyrics_offset(&db, &track_id, offset_ms).map_err(String::from)
}

#[tauri::command]
pub fn clear_lyrics_cache_db(db: State<'_, Arc<Database>>) -> Result<usize, String> {
    settings_repo::clear_lyrics_cache(&db).map_err(|e| e.message)
}

#[tauri::command]
pub fn migrate_legacy_data(
    payload: LegacyMigrationPayload,
    db: State<'_, Arc<Database>>,
) -> Result<MigrationReport, String> {
    settings_repo::migrate_legacy_data(&db, &payload).map_err(|e| e.message)
}

#[tauri::command]
pub async fn backup_database(app: AppHandle, db: State<'_, Arc<Database>>) -> Result<bool, String> {
    let db = Arc::clone(db.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let Some(selection) = app
            .dialog()
            .file()
            .set_title("Backup Aura database")
            .set_file_name("aura_library_backup.db")
            .add_filter("SQLite", &["db", "sqlite"])
            .blocking_save_file()
        else {
            return Ok(false);
        };
        let path = selection.into_path().map_err(|e| e.to_string())?;
        if !has_supported_extension(&path, &["db", "sqlite"]) {
            return Err("Backup must have a .db or .sqlite extension.".into());
        }
        db.backup_to(&path).map_err(String::from)?;
        Ok(true)
    })
    .await
    .map_err(|_| "Database backup task failed.".to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn restore_database(
    app: AppHandle,
    db: State<'_, Arc<Database>>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
    scan: State<'_, Arc<crate::library::ScanControlState>>,
    watcher: State<'_, Arc<crate::watcher::LibraryWatcherState>>,
    audio: State<'_, crate::audio::AudioState>,
) -> Result<bool, String> {
    let picker = app.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        let Some(selection) = picker.dialog().file().set_title("Restore Aura backup")
            .add_filter("SQLite", &["db", "sqlite"]).blocking_pick_file() else { return Ok(None); };
        if !picker.dialog().message("Restore this database? Aura will save a recovery backup, replace the library, and restart. Unapproved folders will need to be selected again.")
            .title("Restore Aura").buttons(MessageDialogButtons::OkCancel).blocking_show() { return Ok(None); }
        selection.into_path().map(Some).map_err(|e| e.to_string())
    }).await.map_err(|_| "Restore picker failed.".to_string())??;
    let Some(path) = selected else {
        return Ok(false);
    };
    if !has_supported_extension(&path, &["db", "sqlite"]) {
        return Err("Restore requires a .db or .sqlite file.".into());
    }
    let approved = library.authorized_directories()?;
    let dirs = crate::platform::resolve_app_directories(&app).map_err(String::from)?;
    let db = Arc::clone(db.inner());
    let runtime_db = Arc::clone(&db);
    // Stop playback and prevent continued filesystem updates during replacement.
    use std::sync::atomic::Ordering;
    if scan.restoring.swap(true, Ordering::AcqRel) {
        return Err("Restore already in progress.".into());
    }
    scan.request_cancel();
    let auto_watch = watcher.is_enabled();
    watcher.set_enabled(false, &runtime_db, library.inner(), None);
    let scan_arc = Arc::clone(scan.inner());
    let _ = crate::audio::stop_audio(&audio);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let _operation = scan_arc
            .operation
            .lock()
            .map_err(|_| "Scan lock is unavailable.".to_string())?;
        std::fs::create_dir_all(&dirs.backup_dir).map_err(|e| e.to_string())?;
        let recovery = dirs.backup_dir.join(format!(
            "before_restore_{}.db",
            crate::database::repositories::library_repo::now_ms()
        ));
        db.backup_to(&recovery).map_err(String::from)?;
        db.restore_authorized(&path, Some(&approved))
            .map_err(String::from)
    })
    .await
    .unwrap_or_else(|_| Err("Database restore task failed.".to_string()));
    if let Err(err) = result {
        scan.restoring.store(false, Ordering::Release);
        watcher.set_enabled(auto_watch, &runtime_db, library.inner(), Some(app.clone()));
        return Err(err);
    }
    app.request_restart();
    Ok(true)
}
