#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod artwork_cache;
mod audio;
mod commands;
mod database;
#[cfg(test)]
mod database_tests;
mod dsp;
#[cfg(test)]
mod dsp_tests;
mod error;
mod fs_security;
mod library;
mod lyrics;
mod media_controls;
mod metadata;
mod models;
#[cfg(test)]
mod perf_bench;
mod platform;
#[cfg(test)]
mod playback_tests;
#[cfg(test)]
mod security_tests;
mod state;
mod watcher;

use tauri::Manager;

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            state::initialize_managed_state(app)?;
            platform::setup_system_tray(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::authorize_music_directory,
            commands::library::get_authorized_directories,
            commands::library::list_music_folders,
            commands::library::remove_music_folder,
            commands::library::scan_directory,
            commands::library::scan_all_folders,
            commands::library::cancel_scan,
            commands::library::set_auto_watch,
            commands::library::get_auto_watch,
            commands::library::query_tracks,
            commands::library::list_artists,
            commands::library::list_albums,
            commands::library::list_genres,
            commands::library::get_album_art,
            commands::library::update_track_metadata,
            commands::library::clear_artwork_cache,
            commands::lyrics::get_lyrics,
            commands::lyrics::save_lyrics_sidecar,
            commands::lyrics::import_lyrics_file,
            commands::playlist::create_playlist,
            commands::playlist::rename_playlist,
            commands::playlist::delete_playlist,
            commands::playlist::list_playlists,
            commands::playlist::get_playlist_tracks,
            commands::playlist::add_track_to_playlist,
            commands::playlist::remove_playlist_entry,
            commands::playlist::reorder_playlist_tracks,
            commands::playlist::toggle_favorite,
            commands::playlist::list_favorites,
            commands::history::get_analytics_summary,
            commands::history::clear_listening_history,
            commands::settings::get_setting,
            commands::settings::set_setting,
            commands::settings::get_all_settings,
            commands::settings::get_cached_lyrics_db,
            commands::settings::save_cached_lyrics_db,
            commands::settings::clear_lyrics_cache_db,
            commands::settings::get_cached_lyrics_count_db,
            commands::settings::set_lyrics_offset_db,
            commands::settings::migrate_legacy_data,
            commands::settings::backup_database,
            commands::settings::restore_database,
            commands::audio::play_audio,
            commands::audio::queue_next_gapless,
            commands::audio::cancel_gapless,
            commands::audio::crossfade_to_track,
            commands::audio::pause_audio,
            commands::audio::resume_audio,
            commands::audio::stop_audio,
            commands::audio::seek_by,
            commands::audio::get_playback_position,
            commands::audio::get_playback_state,
            commands::audio::seek_to,
            commands::audio::set_volume,
            commands::audio::refresh_audio_device,
            commands::audio::list_audio_devices,
            commands::audio::select_audio_device,
            commands::audio::has_native_media_controls,
            commands::window::send_app_to_tray,
            commands::window::show_in_explorer,
            commands::window::toggle_fullscreen,
            commands::window::set_fullscreen,
            commands::window::minimize_window,
            commands::window::maximize_window,
            commands::window::close_window,
            commands::window::get_default_music_directory,
            commands::window::send_desktop_notification,
            commands::dsp::get_dsp_config,
            commands::dsp::update_dsp_config,
            commands::dsp::get_eq_presets,
            commands::dsp::save_custom_eq_preset,
            commands::dsp::rename_custom_eq_preset,
            commands::dsp::delete_custom_eq_preset,
            commands::dsp::get_visualization_frame,
            commands::dsp::set_visualizer_active,
            commands::dsp::get_track_waveform,
            commands::dsp::get_audio_technical_info
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(media) =
                app_handle.try_state::<std::sync::Arc<media_controls::MediaControlsState>>()
            {
                media.shutdown();
            }
            if let Some(watcher) =
                app_handle.try_state::<std::sync::Arc<watcher::LibraryWatcherState>>()
            {
                watcher.stop();
            }
        }
    });
}
