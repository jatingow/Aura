use crate::audio::{
    get_playback_position as engine_get_position, get_playback_state as engine_get_state,
    pause_audio as engine_pause, play_audio as engine_play,
    refresh_audio_device as engine_refresh_device, resume_audio as engine_resume,
    seek_by as engine_seek_by, seek_to as engine_seek_to, set_volume as engine_set_volume,
    stop_audio as engine_stop, AudioState,
};
use crate::fs_security::AuthorizedLibraryState;
use crate::models::PlaybackStateSnapshot;
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn play_audio(
    track_id: Option<String>,
    path: Option<String>,
    state: State<'_, AudioState>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<PlaybackStateSnapshot, String> {
    engine_play(track_id, path, &state, &library).map_err(Into::into)
}

#[tauri::command]
pub fn pause_audio(state: State<'_, AudioState>) -> Result<PlaybackStateSnapshot, String> {
    engine_pause(&state).map_err(Into::into)
}

#[tauri::command]
pub fn resume_audio(state: State<'_, AudioState>) -> Result<PlaybackStateSnapshot, String> {
    engine_resume(&state).map_err(Into::into)
}

#[tauri::command]
pub fn stop_audio(state: State<'_, AudioState>) -> Result<PlaybackStateSnapshot, String> {
    engine_stop(&state).map_err(Into::into)
}

#[tauri::command]
pub fn seek_by(state: State<'_, AudioState>, offset: f64) -> Result<PlaybackStateSnapshot, String> {
    engine_seek_by(&state, offset).map_err(Into::into)
}

#[tauri::command]
pub fn get_playback_position(state: State<'_, AudioState>) -> Result<f64, String> {
    engine_get_position(&state).map_err(Into::into)
}

#[tauri::command]
pub fn get_playback_state(state: State<'_, AudioState>) -> Result<PlaybackStateSnapshot, String> {
    engine_get_state(&state).map_err(Into::into)
}

#[tauri::command]
pub fn seek_to(
    state: State<'_, AudioState>,
    position: f64,
) -> Result<PlaybackStateSnapshot, String> {
    engine_seek_to(&state, position).map_err(Into::into)
}

#[tauri::command]
pub fn set_volume(state: State<'_, AudioState>, volume: f32) -> Result<(), String> {
    engine_set_volume(&state, volume).map_err(Into::into)
}

#[tauri::command]
pub fn refresh_audio_device(state: State<'_, AudioState>) -> Result<PlaybackStateSnapshot, String> {
    engine_refresh_device(&state).map_err(Into::into)
}
