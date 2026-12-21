use crate::artwork_cache::DiskArtworkCache;
use crate::audio::{self, AudioState};
use crate::database::repositories::{library_repo, settings_repo};
use crate::database::Database;
use crate::dsp::equalizer::EqPreset;
use crate::dsp::{DspConfig, DspSharedState};
use crate::fs_security::AuthorizedLibraryState;
use crate::library::ScanControlState;
use crate::media_controls::MediaControlsState;
use crate::platform;
use crate::watcher::LibraryWatcherState;
use std::sync::Arc;
use tauri::{App, Manager};

pub fn initialize_managed_state(app: &App) -> Result<(), String> {
    let dirs = platform::resolve_app_directories(app.handle()).map_err(|e| e.message)?;

    let storage_path = dirs.data_dir.join("authorized_library.json");
    let db_path = dirs.data_dir.join("aura_library.db");
    let art_cache_dir = dirs.cache_dir.join("artwork_cache");

    let db = Arc::new(Database::open_at(&db_path).map_err(|e| e.message)?);
    let lib_state = Arc::new(AuthorizedLibraryState::with_storage(storage_path));
    // A database restore cannot grant new roots; removed folders also cannot
    // retain their old persisted authorization. Preserve pre-SQLite roots only
    // on the very first migration, so legacy libraries can be scanned.
    if settings_repo::get_setting(&db, "legacy_localstorage_migrated_v1")
        .map_err(String::from)?
        .as_deref()
        == Some("true")
    {
        let folders = library_repo::list_music_folders(&db).map_err(String::from)?;
        for root in lib_state.authorized_directories()? {
            if !folders.iter().any(|f| f.enabled && f.path == root) {
                lib_state.revoke_directory(&root)?;
            }
        }
    }
    let scan_ctrl = Arc::new(ScanControlState::default());
    let watcher = Arc::new(LibraryWatcherState::default());
    let art_cache = Arc::new(DiskArtworkCache::new(art_cache_dir));
    let dsp = Arc::new(DspSharedState::default());

    if let Ok(Some(raw_cfg)) = settings_repo::get_setting(&db, "dsp_config") {
        if let Ok(mut parsed) = serde_json::from_str::<DspConfig>(&raw_cfg) {
            parsed.visualizer_active = false; // Always start with visualizer off until opened
            parsed.clamp();
            dsp.update_config(|c| *c = parsed);
        }
    }
    if let Ok(Some(raw_presets)) = settings_repo::get_setting(&db, "eq_custom_presets") {
        if let Ok(parsed) = serde_json::from_str::<Vec<EqPreset>>(&raw_presets) {
            if let Ok(mut guard) = dsp.custom_presets.lock() {
                *guard = parsed;
            }
        }
    }

    let audio_state = AudioState::with_dsp(Arc::clone(&dsp));
    let media_controls = Arc::new(MediaControlsState::default());

    // Restore preferred audio output device if saved
    if let Ok(Some(pref_dev)) = settings_repo::get_setting(&db, "preferred_audio_device") {
        if pref_dev != "default" && !pref_dev.trim().is_empty() {
            let _ = audio::select_audio_device(&audio_state, Some(pref_dev));
        }
    }

    let auto_watch = settings_repo::get_setting(&db, "auto_watch_enabled")
        .ok()
        .flatten()
        .map(|v| v != "false")
        .unwrap_or(true);

    watcher.set_enabled(auto_watch, &db, &lib_state, Some(app.handle().clone()));

    media_controls.initialize(app.handle());

    app.manage(audio_state);
    app.manage(dsp);
    app.manage(lib_state);
    app.manage(db);
    app.manage(scan_ctrl);
    app.manage(watcher);
    app.manage(art_cache);
    app.manage(media_controls);
    Ok(())
}
