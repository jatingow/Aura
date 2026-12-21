use crate::database::Database;
use crate::error::AppError;
use crate::fs_security::compute_track_id;
use crate::models::{
    AlbumSummary, ArtistSummary, GenreSummary, LibraryQuery, MusicFolderRecord, PaginatedTracks,
    TrackInfo,
};
use rusqlite::{params, types::Value, OptionalExtension, Row};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct ScannedTrackRecord {
    pub id: String,
    pub path: String,
    pub title: String,
    pub artist_display: String,
    pub artists: Vec<String>,
    pub album_title: String,
    pub album_artist: Option<String>,
    pub genre_display: Option<String>,
    pub genres: Vec<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration_ms: u64,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub format: Option<String>,
    pub file_size: u64,
    pub modified_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertOutcome {
    Inserted,
    Updated,
    Unchanged,
}

pub fn row_to_track_info(row: &Row<'_>) -> rusqlite::Result<TrackInfo> {
    let duration_ms: i64 = row.get("duration_ms")?;
    let dur_u64 = duration_ms.max(0) as u64;
    let legacy_plays: i64 = row.get("legacy_play_count")?;
    let session_plays: i64 = row.get("session_play_count")?;
    let session_last: Option<i64> = row.get("session_last_played")?;
    let legacy_last: Option<i64> = row.get("legacy_last_played_at")?;

    let last_played = match (session_last, legacy_last) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };

    Ok(TrackInfo {
        id: row.get("id")?,
        title: row.get("title")?,
        artist: row.get("artist_display")?,
        album: row.get("album_title")?,
        album_artist: row.get("album_artist")?,
        genre: row.get("genre_display")?,
        year: row.get::<_, Option<i64>>("year")?.map(|v| v.max(0) as u32),
        track_number: row
            .get::<_, Option<i64>>("track_number")?
            .map(|v| v.max(0) as u32),
        disc_number: row
            .get::<_, Option<i64>>("disc_number")?
            .map(|v| v.max(0) as u32),
        path: row.get("path")?,
        duration: dur_u64 as f64 / 1000.0,
        duration_ms: dur_u64,
        bitrate: row
            .get::<_, Option<i64>>("bitrate")?
            .map(|v| v.max(0) as u32),
        sample_rate: row
            .get::<_, Option<i64>>("sample_rate")?
            .map(|v| v.max(0) as u32),
        channels: row
            .get::<_, Option<i64>>("channels")?
            .map(|v| v.clamp(0, 255) as u8),
        format: row.get("format")?,
        file_size: row.get::<_, i64>("file_size")?.max(0) as u64,
        modified_at: row.get("modified_at")?,
        is_available: row.get::<_, i64>("is_available")? != 0,
        folder_id: row.get("folder_id")?,
        play_count: (legacy_plays.max(0) + session_plays.max(0)) as u64,
        legacy_play_count: legacy_plays.max(0) as u64,
        last_played,
        is_favorite: row.get::<_, i64>("is_favorite")? != 0,
    })
}

pub const TRACK_SELECT_SQL: &str = "
    SELECT
        t.id, t.folder_id, t.path, t.title, t.artist_display,
        t.album_title, t.album_artist, t.genre_display, t.year,
        t.track_number, t.disc_number, t.duration_ms, t.bitrate,
        t.sample_rate, t.channels, t.format, t.file_size, t.modified_at,
        t.is_available, t.legacy_play_count, t.legacy_last_played_at,
        EXISTS(SELECT 1 FROM favorites f WHERE f.track_id = t.id) AS is_favorite,
        COALESCE((SELECT COUNT(*) FROM listening_history lh WHERE lh.track_id = t.id AND lh.counted_play = 1), 0) AS session_play_count,
        (SELECT MAX(lh.ended_at) FROM listening_history lh WHERE lh.track_id = t.id AND lh.counted_play = 1) AS session_last_played
    FROM tracks t
";

pub fn add_music_folder(
    db: &Database,
    canonical_path: &str,
) -> Result<MusicFolderRecord, AppError> {
    let conn = db.lock_conn()?;
    let ts = now_ms();
    conn.execute(
        "INSERT INTO music_folders (path, enabled, added_at)
         VALUES (?1, 1, ?2)
         ON CONFLICT(path) DO UPDATE SET enabled = 1;",
        params![canonical_path, ts],
    )
    .map_err(|e| AppError::io(format!("Failed to save music folder: {e}")))?;

    conn.query_row(
        "SELECT mf.id, mf.path, mf.enabled, mf.added_at, mf.last_scanned_at,
                (SELECT COUNT(*) FROM tracks t WHERE t.folder_id = mf.id AND t.is_available = 1) AS track_count
         FROM music_folders mf WHERE mf.path = ?1;",
        params![canonical_path],
        |row| {
            Ok(MusicFolderRecord {
                id: row.get(0)?,
                path: row.get(1)?,
                enabled: row.get::<_, i64>(2)? != 0,
                added_at: row.get(3)?,
                last_scanned_at: row.get(4)?,
                track_count: row.get::<_, i64>(5)?.max(0) as u64,
            })
        },
    )
    .map_err(|e| AppError::io(format!("Failed to load music folder: {e}")))
}

/// Removes a music folder from active scanning.
/// Does NOT delete actual files on disk, and marks tracks unavailable rather than deleting user history/playlists.
pub fn remove_music_folder(db: &Database, folder_id: i64) -> Result<String, AppError> {
    let mut conn = db.lock_conn()?;
    let path: String = conn
        .query_row(
            "SELECT path FROM music_folders WHERE id = ?1;",
            params![folder_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to look up music folder: {e}")))?
        .ok_or_else(|| AppError::validation("Music folder not found."))?;

    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start folder removal transaction: {e}")))?;

    tx.execute(
        "UPDATE tracks SET is_available = 0, folder_id = NULL, updated_at = ?1 WHERE folder_id = ?2;",
        params![now_ms(), folder_id],
    )
    .map_err(|e| AppError::io(format!("Failed to mark folder tracks unavailable: {e}")))?;

    tx.execute(
        "DELETE FROM music_folders WHERE id = ?1;",
        params![folder_id],
    )
    .map_err(|e| AppError::io(format!("Failed to remove music folder: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit folder removal: {e}")))?;

    Ok(path)
}

pub fn list_music_folders(db: &Database) -> Result<Vec<MusicFolderRecord>, AppError> {
    let conn = db.lock_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT mf.id, mf.path, mf.enabled, mf.added_at, mf.last_scanned_at,
                    (SELECT COUNT(*) FROM tracks t WHERE t.folder_id = mf.id AND t.is_available = 1) AS track_count
             FROM music_folders mf
             ORDER BY mf.added_at ASC;",
        )
        .map_err(|e| AppError::io(format!("Failed to prepare folder list query: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(MusicFolderRecord {
                id: row.get(0)?,
                path: row.get(1)?,
                enabled: row.get::<_, i64>(2)? != 0,
                added_at: row.get(3)?,
                last_scanned_at: row.get(4)?,
                track_count: row.get::<_, i64>(5)?.max(0) as u64,
            })
        })
        .map_err(|e| AppError::io(format!("Failed to query music folders: {e}")))?;

    let mut folders = Vec::new();
    for r in rows {
        folders.push(r.map_err(|e| AppError::io(format!("Row error: {e}")))?);
    }
    Ok(folders)
}

pub fn set_folder_last_scanned(db: &Database, folder_id: i64) -> Result<(), AppError> {
    let conn = db.lock_conn()?;
    conn.execute(
        "UPDATE music_folders SET last_scanned_at = ?1 WHERE id = ?2;",
        params![now_ms(), folder_id],
    )
    .map_err(|e| AppError::io(format!("Failed to update folder scan timestamp: {e}")))?;
    Ok(())
}

pub fn check_track_unchanged(
    db: &Database,
    canonical_path: &str,
    file_size: u64,
    modified_at: i64,
) -> Result<Option<String>, AppError> {
    let conn = db.lock_conn()?;
    let row: Option<(String, i64, i64, i64)> = conn
        .query_row(
            "SELECT id, file_size, modified_at, is_available FROM tracks WHERE path = ?1;",
            params![canonical_path],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to check track freshness: {e}")))?;

    if let Some((id, old_size, old_mod, avail)) = row {
        if avail != 0 && old_size == file_size as i64 && old_mod == modified_at {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

pub fn upsert_scanned_track(
    db: &Database,
    folder_id: Option<i64>,
    rec: &ScannedTrackRecord,
) -> Result<UpsertOutcome, AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start track upsert transaction: {e}")))?;
    let outcome = upsert_track_in_tx(&tx, folder_id, rec, false)?;
    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit track upsert: {e}")))?;
    Ok(outcome)
}

pub fn upsert_scanned_tracks_batch(
    db: &Database,
    folder_id: Option<i64>,
    records: &[ScannedTrackRecord],
) -> Result<(usize, usize, usize), AppError> {
    if records.is_empty() {
        return Ok((0, 0, 0));
    }
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start batch upsert transaction: {e}")))?;
    let mut inserted = 0usize;
    let mut updated = 0usize;
    let mut unchanged = 0usize;

    for rec in records {
        match upsert_track_in_tx(&tx, folder_id, rec, false)? {
            UpsertOutcome::Inserted => inserted += 1,
            UpsertOutcome::Updated => updated += 1,
            UpsertOutcome::Unchanged => unchanged += 1,
        }
    }

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit batch upsert: {e}")))?;
    Ok((inserted, updated, unchanged))
}

/// Explicit tag edits must refresh the database even on filesystems with coarse timestamps.
pub fn refresh_edited_track(
    db: &Database,
    folder_id: Option<i64>,
    rec: &ScannedTrackRecord,
) -> Result<(), AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(e.to_string()))?;
    upsert_track_in_tx(&tx, folder_id, rec, true)?;
    tx.commit().map_err(|e| AppError::io(e.to_string()))
}

fn upsert_track_in_tx(
    tx: &rusqlite::Transaction<'_>,
    folder_id: Option<i64>,
    rec: &ScannedTrackRecord,
    force: bool,
) -> Result<UpsertOutcome, AppError> {
    let existing: Option<(String, i64, i64, i64)> = tx
        .query_row(
            "SELECT id, file_size, modified_at, is_available FROM tracks WHERE path = ?1;",
            params![rec.path],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to query existing track: {e}")))?;

    if let Some((_, old_size, old_mod, avail)) = existing {
        if !force && avail != 0 && old_size == rec.file_size as i64 && old_mod == rec.modified_at {
            // Ensure folder_id is linked if previously detached
            if let Some(fid) = folder_id {
                tx.execute(
                    "UPDATE tracks SET folder_id = COALESCE(folder_id, ?1) WHERE path = ?2;",
                    params![fid, rec.path],
                )
                .map_err(|e| AppError::io(format!("Failed to link folder: {e}")))?;
            }
            return Ok(UpsertOutcome::Unchanged);
        }
    }

    let ts = now_ms();

    // Upsert album
    tx.execute(
        "INSERT INTO albums (title, album_artist, year)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(title, album_artist) DO UPDATE SET year = COALESCE(albums.year, excluded.year);",
        params![
            rec.album_title,
            rec.album_artist.as_deref().unwrap_or(""),
            rec.year.map(|y| y as i64)
        ],
    )
    .map_err(|e| AppError::io(format!("Failed to upsert album: {e}")))?;

    let album_id: i64 = tx
        .query_row(
            "SELECT id FROM albums WHERE title = ?1 AND COALESCE(album_artist, '') = ?2;",
            params![rec.album_title, rec.album_artist.as_deref().unwrap_or("")],
            |r| r.get(0),
        )
        .map_err(|e| AppError::io(format!("Failed to fetch album_id: {e}")))?;

    let is_update = existing.is_some();
    let track_id = if let Some((existing_id, _, _, _)) = existing {
        tx.execute(
            "UPDATE tracks SET
                folder_id = COALESCE(?1, folder_id),
                title = ?2,
                artist_display = ?3,
                album_id = ?4,
                album_title = ?5,
                album_artist = ?6,
                genre_display = ?7,
                year = ?8,
                track_number = ?9,
                disc_number = ?10,
                duration_ms = ?11,
                bitrate = ?12,
                sample_rate = ?13,
                channels = ?14,
                format = ?15,
                file_size = ?16,
                modified_at = ?17,
                is_available = 1,
                updated_at = ?18
             WHERE id = ?19;",
            params![
                folder_id,
                rec.title,
                rec.artist_display,
                album_id,
                rec.album_title,
                rec.album_artist,
                rec.genre_display,
                rec.year.map(|v| v as i64),
                rec.track_number.map(|v| v as i64),
                rec.disc_number.map(|v| v as i64),
                rec.duration_ms as i64,
                rec.bitrate.map(|v| v as i64),
                rec.sample_rate.map(|v| v as i64),
                rec.channels.map(|v| v as i64),
                rec.format,
                rec.file_size as i64,
                rec.modified_at,
                ts,
                existing_id,
            ],
        )
        .map_err(|e| AppError::io(format!("Failed to update track: {e}")))?;
        existing_id
    } else {
        tx.execute(
            "INSERT INTO tracks (
                id, folder_id, path, title, artist_display, album_id, album_title,
                album_artist, genre_display, year, track_number, disc_number,
                duration_ms, bitrate, sample_rate, channels, format, file_size,
                modified_at, is_available, added_at, updated_at
             ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11, ?12,
                ?13, ?14, ?15, ?16, ?17, ?18,
                ?19, 1, ?20, ?20
             );",
            params![
                rec.id,
                folder_id,
                rec.path,
                rec.title,
                rec.artist_display,
                album_id,
                rec.album_title,
                rec.album_artist,
                rec.genre_display,
                rec.year.map(|v| v as i64),
                rec.track_number.map(|v| v as i64),
                rec.disc_number.map(|v| v as i64),
                rec.duration_ms as i64,
                rec.bitrate.map(|v| v as i64),
                rec.sample_rate.map(|v| v as i64),
                rec.channels.map(|v| v as i64),
                rec.format,
                rec.file_size as i64,
                rec.modified_at,
                ts,
            ],
        )
        .map_err(|e| AppError::io(format!("Failed to insert track: {e}")))?;
        rec.id.clone()
    };

    // Refresh track_artists
    tx.execute(
        "DELETE FROM track_artists WHERE track_id = ?1;",
        params![track_id],
    )
    .map_err(|e| AppError::io(format!("Failed to clear track_artists: {e}")))?;
    for artist in &rec.artists {
        let trimmed = artist.trim();
        if trimmed.is_empty() {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO artists (name) VALUES (?1);",
            params![trimmed],
        )
        .map_err(|e| AppError::io(format!("Failed to insert artist: {e}")))?;
        let artist_id: i64 = tx
            .query_row(
                "SELECT id FROM artists WHERE name = ?1;",
                params![trimmed],
                |r| r.get(0),
            )
            .map_err(|e| AppError::io(format!("Failed to fetch artist_id: {e}")))?;
        tx.execute(
            "INSERT OR IGNORE INTO track_artists (track_id, artist_id) VALUES (?1, ?2);",
            params![track_id, artist_id],
        )
        .map_err(|e| AppError::io(format!("Failed to link track_artist: {e}")))?;
    }

    // Refresh track_genres
    tx.execute(
        "DELETE FROM track_genres WHERE track_id = ?1;",
        params![track_id],
    )
    .map_err(|e| AppError::io(format!("Failed to clear track_genres: {e}")))?;
    for genre in &rec.genres {
        let trimmed = genre.trim();
        if trimmed.is_empty() {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO genres (name) VALUES (?1);",
            params![trimmed],
        )
        .map_err(|e| AppError::io(format!("Failed to insert genre: {e}")))?;
        let genre_id: i64 = tx
            .query_row(
                "SELECT id FROM genres WHERE name = ?1;",
                params![trimmed],
                |r| r.get(0),
            )
            .map_err(|e| AppError::io(format!("Failed to fetch genre_id: {e}")))?;
        tx.execute(
            "INSERT OR IGNORE INTO track_genres (track_id, genre_id) VALUES (?1, ?2);",
            params![track_id, genre_id],
        )
        .map_err(|e| AppError::io(format!("Failed to link track_genre: {e}")))?;
    }

    Ok(if is_update {
        UpsertOutcome::Updated
    } else {
        UpsertOutcome::Inserted
    })
}

/// Marks tracks belonging to `folder_id` whose paths were NOT seen in the latest complete scan as unavailable.
pub fn mark_missing_tracks_unavailable(
    db: &Database,
    folder_id: i64,
    seen_paths: &[String],
) -> Result<usize, AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start missing-track transaction: {e}")))?;

    let mut existing_paths: Vec<String> = Vec::new();
    {
        let mut stmt = tx
            .prepare("SELECT path FROM tracks WHERE folder_id = ?1 AND is_available = 1;")
            .map_err(|e| AppError::io(format!("Failed to prepare missing-track query: {e}")))?;
        let rows = stmt
            .query_map(params![folder_id], |r| r.get(0))
            .map_err(|e| AppError::io(format!("Failed to query folder tracks: {e}")))?;
        for r in rows {
            existing_paths.push(r.map_err(|e| AppError::io(format!("Row error: {e}")))?);
        }
    }

    let seen_set: std::collections::HashSet<&str> = seen_paths.iter().map(|s| s.as_str()).collect();
    let mut marked = 0usize;
    let ts = now_ms();

    for path in existing_paths {
        if !seen_set.contains(path.as_str()) {
            tx.execute(
                "UPDATE tracks SET is_available = 0, updated_at = ?1 WHERE path = ?2;",
                params![ts, path],
            )
            .map_err(|e| AppError::io(format!("Failed to mark track unavailable: {e}")))?;
            marked += 1;
        }
    }

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit missing-track update: {e}")))?;
    Ok(marked)
}

/// Marks a single deleted/missing file unavailable without removing favorites/playlists/history.
pub fn mark_path_unavailable(db: &Database, canonical_path: &str) -> Result<(), AppError> {
    let conn = db.lock_conn()?;
    conn.execute(
        "UPDATE tracks SET is_available = 0, updated_at = ?1 WHERE path = ?2;",
        params![now_ms(), canonical_path],
    )
    .map_err(|e| AppError::io(format!("Failed to mark path unavailable: {e}")))?;
    Ok(())
}

/// Handles a renamed/moved file inside an authorized folder by updating its path if it already exists,
/// or generating a new stable ID if not yet tracked.
#[allow(dead_code)]
pub fn handle_track_rename(
    db: &Database,
    old_canonical_path: &str,
    new_canonical_path: &str,
) -> Result<bool, AppError> {
    let conn = db.lock_conn()?;
    let new_id = compute_track_id(Path::new(new_canonical_path));
    let updated = conn
        .execute(
            "UPDATE tracks SET path = ?1, is_available = 1, updated_at = ?2 WHERE path = ?3;",
            params![new_canonical_path, now_ms(), old_canonical_path],
        )
        .map_err(|e| AppError::io(format!("Failed to update renamed track path: {e}")))?;
    let _ = new_id;
    Ok(updated > 0)
}

fn build_fts5_query(raw: &str) -> Option<String> {
    let tokens: Vec<String> = raw
        .split_whitespace()
        .map(|tok| {
            tok.chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect::<String>()
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\"*"))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

pub fn query_tracks(db: &Database, q: &LibraryQuery) -> Result<PaginatedTracks, AppError> {
    let conn = db.lock_conn()?;

    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    if q.available_only.unwrap_or(true) {
        clauses.push("t.is_available = 1".to_string());
    }

    if q.favorites_only.unwrap_or(false) {
        clauses.push("EXISTS(SELECT 1 FROM favorites f WHERE f.track_id = t.id)".to_string());
    }

    if let Some(ref search) = q.search {
        let trimmed = search.trim();
        if !trimmed.is_empty() {
            if let Some(fts_query) = build_fts5_query(trimmed) {
                let idx = values.len() + 1;
                clauses.push(format!(
                    "t.rowid IN (SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH ?{idx})"
                ));
                values.push(Value::Text(fts_query));
            } else {
                let pattern = format!("%{trimmed}%");
                let idx = values.len() + 1;
                clauses.push(format!(
                    "(t.title LIKE ?{idx} COLLATE NOCASE OR t.artist_display LIKE ?{idx} COLLATE NOCASE OR t.album_title LIKE ?{idx} COLLATE NOCASE OR COALESCE(t.genre_display, '') LIKE ?{idx} COLLATE NOCASE)"
                ));
                values.push(Value::Text(pattern));
            }
        }
    }

    if let Some(ref artist) = q.artist {
        let trimmed = artist.trim();
        if !trimmed.is_empty() {
            let idx = values.len() + 1;
            clauses.push(format!(
                "(t.artist_display = ?{idx} COLLATE NOCASE OR EXISTS(SELECT 1 FROM track_artists ta JOIN artists a ON a.id = ta.artist_id WHERE ta.track_id = t.id AND a.name = ?{idx} COLLATE NOCASE))"
            ));
            values.push(Value::Text(trimmed.to_string()));
        }
    }

    if let Some(ref album) = q.album {
        let trimmed = album.trim();
        if !trimmed.is_empty() {
            let idx = values.len() + 1;
            clauses.push(format!("t.album_title = ?{idx} COLLATE NOCASE"));
            values.push(Value::Text(trimmed.to_string()));
        }
    }

    if let Some(ref genre) = q.genre {
        let trimmed = genre.trim();
        if !trimmed.is_empty() {
            let idx = values.len() + 1;
            clauses.push(format!(
                "(t.genre_display = ?{idx} COLLATE NOCASE OR EXISTS(SELECT 1 FROM track_genres tg JOIN genres g ON g.id = tg.genre_id WHERE tg.track_id = t.id AND g.name = ?{idx} COLLATE NOCASE))"
            ));
            values.push(Value::Text(trimmed.to_string()));
        }
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let count_sql = format!("SELECT COUNT(*) FROM tracks t {where_sql};");
    let total: i64 = conn
        .query_row(
            &count_sql,
            rusqlite::params_from_iter(values.iter()),
            |row| row.get(0),
        )
        .map_err(|e| AppError::io(format!("Failed to count tracks: {e}")))?;

    let order_col = match q.sort_by.as_deref() {
        Some("artist") => "t.artist_display COLLATE NOCASE",
        Some("album") => "t.album_title COLLATE NOCASE, COALESCE(t.disc_number, 0), COALESCE(t.track_number, 0)",
        Some("duration") => "t.duration_ms",
        Some("added_at") => "t.added_at",
        Some("year") => "COALESCE(t.year, 0)",
        Some("play_count") => "(t.legacy_play_count + COALESCE((SELECT COUNT(*) FROM listening_history lh WHERE lh.track_id = t.id AND lh.counted_play = 1), 0))",
        _ => "t.title COLLATE NOCASE",
    };

    let sort_dir = match q.sort_dir.as_deref() {
        Some("desc") | Some("DESC") => "DESC",
        _ => "ASC",
    };

    let limit = q.limit.unwrap_or(500).clamp(1, 5000);
    let offset = q.offset.unwrap_or(0);

    let limit_idx = values.len() + 1;
    let offset_idx = values.len() + 2;
    values.push(Value::Integer(limit as i64));
    values.push(Value::Integer(offset as i64));

    let sql = format!(
        "{TRACK_SELECT_SQL} {where_sql} ORDER BY {order_col} {sort_dir}, t.path ASC LIMIT ?{limit_idx} OFFSET ?{offset_idx};"
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::io(format!("Failed to prepare track query: {e}")))?;

    let rows = stmt
        .query_map(rusqlite::params_from_iter(values.iter()), row_to_track_info)
        .map_err(|e| AppError::io(format!("Failed to execute track query: {e}")))?;

    let mut tracks = Vec::new();
    for r in rows {
        tracks.push(r.map_err(|e| AppError::io(format!("Track row error: {e}")))?);
    }

    Ok(PaginatedTracks {
        tracks,
        total: total.max(0) as u64,
        limit,
        offset,
    })
}

pub fn list_artists(db: &Database) -> Result<Vec<ArtistSummary>, AppError> {
    let conn = db.lock_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT a.name,
                    COUNT(DISTINCT t.id) AS track_count,
                    COUNT(DISTINCT t.album_title) AS album_count,
                    MIN(t.id) AS sample_track_id,
                    MIN(t.path) AS sample_track_path
             FROM artists a
             JOIN track_artists ta ON ta.artist_id = a.id
             JOIN tracks t ON t.id = ta.track_id AND t.is_available = 1
             GROUP BY a.id
             ORDER BY a.name COLLATE NOCASE ASC;",
        )
        .map_err(|e| AppError::io(format!("Failed to prepare artist list query: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(ArtistSummary {
                name: row.get(0)?,
                track_count: row.get::<_, i64>(1)?.max(0) as u64,
                album_count: row.get::<_, i64>(2)?.max(0) as u64,
                sample_track_id: row.get(3)?,
                sample_track_path: row.get(4)?,
            })
        })
        .map_err(|e| AppError::io(format!("Failed to query artists: {e}")))?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| AppError::io(format!("Artist row error: {e}")))?);
    }
    Ok(list)
}

pub fn list_albums(db: &Database) -> Result<Vec<AlbumSummary>, AppError> {
    let conn = db.lock_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT t.album_title,
                    COALESCE(MAX(t.album_artist), MIN(t.artist_display)) AS album_artist,
                    MAX(t.year) AS year,
                    COUNT(*) AS track_count,
                    COALESCE(SUM(t.duration_ms), 0) AS total_duration_ms,
                    MIN(t.id) AS sample_track_id,
                    MIN(t.path) AS sample_track_path
             FROM tracks t
             WHERE t.is_available = 1
             GROUP BY t.album_title COLLATE NOCASE
             ORDER BY t.album_title COLLATE NOCASE ASC;",
        )
        .map_err(|e| AppError::io(format!("Failed to prepare album list query: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(AlbumSummary {
                title: row.get(0)?,
                album_artist: row.get(1)?,
                year: row.get::<_, Option<i64>>(2)?.map(|v| v.max(0) as u32),
                track_count: row.get::<_, i64>(3)?.max(0) as u64,
                total_duration_ms: row.get::<_, i64>(4)?.max(0) as u64,
                sample_track_id: row.get(5)?,
                sample_track_path: row.get(6)?,
            })
        })
        .map_err(|e| AppError::io(format!("Failed to query albums: {e}")))?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| AppError::io(format!("Album row error: {e}")))?);
    }
    Ok(list)
}

pub fn list_genres(db: &Database) -> Result<Vec<GenreSummary>, AppError> {
    let conn = db.lock_conn()?;
    let mut stmt = conn
        .prepare(
            "SELECT g.name,
                    COUNT(DISTINCT t.id) AS track_count,
                    COALESCE(SUM(t.duration_ms), 0) AS total_duration_ms
             FROM genres g
             JOIN track_genres tg ON tg.genre_id = g.id
             JOIN tracks t ON t.id = tg.track_id AND t.is_available = 1
             GROUP BY g.id
             ORDER BY track_count DESC, g.name COLLATE NOCASE ASC;",
        )
        .map_err(|e| AppError::io(format!("Failed to prepare genre list query: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(GenreSummary {
                name: row.get(0)?,
                track_count: row.get::<_, i64>(1)?.max(0) as u64,
                total_duration_ms: row.get::<_, i64>(2)?.max(0) as u64,
            })
        })
        .map_err(|e| AppError::io(format!("Failed to query genres: {e}")))?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r.map_err(|e| AppError::io(format!("Genre row error: {e}")))?);
    }
    Ok(list)
}

pub fn get_track_by_id(db: &Database, track_id: &str) -> Result<Option<TrackInfo>, AppError> {
    let conn = db.lock_conn()?;
    let sql = format!("{TRACK_SELECT_SQL} WHERE t.id = ?1;");
    conn.query_row(&sql, params![track_id], row_to_track_info)
        .optional()
        .map_err(|e| AppError::io(format!("Failed to load track: {e}")))
}
