use crate::database::repositories::library_repo::now_ms;
use crate::database::Database;
use crate::error::AppError;
use crate::fs_security::compute_track_id;
use crate::models::{LegacyMigrationPayload, MigrationReport};
use rusqlite::{params, OptionalExtension};
use std::collections::HashMap;
use std::path::Path;

const LEGACY_MIGRATED_KEY: &str = "legacy_localstorage_migrated_v1";

pub fn is_user_setting(key: &str) -> bool {
    matches!(
        key,
        "close_to_tray"
            | "notify_track_change"
            | "notify_track_details"
            | "aura_base_theme"
            | "aura_accent_color"
            | "aura_accent_mode"
            | "aura_fade_duration"
            | "aura_offline_mode"
            | "aura_lyrics_fallback"
            | "aura_user_profile"
            | "vibe_active_tab"
            | "aura_fullscreen_layout"
            | "aura_visualizer_mode"
            | "aura_preferences_migrated_v2"
    )
}

fn valid_lyrics(source: &str, raw: Option<&str>, plain: Option<&str>) -> bool {
    matches!(
        source,
        "embedded" | "sidecar" | "lrclib" | "imported" | "cache"
    ) && raw.map_or(0, str::len) <= crate::fs_security::MAX_LYRICS_BYTES
        && plain.map_or(0, str::len) <= crate::fs_security::MAX_LYRICS_BYTES
}

fn legacy_path_key(path: &str) -> String {
    if cfg!(windows) {
        path.trim().to_lowercase()
    } else {
        path.trim().to_string()
    }
}

pub fn get_setting(db: &Database, key: &str) -> Result<Option<String>, AppError> {
    let conn = db.lock_conn()?;
    conn.query_row(
        "SELECT value FROM settings WHERE key = ?1;",
        params![key],
        |r| r.get(0),
    )
    .optional()
    .map_err(|e| AppError::io(format!("Failed to read setting: {e}")))
}

pub fn set_setting(db: &Database, key: &str, value: &str) -> Result<(), AppError> {
    let conn = db.lock_conn()?;
    conn.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at;",
        params![key, value, now_ms()],
    )
    .map_err(|e| AppError::io(format!("Failed to save setting: {e}")))?;
    Ok(())
}

pub fn get_all_settings(db: &Database) -> Result<HashMap<String, String>, AppError> {
    let conn = db.lock_conn()?;
    let mut stmt = conn
        .prepare("SELECT key, value FROM settings;")
        .map_err(|e| AppError::io(format!("Failed to prepare settings query: {e}")))?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| AppError::io(format!("Failed to query settings: {e}")))?;
    let mut map = HashMap::new();
    for r in rows {
        let (k, v) = r.map_err(|e| AppError::io(format!("Setting row error: {e}")))?;
        map.insert(k, v);
    }
    Ok(map)
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachedLyricsRecord {
    pub track_id: String,
    pub source: String,
    pub is_synced: bool,
    pub raw_lrc: Option<String>,
    pub plain_lyrics: Option<String>,
    pub offset_ms: i64,
}

pub fn get_cached_lyrics(
    db: &Database,
    track_id: &str,
) -> Result<Option<CachedLyricsRecord>, AppError> {
    let conn = db.lock_conn()?;
    conn.query_row(
        "SELECT track_id, source, is_synced, raw_lrc, plain_lyrics, offset_ms
         FROM lyrics_cache WHERE track_id = ?1;",
        params![track_id],
        |r| {
            Ok(CachedLyricsRecord {
                track_id: r.get(0)?,
                source: r.get(1)?,
                is_synced: r.get::<_, i64>(2)? != 0,
                raw_lrc: r.get(3)?,
                plain_lyrics: r.get(4)?,
                offset_ms: r.get(5)?,
            })
        },
    )
    .optional()
    .map_err(|e| AppError::io(format!("Failed to read lyrics cache: {e}")))
}

pub fn save_cached_lyrics(
    db: &Database,
    track_id: &str,
    source: &str,
    is_synced: bool,
    raw_lrc: Option<&str>,
    plain_lyrics: Option<&str>,
) -> Result<(), AppError> {
    if !valid_lyrics(source, raw_lrc, plain_lyrics) {
        return Err(AppError::validation(
            "Invalid lyrics source or lyrics exceed the size limit.",
        ));
    }
    let conn = db.lock_conn()?;
    let exists: Option<String> = conn
        .query_row(
            "SELECT id FROM tracks WHERE id = ?1;",
            params![track_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to verify track for lyrics cache: {e}")))?;
    if exists.is_none() {
        return Err(AppError::validation(
            "Track must be in the library before caching lyrics.",
        ));
    }

    conn.execute(
        "INSERT INTO lyrics_cache (track_id, source, is_synced, raw_lrc, plain_lyrics, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(track_id) DO UPDATE SET
            source = excluded.source,
            is_synced = excluded.is_synced,
            raw_lrc = excluded.raw_lrc,
            plain_lyrics = excluded.plain_lyrics,
            updated_at = excluded.updated_at;",
        params![
            track_id,
            source,
            if is_synced { 1 } else { 0 },
            raw_lrc,
            plain_lyrics,
            now_ms()
        ],
    )
    .map_err(|e| AppError::io(format!("Failed to save lyrics cache: {e}")))?;
    Ok(())
}

pub fn clear_lyrics_cache(db: &Database) -> Result<usize, AppError> {
    let conn = db.lock_conn()?;
    let count = conn
        .execute("UPDATE lyrics_cache SET raw_lrc=NULL, plain_lyrics=NULL, is_synced=0 WHERE raw_lrc IS NOT NULL OR plain_lyrics IS NOT NULL;", [])
        .map_err(|e| AppError::io(format!("Failed to clear lyrics cache: {e}")))?;
    Ok(count)
}

pub fn get_cached_lyrics_count(db: &Database) -> Result<usize, AppError> {
    let conn = db.lock_conn()?;
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM lyrics_cache WHERE raw_lrc IS NOT NULL OR plain_lyrics IS NOT NULL;", [], |r| r.get(0))
        .map_err(|e| AppError::io(format!("Failed to count cached lyrics: {e}")))?;
    Ok(count.max(0) as usize)
}

pub fn set_lyrics_offset(db: &Database, track_id: &str, offset_ms: i64) -> Result<(), AppError> {
    if !(-60_000..=60_000).contains(&offset_ms) {
        return Err(AppError::validation("Lyrics offset is out of range."));
    }
    let conn = db.lock_conn()?;
    conn.execute("INSERT INTO lyrics_cache (track_id, source, is_synced, offset_ms, updated_at)
        VALUES (?1, 'cache', 0, ?2, ?3) ON CONFLICT(track_id) DO UPDATE SET offset_ms=excluded.offset_ms",
        params![track_id, offset_ms, now_ms()]).map_err(|e| AppError::io(format!("Could not save lyrics offset: {e}")))?;
    Ok(())
}

/// Idempotent, transactional migration from legacy localStorage data into SQLite.
/// Never treats imported file paths as authorized filesystem paths (is_available = 0 until scanned/authorized).
/// Never fabricates listening sessions from legacy play counts.
pub fn migrate_legacy_data(
    db: &Database,
    payload: &LegacyMigrationPayload,
) -> Result<MigrationReport, AppError> {
    if payload.tracks.len() > 100_000
        || payload.favorites.len() > 100_000
        || payload.lyrics_cache.len() > 5_000
    {
        return Err(AppError::validation(
            "Legacy library exceeds migration limits.",
        ));
    }
    let mut conn = db.lock_conn()?;

    let already: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1;",
            params![LEGACY_MIGRATED_KEY],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to check migration status: {e}")))?;

    if already.as_deref() == Some("true") {
        return Ok(MigrationReport {
            already_migrated: true,
            tracks_imported: 0,
            favorites_imported: 0,
            lyrics_imported: 0,
            settings_imported: 0,
        });
    }

    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start legacy migration transaction: {e}")))?;

    let ts = now_ms();
    let mut tracks_imported = 0usize;
    let mut path_to_id: HashMap<String, String> = HashMap::new();

    for t in &payload.tracks {
        let trimmed_path = t.path.trim();
        if trimmed_path.is_empty() || trimmed_path.contains('\0') {
            continue;
        }
        let id = compute_track_id(Path::new(trimmed_path));
        let title = t
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown Title");
        let artist = t
            .artist
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown Artist");
        let album = t
            .album
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Unknown Album");
        let dur_ms = t
            .duration
            .filter(|d| d.is_finite() && *d >= 0.0)
            .map(|d| (d * 1000.0).round() as i64)
            .unwrap_or(0);
        let play_count = t.play_count.unwrap_or(0) as i64;
        let last_played = t.last_played.filter(|v| *v > 0);

        tx.execute(
            "INSERT INTO tracks (
                id, folder_id, path, title, artist_display, album_title,
                duration_ms, is_available, legacy_play_count, legacy_last_played_at,
                added_at, updated_at
             ) VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, ?9)
             ON CONFLICT(path) DO UPDATE SET
                legacy_play_count = MAX(tracks.legacy_play_count, excluded.legacy_play_count),
                legacy_last_played_at = COALESCE(tracks.legacy_last_played_at, excluded.legacy_last_played_at);",
            params![
                id,
                trimmed_path,
                title,
                artist,
                album,
                dur_ms,
                play_count,
                last_played,
                ts,
            ],
        )
        .map_err(|e| AppError::io(format!("Failed to migrate legacy track: {e}")))?;

        let stored_id: String = tx
            .query_row(
                "SELECT id FROM tracks WHERE path = ?1;",
                params![trimmed_path],
                |r| r.get(0),
            )
            .map_err(|e| AppError::io(format!("Failed to resolve migrated track id: {e}")))?;

        path_to_id.insert(legacy_path_key(trimmed_path), stored_id);
        tracks_imported += 1;
    }

    let mut favorites_imported = 0usize;
    for fav_path in &payload.favorites {
        let key = legacy_path_key(fav_path);
        if let Some(track_id) = path_to_id.get(&key) {
            tx.execute(
                "INSERT OR IGNORE INTO favorites (track_id, added_at) VALUES (?1, ?2);",
                params![track_id, ts],
            )
            .map_err(|e| AppError::io(format!("Failed to migrate favorite: {e}")))?;
            favorites_imported += 1;
        }
    }

    let mut lyrics_imported = 0usize;
    for lyr in &payload.lyrics_cache {
        if !valid_lyrics(
            lyr.source.as_deref().unwrap_or("cache"),
            lyr.raw_lrc.as_deref(),
            lyr.plain_lyrics.as_deref(),
        ) {
            continue;
        }
        let key = legacy_path_key(&lyr.track_path);
        if let Some(track_id) = path_to_id.get(&key) {
            let offset_ms = payload
                .lyric_offsets
                .get(&lyr.track_path)
                .copied()
                .unwrap_or(0)
                .clamp(-60_000, 60_000);
            tx.execute(
                "INSERT OR IGNORE INTO lyrics_cache (
                    track_id, source, is_synced, raw_lrc, plain_lyrics, offset_ms, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7);",
                params![
                    track_id,
                    lyr.source.as_deref().unwrap_or("cache"),
                    if lyr.is_synced.unwrap_or(false) { 1 } else { 0 },
                    lyr.raw_lrc,
                    lyr.plain_lyrics,
                    offset_ms,
                    ts,
                ],
            )
            .map_err(|e| AppError::io(format!("Failed to migrate lyrics cache: {e}")))?;
            lyrics_imported += 1;
        }
    }

    let mut settings_imported = 0usize;
    for (k, v) in &payload.preferences {
        if !is_user_setting(k) || v.len() > 16_384 {
            continue;
        }
        tx.execute(
            "INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3);",
            params![k, v, ts],
        )
        .map_err(|e| AppError::io(format!("Failed to migrate setting: {e}")))?;
        settings_imported += 1;
    }

    tx.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES (?1, 'true', ?2)
         ON CONFLICT(key) DO UPDATE SET value = 'true', updated_at = excluded.updated_at;",
        params![LEGACY_MIGRATED_KEY, ts],
    )
    .map_err(|e| AppError::io(format!("Failed to mark legacy migration complete: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit legacy migration: {e}")))?;

    Ok(MigrationReport {
        already_migrated: false,
        tracks_imported,
        favorites_imported,
        lyrics_imported,
        settings_imported,
    })
}
