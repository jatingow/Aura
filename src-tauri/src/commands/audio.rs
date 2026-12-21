use crate::artwork_cache::{file_fingerprint, ArtworkVariant, DiskArtworkCache};
use crate::audio::{
    crossfade_to_track as engine_crossfade, get_playback_position as engine_get_position,
    get_playback_state as engine_get_state, list_audio_devices as engine_list_devices,
    pause_audio as engine_pause, play_audio as engine_play,
    queue_next_gapless as engine_queue_gapless, refresh_audio_device as engine_refresh_device,
    resume_audio as engine_resume, seek_by as engine_seek_by, seek_to as engine_seek_to,
    select_audio_device as engine_select_device, set_volume as engine_set_volume,
    stop_audio as engine_stop, AudioState, ListeningSessionRecord,
};
use crate::database::repositories::{history_repo, library_repo, settings_repo};
use crate::database::Database;
use crate::fs_security::AuthorizedLibraryState;
use crate::media_controls::MediaControlsState;
use crate::models::{AudioDeviceInfo, PlaybackStateSnapshot};
use std::path::Path;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};

fn persist_session_if_present(
    db: &Database,
    session: Option<ListeningSessionRecord>,
    app: &AppHandle,
) {
    if let Some(s) = session {
        if let Err(err) = history_repo::record_or_update_listening_session(
            db,
            s.session_id,
            &s.track_id,
            s.started_at,
            s.ended_at,
            s.listened_ms,
            s.duration_ms,
            s.completed,
            s.skipped,
        ) {
            eprintln!("Could not persist listening session: {err}");
        } else if let Ok(Some(track)) = library_repo::get_track_by_id(db, &s.track_id) {
            let _ = app.emit("track-history-updated", track);
        }
    }
}

fn sync_media_metadata_from_db(
    db: &Database,
    art_cache: &DiskArtworkCache,
    media: &MediaControlsState,
    track_id: &str,
    duration_secs: Option<f64>,
) {
    if !media.metadata_needs_update(track_id) {
        return;
    }
    if let Ok(Some(track)) = library_repo::get_track_by_id(db, track_id) {
        let (size, mtime) = file_fingerprint(Path::new(&track.path));
        let cover_uri = art_cache
            .get_file_uri(&track.id, size, mtime, ArtworkVariant::Full)
            .or_else(|| art_cache.get_file_uri(&track.id, size, mtime, ArtworkVariant::Thumb));
        media.set_metadata(
            &track.title,
            &track.artist,
            &track.album,
            duration_secs.or(Some(track.duration)),
            cover_uri.as_deref(),
        );
    }
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn play_audio(
    app: AppHandle,
    track_id: Option<String>,
    path: Option<String>,
    state: State<'_, AudioState>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
    db: State<'_, Arc<Database>>,
    art_cache: State<'_, Arc<DiskArtworkCache>>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let (snap, prev_session) = engine_play(
        track_id,
        path,
        history_repo::reserve_session_id(&db).map_err(String::from)?,
        &state,
        &library,
    )
    .map_err(String::from)?;
    persist_session_if_present(&db, prev_session, &app);
    if let Some(ref tid) = snap.track_id {
        sync_media_metadata_from_db(&db, &art_cache, &media, tid, snap.duration);
    }
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn queue_next_gapless(
    track_id: Option<String>,
    path: Option<String>,
    expected_session: u64,
    revision: u64,
    db: State<'_, Arc<Database>>,
    state: State<'_, AudioState>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<bool, String> {
    engine_queue_gapless(
        track_id,
        path,
        expected_session,
        revision,
        history_repo::reserve_session_id(&db).map_err(String::from)?,
        &state,
        &library,
    )
    .map_err(String::from)
}

#[tauri::command]
pub fn cancel_gapless(
    expected_session: u64,
    revision: u64,
    state: State<'_, AudioState>,
) -> Result<(), String> {
    crate::audio::cancel_gapless(&state, expected_session, revision).map_err(String::from)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn crossfade_to_track(
    app: AppHandle,
    track_id: Option<String>,
    path: Option<String>,
    crossfade_secs: f32,
    expected_session: u64,
    revision: u64,
    state: State<'_, AudioState>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
    db: State<'_, Arc<Database>>,
    art_cache: State<'_, Arc<DiskArtworkCache>>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let (snap, prev_session) = engine_crossfade(
        track_id,
        path,
        crossfade_secs,
        expected_session,
        revision,
        history_repo::reserve_session_id(&db).map_err(String::from)?,
        &state,
        &library,
    )
    .map_err(String::from)?;
    persist_session_if_present(&db, prev_session, &app);
    if let Some(ref tid) = snap.track_id {
        sync_media_metadata_from_db(&db, &art_cache, &media, tid, snap.duration);
    }
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn pause_audio(
    app: AppHandle,
    state: State<'_, AudioState>,
    db: State<'_, Arc<Database>>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let (snap, session) = engine_pause(&state).map_err(String::from)?;
    persist_session_if_present(&db, session, &app);
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn resume_audio(
    state: State<'_, AudioState>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let snap = engine_resume(&state).map_err(String::from)?;
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn stop_audio(
    app: AppHandle,
    state: State<'_, AudioState>,
    db: State<'_, Arc<Database>>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let (snap, session) = engine_stop(&state).map_err(String::from)?;
    persist_session_if_present(&db, session, &app);
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn seek_by(
    state: State<'_, AudioState>,
    offset: f64,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let snap = engine_seek_by(&state, offset).map_err(String::from)?;
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn get_playback_position(state: State<'_, AudioState>) -> Result<f64, String> {
    engine_get_position(&state).map_err(Into::into)
}

#[tauri::command]
pub fn get_playback_state(
    app: AppHandle,
    state: State<'_, AudioState>,
    db: State<'_, Arc<Database>>,
    art_cache: State<'_, Arc<DiskArtworkCache>>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let (snap, session) = engine_get_state(&state).map_err(String::from)?;
    persist_session_if_present(&db, session, &app);
    if let Some(ref tid) = snap.track_id {
        sync_media_metadata_from_db(&db, &art_cache, &media, tid, snap.duration);
    }
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn seek_to(
    state: State<'_, AudioState>,
    position: f64,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let snap = engine_seek_to(&state, position).map_err(String::from)?;
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn set_volume(state: State<'_, AudioState>, volume: f32) -> Result<(), String> {
    engine_set_volume(&state, volume).map_err(Into::into)
}

#[tauri::command]
pub fn refresh_audio_device(
    state: State<'_, AudioState>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let snap = engine_refresh_device(&state).map_err(String::from)?;
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn list_audio_devices(state: State<'_, AudioState>) -> Result<Vec<AudioDeviceInfo>, String> {
    engine_list_devices(&state).map_err(Into::into)
}

#[tauri::command]
pub fn select_audio_device(
    device_id: Option<String>,
    state: State<'_, AudioState>,
    db: State<'_, Arc<Database>>,
    media: State<'_, Arc<MediaControlsState>>,
) -> Result<PlaybackStateSnapshot, String> {
    let snap = engine_select_device(&state, device_id.clone()).map_err(String::from)?;
    let persisted_val = device_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let _ = settings_repo::set_setting(&db, "preferred_audio_device", persisted_val);
    media.set_playback(snap.status, snap.position);
    Ok(snap)
}

#[tauri::command]
pub fn has_native_media_controls(media: State<'_, Arc<MediaControlsState>>) -> bool {
    media.is_active()
}
