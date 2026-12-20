fn main() {
    let attributes =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "scan_directory",
            "authorize_music_directory",
            "get_authorized_directories",
            "get_album_art",
            "get_lyrics",
            "save_lyrics_sidecar",
            "import_lyrics_file",
            "play_audio",
            "pause_audio",
            "resume_audio",
            "stop_audio",
            "seek_by",
            "get_playback_position",
            "get_playback_state",
            "seek_to",
            "set_volume",
            "refresh_audio_device",
            "send_app_to_tray",
            "show_in_explorer",
            "toggle_fullscreen",
            "set_fullscreen",
            "minimize_window",
            "maximize_window",
            "close_window",
        ]));

    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("failed to run tauri-build: {error}");
    }
}
