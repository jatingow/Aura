use crate::error::AppError;
use rusqlite::Connection;
use std::time::{SystemTime, UNIX_EPOCH};

#[allow(dead_code)]
pub const LATEST_SCHEMA_VERSION: i64 = 2;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn run_migrations(conn: &mut Connection) -> Result<(), AppError> {
    run_migrations_to(conn, LATEST_SCHEMA_VERSION)
}

pub fn run_migrations_to(conn: &mut Connection, target: i64) -> Result<(), AppError> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| AppError::io(format!("Failed to create schema_migrations table: {e}")))?;

    let current_version: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations;",
            [],
            |row| row.get(0),
        )
        .map_err(|e| AppError::io(format!("Failed to query schema version: {e}")))?;

    if current_version > LATEST_SCHEMA_VERSION {
        return Err(AppError::validation(
            "Database was created by a newer Aura version.",
        ));
    }
    if current_version < 1 && target >= 1 {
        apply_v1_migration(conn)?;
    }
    if current_version < 2 && target >= 2 {
        apply_v2_migration(conn)?;
    }

    Ok(())
}

fn apply_v1_migration(conn: &mut Connection) -> Result<(), AppError> {
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start V1 migration transaction: {e}")))?;

    tx.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS music_folders (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            path TEXT NOT NULL UNIQUE,
            enabled INTEGER NOT NULL DEFAULT 1,
            added_at INTEGER NOT NULL,
            last_scanned_at INTEGER
        );

        CREATE TABLE IF NOT EXISTS artists (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE
        );

        CREATE TABLE IF NOT EXISTS albums (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            album_artist TEXT,
            year INTEGER,
            UNIQUE(title, album_artist)
        );

        CREATE TABLE IF NOT EXISTS genres (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE
        );

        CREATE TABLE IF NOT EXISTS tracks (
            id TEXT PRIMARY KEY,
            folder_id INTEGER REFERENCES music_folders(id) ON DELETE SET NULL,
            path TEXT NOT NULL UNIQUE,
            title TEXT NOT NULL,
            artist_display TEXT NOT NULL,
            album_id INTEGER REFERENCES albums(id) ON DELETE SET NULL,
            album_title TEXT NOT NULL,
            album_artist TEXT,
            genre_display TEXT,
            year INTEGER,
            track_number INTEGER,
            disc_number INTEGER,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            bitrate INTEGER,
            sample_rate INTEGER,
            channels INTEGER,
            format TEXT,
            file_size INTEGER NOT NULL DEFAULT 0,
            modified_at INTEGER NOT NULL DEFAULT 0,
            is_available INTEGER NOT NULL DEFAULT 1,
            legacy_play_count INTEGER NOT NULL DEFAULT 0,
            legacy_last_played_at INTEGER,
            added_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_tracks_title ON tracks(title COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist_display COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album_title COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS idx_tracks_genre ON tracks(genre_display COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS idx_tracks_folder ON tracks(folder_id);
        CREATE INDEX IF NOT EXISTS idx_tracks_available ON tracks(is_available);
        CREATE INDEX IF NOT EXISTS idx_tracks_added ON tracks(added_at DESC);

        CREATE TABLE IF NOT EXISTS track_artists (
            track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            artist_id INTEGER NOT NULL REFERENCES artists(id) ON DELETE CASCADE,
            PRIMARY KEY (track_id, artist_id)
        );

        CREATE TABLE IF NOT EXISTS track_genres (
            track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            genre_id INTEGER NOT NULL REFERENCES genres(id) ON DELETE CASCADE,
            PRIMARY KEY (track_id, genre_id)
        );

        CREATE TABLE IF NOT EXISTS favorites (
            track_id TEXT PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            added_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS playlists (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS playlist_tracks (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
            track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            added_at INTEGER NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_playlist_tracks_order
            ON playlist_tracks(playlist_id, position);

        CREATE TABLE IF NOT EXISTS listening_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id INTEGER NOT NULL UNIQUE,
            track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
            started_at INTEGER NOT NULL,
            ended_at INTEGER NOT NULL,
            listened_ms INTEGER NOT NULL,
            completed INTEGER NOT NULL DEFAULT 0,
            skipped INTEGER NOT NULL DEFAULT 0,
            counted_play INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX IF NOT EXISTS idx_history_track ON listening_history(track_id);
        CREATE INDEX IF NOT EXISTS idx_history_started ON listening_history(started_at DESC);
        CREATE INDEX IF NOT EXISTS idx_history_counted ON listening_history(counted_play);

        CREATE TABLE IF NOT EXISTS lyrics_cache (
            track_id TEXT PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
            source TEXT NOT NULL,
            is_synced INTEGER NOT NULL DEFAULT 0,
            raw_lrc TEXT,
            plain_lyrics TEXT,
            offset_ms INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
        ",
    )
    .map_err(|e| AppError::io(format!("Failed to execute V1 schema: {e}")))?;

    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2);",
        rusqlite::params![1i64, now_ms()],
    )
    .map_err(|e| AppError::io(format!("Failed to record V1 migration: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit V1 migration: {e}")))?;

    Ok(())
}

fn apply_v2_migration(conn: &mut Connection) -> Result<(), AppError> {
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start V2 migration transaction: {e}")))?;

    tx.execute_batch(
        "
        CREATE INDEX IF NOT EXISTS idx_tracks_avail_title
            ON tracks(is_available, title COLLATE NOCASE, path ASC);
        CREATE INDEX IF NOT EXISTS idx_tracks_avail_artist
            ON tracks(is_available, artist_display COLLATE NOCASE, path ASC);
        CREATE INDEX IF NOT EXISTS idx_tracks_avail_album
            ON tracks(is_available, album_title COLLATE NOCASE, disc_number, track_number, path ASC);

        CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
            title,
            artist_display,
            album_title,
            genre_display,
            content='tracks',
            content_rowid='rowid'
        );

        CREATE TRIGGER IF NOT EXISTS tracks_ai AFTER INSERT ON tracks BEGIN
            INSERT INTO tracks_fts(rowid, title, artist_display, album_title, genre_display)
            VALUES (new.rowid, new.title, new.artist_display, new.album_title, COALESCE(new.genre_display, ''));
        END;

        CREATE TRIGGER IF NOT EXISTS tracks_ad AFTER DELETE ON tracks BEGIN
            INSERT INTO tracks_fts(tracks_fts, rowid, title, artist_display, album_title, genre_display)
            VALUES ('delete', old.rowid, old.title, old.artist_display, old.album_title, COALESCE(old.genre_display, ''));
        END;

        CREATE TRIGGER IF NOT EXISTS tracks_au AFTER UPDATE ON tracks BEGIN
            INSERT INTO tracks_fts(tracks_fts, rowid, title, artist_display, album_title, genre_display)
            VALUES ('delete', old.rowid, old.title, old.artist_display, old.album_title, COALESCE(old.genre_display, ''));
            INSERT INTO tracks_fts(rowid, title, artist_display, album_title, genre_display)
            VALUES (new.rowid, new.title, new.artist_display, new.album_title, COALESCE(new.genre_display, ''));
        END;

        INSERT INTO tracks_fts(tracks_fts) VALUES('rebuild');
        ",
    )
    .map_err(|e| AppError::io(format!("Failed to execute V2 FTS5 migration: {e}")))?;

    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2);",
        rusqlite::params![2i64, now_ms()],
    )
    .map_err(|e| AppError::io(format!("Failed to record V2 migration: {e}")))?;

    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit V2 migration: {e}")))?;

    Ok(())
}
