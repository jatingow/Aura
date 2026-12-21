use crate::database::repositories::library_repo::{now_ms, row_to_track_info, TRACK_SELECT_SQL};
use crate::database::Database;
use crate::error::AppError;
use crate::models::{PlaylistEntry, PlaylistSummary, TrackInfo};
use rusqlite::{params, OptionalExtension};

pub fn create_playlist(db: &Database, name: &str) -> Result<PlaylistSummary, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return Err(AppError::validation(
            "Playlist name must be between 1 and 120 characters.",
        ));
    }
    let conn = db.lock_conn()?;
    let ts = now_ms();
    conn.execute(
        "INSERT INTO playlists (name, created_at, updated_at) VALUES (?1, ?2, ?2);",
        params![trimmed, ts],
    )
    .map_err(|e| AppError::io(format!("Failed to create playlist: {e}")))?;

    let id = conn.last_insert_rowid();
    Ok(PlaylistSummary {
        id,
        name: trimmed.to_string(),
        track_count: 0,
        total_duration_ms: 0,
        created_at: ts,
        updated_at: ts,
    })
}

pub fn rename_playlist(db: &Database, playlist_id: i64, new_name: &str) -> Result<(), AppError> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() || trimmed.len() > 120 {
        return Err(AppError::validation(
            "Playlist name must be between 1 and 120 characters.",
        ));
    }
    let conn = db.lock_conn()?;
    let changed = conn
        .execute(
            "UPDATE playlists SET name = ?1, updated_at = ?2 WHERE id = ?3;",
            params![trimmed, now_ms(), playlist_id],
        )
        .map_err(|e| AppError::io(format!("Failed to rename playlist: {e}")))?;
    if changed == 0 {
        return Err(AppError::validation("Playlist not found."));
    }
    Ok(())
}

pub fn delete_playlist(db: &Database, playlist_id: i64) -> Result<(), AppError> {
    let conn = db.lock_conn()?;
    let changed = conn
        .execute("DELETE FROM playlists WHERE id = ?1;", params![playlist_id])
        .map_err(|e| AppError::io(format!("Failed to delete playlist: {e}")))?;
    if changed == 0 {
        return Err(AppError::validation("Playlist not found."));
    }
    Ok(())
}

pub fn list_playlists(db: &Database) -> Result<Vec<PlaylistSummary>, AppError> {
    let conn = db.lock_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.name,
                    COUNT(pt.id) AS track_count,
                    COALESCE(SUM(t.duration_ms), 0) AS total_duration_ms,
                    p.created_at, p.updated_at
             FROM playlists p
             LEFT JOIN playlist_tracks pt ON pt.playlist_id = p.id
             LEFT JOIN tracks t ON t.id = pt.track_id
             GROUP BY p.id
             ORDER BY p.updated_at DESC, p.id DESC;",
        )
        .map_err(|e| AppError::io(format!("Failed to prepare playlist query: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(PlaylistSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                track_count: row.get::<_, i64>(2)?.max(0) as u64,
                total_duration_ms: row.get::<_, i64>(3)?.max(0) as u64,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })
        .map_err(|e| AppError::io(format!("Failed to query playlists: {e}")))?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| AppError::io(format!("Playlist row error: {e}")))?);
    }
    Ok(list)
}

pub fn get_playlist_tracks(
    db: &Database,
    playlist_id: i64,
) -> Result<Vec<PlaylistEntry>, AppError> {
    let conn = db.lock_conn()?;
    let sql = format!(
        "SELECT pt.id AS entry_id, pt.playlist_id, pt.position, sub.*
         FROM playlist_tracks pt
         JOIN ({TRACK_SELECT_SQL}) sub ON sub.id = pt.track_id
         WHERE pt.playlist_id = ?1
         ORDER BY pt.position ASC, pt.id ASC;"
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::io(format!("Failed to prepare playlist tracks query: {e}")))?;

    let rows = stmt
        .query_map(params![playlist_id], |row| {
            Ok(PlaylistEntry {
                entry_id: row.get("entry_id")?,
                playlist_id: row.get("playlist_id")?,
                position: row.get("position")?,
                track: row_to_track_info(row)?,
            })
        })
        .map_err(|e| AppError::io(format!("Failed to query playlist tracks: {e}")))?;

    let mut entries = Vec::new();
    for r in rows {
        entries.push(r.map_err(|e| AppError::io(format!("Playlist entry error: {e}")))?);
    }
    Ok(entries)
}

pub fn add_track_to_playlist(
    db: &Database,
    playlist_id: i64,
    track_id: &str,
) -> Result<i64, AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start add-to-playlist transaction: {e}")))?;

    let exists: Option<i64> = tx
        .query_row(
            "SELECT id FROM playlists WHERE id = ?1;",
            params![playlist_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to verify playlist: {e}")))?;
    if exists.is_none() {
        return Err(AppError::validation("Playlist not found."));
    }

    let next_pos: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_tracks WHERE playlist_id = ?1;",
            params![playlist_id],
            |r| r.get(0),
        )
        .map_err(|e| AppError::io(format!("Failed to compute playlist position: {e}")))?;

    let ts = now_ms();
    tx.execute(
        "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at)
         VALUES (?1, ?2, ?3, ?4);",
        params![playlist_id, track_id, next_pos, ts],
    )
    .map_err(|e| AppError::io(format!("Failed to add track to playlist: {e}")))?;

    let entry_id = tx.last_insert_rowid();
    tx.execute(
        "UPDATE playlists SET updated_at = ?1 WHERE id = ?2;",
        params![ts, playlist_id],
    )
    .map_err(|e| AppError::io(format!("Failed to update playlist timestamp: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit playlist addition: {e}")))?;

    Ok(entry_id)
}

pub fn remove_playlist_entry(
    db: &Database,
    playlist_id: i64,
    entry_id: i64,
) -> Result<(), AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start remove-entry transaction: {e}")))?;

    let changed = tx
        .execute(
            "DELETE FROM playlist_tracks WHERE id = ?1 AND playlist_id = ?2;",
            params![entry_id, playlist_id],
        )
        .map_err(|e| AppError::io(format!("Failed to remove playlist entry: {e}")))?;
    if changed == 0 {
        return Err(AppError::validation("Playlist entry not found."));
    }

    // Re-normalize positions cleanly
    let mut ids: Vec<i64> = Vec::new();
    {
        let mut stmt = tx
            .prepare("SELECT id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position ASC, id ASC;")
            .map_err(|e| AppError::io(format!("Failed to prepare reindex query: {e}")))?;
        let rows = stmt
            .query_map(params![playlist_id], |r| r.get(0))
            .map_err(|e| AppError::io(format!("Failed to read playlist entries: {e}")))?;
        for r in rows {
            ids.push(r.map_err(|e| AppError::io(format!("Row error: {e}")))?);
        }
    }
    for (idx, id) in ids.into_iter().enumerate() {
        tx.execute(
            "UPDATE playlist_tracks SET position = ?1 WHERE id = ?2;",
            params![idx as i64, id],
        )
        .map_err(|e| AppError::io(format!("Failed to update position: {e}")))?;
    }

    tx.execute(
        "UPDATE playlists SET updated_at = ?1 WHERE id = ?2;",
        params![now_ms(), playlist_id],
    )
    .map_err(|e| AppError::io(format!("Failed to update playlist timestamp: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit playlist removal: {e}")))?;
    Ok(())
}

pub fn reorder_playlist_tracks(
    db: &Database,
    playlist_id: i64,
    ordered_entry_ids: &[i64],
) -> Result<(), AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start reorder transaction: {e}")))?;

    for (idx, entry_id) in ordered_entry_ids.iter().enumerate() {
        tx.execute(
            "UPDATE playlist_tracks SET position = ?1 WHERE id = ?2 AND playlist_id = ?3;",
            params![idx as i64, entry_id, playlist_id],
        )
        .map_err(|e| AppError::io(format!("Failed to reorder playlist entry: {e}")))?;
    }

    tx.execute(
        "UPDATE playlists SET updated_at = ?1 WHERE id = ?2;",
        params![now_ms(), playlist_id],
    )
    .map_err(|e| AppError::io(format!("Failed to update playlist timestamp: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit playlist reorder: {e}")))?;
    Ok(())
}

pub fn toggle_favorite(db: &Database, track_id: &str) -> Result<bool, AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start favorite transaction: {e}")))?;

    let exists: Option<String> = tx
        .query_row(
            "SELECT track_id FROM favorites WHERE track_id = ?1;",
            params![track_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to query favorite: {e}")))?;

    let is_now_fav = if exists.is_some() {
        tx.execute(
            "DELETE FROM favorites WHERE track_id = ?1;",
            params![track_id],
        )
        .map_err(|e| AppError::io(format!("Failed to remove favorite: {e}")))?;
        false
    } else {
        tx.execute(
            "INSERT INTO favorites (track_id, added_at) VALUES (?1, ?2);",
            params![track_id, now_ms()],
        )
        .map_err(|e| AppError::io(format!("Failed to add favorite: {e}")))?;
        true
    };

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit favorite toggle: {e}")))?;
    Ok(is_now_fav)
}

pub fn list_favorites(db: &Database) -> Result<Vec<TrackInfo>, AppError> {
    let conn = db.lock_conn()?;
    let sql = format!(
        "{TRACK_SELECT_SQL}
         JOIN favorites f ON f.track_id = t.id
         ORDER BY f.added_at DESC;"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::io(format!("Failed to prepare favorites query: {e}")))?;
    let rows = stmt
        .query_map([], row_to_track_info)
        .map_err(|e| AppError::io(format!("Failed to query favorites: {e}")))?;
    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| AppError::io(format!("Favorite row error: {e}")))?);
    }
    Ok(list)
}
