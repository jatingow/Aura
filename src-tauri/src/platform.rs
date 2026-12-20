use crate::error::AppError;
use std::path::Path;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    App, Manager,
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

pub fn show_in_file_manager(canonical_path: &Path) -> Result<(), AppError> {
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
        if let Some(parent) = canonical_path.parent() {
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

pub fn setup_system_tray(app: &App) -> Result<(), Box<dyn std::error::Error>> {
    let show_i = MenuItem::with_id(app, "show", "Show Player", true, None::<&str>)?;
    let quit_i = MenuItem::with_id(app, "quit", "Quit Vibe Engine", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

    let mut tray_builder = TrayIconBuilder::new().menu(&menu);
    if let Some(icon) = app.default_window_icon() {
        tray_builder = tray_builder.icon(icon.clone());
    }

    let _tray = tray_builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "quit" => std::process::exit(0),
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let tauri::tray::TrayIconEvent::DoubleClick { .. } = event {
                if let Some(window) = tray.app_handle().get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
        })
        .build(app)?;

    Ok(())
}
