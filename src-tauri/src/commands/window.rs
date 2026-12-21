use crate::database::repositories::settings_repo;
use crate::database::Database;
use crate::fs_security::AuthorizedLibraryState;
use crate::platform;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;

#[tauri::command]
pub fn toggle_fullscreen(window: tauri::Window) -> Result<bool, String> {
    let is_fullscreen = window.is_fullscreen().map_err(|e| e.to_string())?;
    window
        .set_fullscreen(!is_fullscreen)
        .map_err(|e| e.to_string())?;
    Ok(!is_fullscreen)
}

#[tauri::command]
pub fn set_fullscreen(window: tauri::Window, fullscreen: bool) -> Result<(), String> {
    window.set_fullscreen(fullscreen).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn minimize_window(window: tauri::Window) -> Result<(), String> {
    window.minimize().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn maximize_window(window: tauri::Window) -> Result<(), String> {
    let is_maximized = window.is_maximized().map_err(|e| e.to_string())?;
    if is_maximized {
        window.unmaximize().map_err(|e| e.to_string())?;
    } else {
        window.maximize().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn close_window(
    window: tauri::Window,
    db: State<'_, Arc<Database>>,
    app_handle: AppHandle,
) -> Result<(), String> {
    let close_to_tray = settings_repo::get_setting(&db, "close_to_tray")
        .ok()
        .flatten()
        .map(|v| v == "true")
        .unwrap_or(false);

    if close_to_tray {
        window.hide().map_err(|e| e.to_string())?;
    } else {
        app_handle.exit(0);
    }
    Ok(())
}

#[tauri::command]
pub fn send_app_to_tray(app_handle: AppHandle) {
    if let Some(window) = app_handle.get_webview_window("main") {
        let _ = window.hide();
    }
}

#[tauri::command]
pub fn show_in_explorer(
    track_id: Option<String>,
    path: Option<String>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<(), String> {
    let (_, canonical_path) =
        library.resolve_authorized_track(track_id.as_deref(), path.as_deref())?;
    platform::show_in_file_manager(&canonical_path).map_err(Into::into)
}

#[tauri::command]
pub fn get_default_music_directory(app: AppHandle) -> Option<String> {
    platform::resolve_default_music_dir(&app)
}

#[tauri::command]
pub fn send_desktop_notification(
    app: AppHandle,
    title: String,
    body: String,
) -> Result<(), String> {
    if title.trim().is_empty() || body.trim().is_empty() {
        return Ok(());
    }
    if let Err(err) = app
        .notification()
        .builder()
        .title(&title)
        .body(&body)
        .show()
    {
        eprintln!("Desktop notification unavailable: {err}");
    }
    Ok(())
}
