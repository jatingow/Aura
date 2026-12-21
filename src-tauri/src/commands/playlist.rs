use crate::database::repositories::playlist_repo;
use crate::database::Database;
use crate::models::{PlaylistEntry, PlaylistSummary, TrackInfo};
use std::sync::Arc;
use tauri::State;

#[tauri::command]
pub fn create_playlist(
    name: String,
    db: State<'_, Arc<Database>>,
) -> Result<PlaylistSummary, String> {
    playlist_repo::create_playlist(&db, &name).map_err(|e| e.message)
}

#[tauri::command]
pub fn rename_playlist(
    playlist_id: i64,
    new_name: String,
    db: State<'_, Arc<Database>>,
) -> Result<(), String> {
    playlist_repo::rename_playlist(&db, playlist_id, &new_name).map_err(|e| e.message)
}

#[tauri::command]
pub fn delete_playlist(playlist_id: i64, db: State<'_, Arc<Database>>) -> Result<(), String> {
    playlist_repo::delete_playlist(&db, playlist_id).map_err(|e| e.message)
}

#[tauri::command]
pub fn list_playlists(db: State<'_, Arc<Database>>) -> Result<Vec<PlaylistSummary>, String> {
    playlist_repo::list_playlists(&db).map_err(|e| e.message)
}

#[tauri::command]
pub fn get_playlist_tracks(
    playlist_id: i64,
    db: State<'_, Arc<Database>>,
) -> Result<Vec<PlaylistEntry>, String> {
    playlist_repo::get_playlist_tracks(&db, playlist_id).map_err(|e| e.message)
}

#[tauri::command]
pub fn add_track_to_playlist(
    playlist_id: i64,
    track_id: String,
    db: State<'_, Arc<Database>>,
) -> Result<i64, String> {
    playlist_repo::add_track_to_playlist(&db, playlist_id, &track_id).map_err(|e| e.message)
}

#[tauri::command]
pub fn remove_playlist_entry(
    playlist_id: i64,
    entry_id: i64,
    db: State<'_, Arc<Database>>,
) -> Result<(), String> {
    playlist_repo::remove_playlist_entry(&db, playlist_id, entry_id).map_err(|e| e.message)
}

#[tauri::command]
pub fn reorder_playlist_tracks(
    playlist_id: i64,
    ordered_entry_ids: Vec<i64>,
    db: State<'_, Arc<Database>>,
) -> Result<(), String> {
    playlist_repo::reorder_playlist_tracks(&db, playlist_id, &ordered_entry_ids)
        .map_err(|e| e.message)
}

#[tauri::command]
pub fn toggle_favorite(track_id: String, db: State<'_, Arc<Database>>) -> Result<bool, String> {
    playlist_repo::toggle_favorite(&db, &track_id).map_err(|e| e.message)
}

#[tauri::command]
pub fn list_favorites(db: State<'_, Arc<Database>>) -> Result<Vec<TrackInfo>, String> {
    playlist_repo::list_favorites(&db).map_err(|e| e.message)
}
