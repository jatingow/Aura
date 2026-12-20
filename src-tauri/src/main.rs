#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod commands;
mod error;
mod fs_security;
mod library;
mod lyrics;
mod models;
mod platform;
#[cfg(test)]
mod playback_tests;
#[cfg(test)]
mod security_tests;
mod state;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            state::initialize_managed_state(app)?;
            platform::setup_system_tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::authorize_music_directory,
            commands::library::get_authorized_directories,
            commands::library::scan_directory,
            commands::library::get_album_art,
            commands::lyrics::get_lyrics,
            commands::lyrics::save_lyrics_sidecar,
            commands::lyrics::import_lyrics_file,
            commands::audio::play_audio,
            commands::audio::pause_audio,
            commands::audio::resume_audio,
            commands::audio::stop_audio,
            commands::audio::seek_by,
            commands::audio::get_playback_position,
            commands::audio::get_playback_state,
            commands::audio::seek_to,
            commands::audio::set_volume,
            commands::audio::refresh_audio_device,
            commands::window::send_app_to_tray,
            commands::window::show_in_explorer,
            commands::window::toggle_fullscreen,
            commands::window::set_fullscreen,
            commands::window::minimize_window,
            commands::window::maximize_window,
            commands::window::close_window
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
