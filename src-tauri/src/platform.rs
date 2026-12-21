use crate::error::AppError;
use std::path::{Path, PathBuf};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    App, AppHandle, Emitter, Manager,
};

#[cfg(target_os = "windows")]
pub fn strip_verbatim_prefix(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s.into_owned()
    }
}

#[allow(dead_code)]
pub struct AppDirectories {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
    pub backup_dir: PathBuf,
}

pub fn resolve_app_directories(app: &AppHandle) -> Result<AppDirectories, AppError> {
    let data_dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| AppError::platform(format!("Could not resolve app data directory: {e}")))?;
    let cache_dir = app
        .path()
        .app_cache_dir()
        .unwrap_or_else(|_| data_dir.join("cache"));
    let log_dir = app
        .path()
        .app_log_dir()
        .unwrap_or_else(|_| data_dir.join("logs"));
    let backup_dir = data_dir.join("backups");

    Ok(AppDirectories {
        data_dir,
        cache_dir,
        log_dir,
        backup_dir,
    })
}

pub fn resolve_default_music_dir(app: &AppHandle) -> Option<String> {
    app.path()
        .audio_dir()
        .ok()
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
}

pub fn show_in_file_manager(canonical_path: &Path) -> Result<(), AppError> {
    if !canonical_path.exists() {
        return Err(AppError::validation("Audio file does not exist on disk."));
    }

    #[cfg(target_os = "windows")]
    {
        let display_path = strip_verbatim_prefix(canonical_path);
        std::process::Command::new("explorer")
            .args(["/select,", &display_path])
            .spawn()
            .map_err(|error| {
                AppError::platform(format!("Could not open File Explorer: {error}"))
            })?;
    }

    #[cfg(target_os = "linux")]
    {
        // Try standard freedesktop FileManager1 ShowItems via gdbus (no shell interpolation)
        let uri = format!("file://{}", canonical_path.to_string_lossy());
        let gdbus_arg = format!("['{}']", uri.replace('\'', "%27"));
        let selected = std::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowItems",
                &gdbus_arg,
                "",
            ])
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false);

        if !selected {
            let parent = canonical_path
                .parent()
                .ok_or_else(|| AppError::platform("Could not determine parent directory."))?;
            std::process::Command::new("xdg-open")
                .arg(parent)
                .spawn()
                .map_err(|error| {
                    AppError::platform(format!("Could not open file manager: {error}"))
                })?;
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = canonical_path;

    Ok(())
}

pub fn show_and_focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn setup_system_tray(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    let show_i = MenuItem::with_id(app, "show", "Show / Hide Aura", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let play_pause_i = MenuItem::with_id(app, "play_pause", "Play / Pause", true, None::<&str>)?;
    let next_i = MenuItem::with_id(app, "next", "Next Track", true, None::<&str>)?;
    let prev_i = MenuItem::with_id(app, "prev", "Previous Track", true, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_i = MenuItem::with_id(app, "quit", "Quit Aura", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &show_i,
            &sep1,
            &play_pause_i,
            &next_i,
            &prev_i,
            &sep2,
            &quit_i,
        ],
    )?;

    let mut tray_builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Aura Music Player");
    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }

    if let Err(err) = tray_builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "quit" => {
                app.exit(0);
            }
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    if window.is_visible().unwrap_or(false) {
                        let _ = window.hide();
                    } else {
                        show_and_focus_main_window(app);
                    }
                }
            }
            "play_pause" => {
                let _ = app.emit(
                    "native-media-action",
                    crate::media_controls::NativeMediaActionEvent {
                        action: "play_pause".to_string(),
                        position_secs: None,
                    },
                );
            }
            "next" => {
                let _ = app.emit(
                    "native-media-action",
                    crate::media_controls::NativeMediaActionEvent {
                        action: "next".to_string(),
                        position_secs: None,
                    },
                );
            }
            "prev" => {
                let _ = app.emit(
                    "native-media-action",
                    crate::media_controls::NativeMediaActionEvent {
                        action: "prev".to_string(),
                        position_secs: None,
                    },
                );
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                show_and_focus_main_window(tray.app_handle());
            }
        })
        .build(app)
    {
        // Desktop environments without StatusNotifier/AppIndicator tray support must not crash startup
        eprintln!("System tray unavailable on this desktop environment: {err}");
    }

    Ok(())
}
