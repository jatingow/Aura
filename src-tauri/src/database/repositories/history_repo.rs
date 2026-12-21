use crate::database::repositories::library_repo::{now_ms, row_to_track_info, TRACK_SELECT_SQL};
use crate::database::Database;
use crate::error::AppError;
use crate::models::{AnalyticsSummary, RankedStat, TimeBucketStat};
use rusqlite::{params, OptionalExtension};

/// Allocate a durable, JS-safe session identity before playback starts.
pub fn reserve_session_id(db: &Database) -> Result<u64, AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| AppError::io(format!("Could not reserve playback session: {e}")))?;
    let max: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(session_id), 0) FROM listening_history",
            [],
            |r| r.get(0),
        )
        .map_err(|e| AppError::io(format!("Could not read session history: {e}")))?;
    let reserved: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key = 'internal_session_sequence'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Could not read session sequence: {e}")))?;
    let next = max
        .max(reserved.and_then(|s| s.parse::<i64>().ok()).unwrap_or(0))
        .checked_add(1)
        .filter(|n| *n <= 9_007_199_254_740_991)
        .ok_or_else(|| AppError::validation("Playback session sequence exhausted."))?;
    tx.execute(
        "INSERT INTO settings (key, value, updated_at) VALUES ('internal_session_sequence', ?1, ?2)
        ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![next.to_string(), now_ms()],
    )
    .map_err(|e| AppError::io(format!("Could not persist session sequence: {e}")))?;
    tx.commit()
        .map_err(|e| AppError::io(format!("Could not commit session sequence: {e}")))?;
    Ok(next as u64)
}

/// Minimum actual listening time (30 seconds) or >= 50% of track duration or natural completion
/// qualifies a session as a counted play.
pub fn qualifies_as_counted_play(
    listened_ms: u64,
    duration_ms: Option<u64>,
    completed: bool,
) -> bool {
    if completed {
        return true;
    }
    if listened_ms >= 30_000 {
        return true;
    }
    if let Some(dur) = duration_ms {
        if dur > 0 && listened_ms >= dur / 2 {
            return true;
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub fn record_or_update_listening_session(
    db: &Database,
    session_id: i64,
    track_id: &str,
    started_at: i64,
    ended_at: i64,
    listened_ms: u64,
    duration_ms: Option<u64>,
    completed: bool,
    skipped: bool,
) -> Result<(), AppError> {
    if session_id <= 0 {
        return Ok(());
    }
    let counted = qualifies_as_counted_play(listened_ms, duration_ms, completed);
    let conn = db.lock_conn()?;

    // Verify track exists in DB before inserting FK-constrained history
    let track_exists: Option<String> = conn
        .query_row(
            "SELECT id FROM tracks WHERE id = ?1;",
            params![track_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| AppError::io(format!("Failed to verify track for history: {e}")))?;

    if track_exists.is_none() {
        return Ok(());
    }

    let changed = conn.execute(
        "INSERT INTO listening_history (
            session_id, track_id, started_at, ended_at, listened_ms, completed, skipped, counted_play
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(session_id) DO UPDATE SET
            ended_at = MAX(listening_history.ended_at, excluded.ended_at),
            listened_ms = MAX(listening_history.listened_ms, excluded.listened_ms),
            completed = MAX(listening_history.completed, excluded.completed),
            skipped = CASE WHEN listening_history.completed = 1 OR excluded.completed = 1 THEN 0 ELSE excluded.skipped END,
            counted_play = MAX(listening_history.counted_play, excluded.counted_play)
         WHERE listening_history.track_id = excluded.track_id AND listening_history.started_at = excluded.started_at;",
        params![
            session_id,
            track_id,
            started_at,
            ended_at,
            listened_ms as i64,
            if completed { 1 } else { 0 },
            if skipped { 1 } else { 0 },
            if counted { 1 } else { 0 },
        ],
    )
    .map_err(|e| AppError::io(format!("Failed to persist listening session: {e}")))?;
    if changed == 0 {
        return Err(AppError::validation("Playback session identity conflict."));
    }

    Ok(())
}

pub fn get_analytics_summary(
    db: &Database,
    range_days: Option<u32>,
) -> Result<AnalyticsSummary, AppError> {
    let conn = db.lock_conn()?;
    let cutoff_ms: Option<i64> = range_days.map(|days| {
        let span = (days as i64) * 86_400_000;
        now_ms().saturating_sub(span)
    });

    let (total_listened_ms, total_counted_plays): (i64, i64) = if let Some(cutoff) = cutoff_ms {
        conn.query_row(
            "SELECT COALESCE(SUM(listened_ms), 0),
                    COALESCE(SUM(CASE WHEN counted_play = 1 THEN 1 ELSE 0 END), 0)
             FROM listening_history
             WHERE started_at >= ?1;",
            params![cutoff],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    } else {
        conn.query_row(
            "SELECT COALESCE(SUM(listened_ms), 0),
                    COALESCE(SUM(CASE WHEN counted_play = 1 THEN 1 ELSE 0 END), 0)
             FROM listening_history;",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }
    .map_err(|e| AppError::io(format!("Failed to aggregate listening totals: {e}")))?;

    let legacy_total_plays: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(legacy_play_count), 0) FROM tracks;",
            [],
            |r| r.get(0),
        )
        .map_err(|e| AppError::io(format!("Failed to aggregate legacy plays: {e}")))?;

    // Top tracks (combining session plays in range + legacy plays if all-time)
    let top_tracks_sql = if cutoff_ms.is_some() {
        format!(
            "{TRACK_SELECT_SQL}
             WHERE EXISTS (
                SELECT 1 FROM listening_history lh2
                WHERE lh2.track_id = t.id AND lh2.counted_play = 1 AND lh2.started_at >= ?1
             )
             ORDER BY (
                SELECT COALESCE(SUM(lh3.listened_ms), 0)
                FROM listening_history lh3
                WHERE lh3.track_id = t.id AND lh3.started_at >= ?1
             ) DESC
             LIMIT 10;"
        )
    } else {
        format!(
            "{TRACK_SELECT_SQL}
             WHERE t.legacy_play_count > 0
                OR EXISTS (SELECT 1 FROM listening_history lh2 WHERE lh2.track_id = t.id AND lh2.counted_play = 1)
             ORDER BY (
                t.legacy_play_count + COALESCE((SELECT COUNT(*) FROM listening_history lh3 WHERE lh3.track_id = t.id AND lh3.counted_play = 1), 0)
             ) DESC
             LIMIT 10;"
        )
    };

    let mut top_tracks = Vec::new();
    {
        let mut stmt = conn
            .prepare(&top_tracks_sql)
            .map_err(|e| AppError::io(format!("Failed to prepare top tracks query: {e}")))?;
        let rows = if let Some(cutoff) = cutoff_ms {
            stmt.query_map(params![cutoff], row_to_track_info)
        } else {
            stmt.query_map([], row_to_track_info)
        }
        .map_err(|e| AppError::io(format!("Failed to query top tracks: {e}")))?;
        for r in rows {
            top_tracks.push(r.map_err(|e| AppError::io(format!("Row error: {e}")))?);
        }
    }

    // Top artists from actual listening sessions (falling back to legacy plays when all-time)
    let top_artists = query_ranked_artists(&conn, cutoff_ms)?;
    let top_albums = query_ranked_albums(&conn, cutoff_ms)?;

    // Recently played tracks
    let recent_sql = format!(
        "{TRACK_SELECT_SQL}
         WHERE t.legacy_last_played_at IS NOT NULL
            OR EXISTS (SELECT 1 FROM listening_history lh2 WHERE lh2.track_id = t.id)
         ORDER BY COALESCE(
            (SELECT MAX(lh3.ended_at) FROM listening_history lh3 WHERE lh3.track_id = t.id),
            t.legacy_last_played_at,
            0
         ) DESC
         LIMIT 15;"
    );
    let mut recently_played = Vec::new();
    {
        let mut stmt = conn
            .prepare(&recent_sql)
            .map_err(|e| AppError::io(format!("Failed to prepare recent tracks query: {e}")))?;
        let rows = stmt
            .query_map([], row_to_track_info)
            .map_err(|e| AppError::io(format!("Failed to query recent tracks: {e}")))?;
        for r in rows {
            recently_played.push(r.map_err(|e| AppError::io(format!("Row error: {e}")))?);
        }
    }

    let daily_stats = query_time_buckets(
        &conn,
        "strftime('%Y-%m-%d', started_at / 1000, 'unixepoch', 'localtime')",
        cutoff_ms,
        14,
    )?;
    let weekly_stats = query_time_buckets(
        &conn,
        "strftime('%Y-W%W', started_at / 1000, 'unixepoch', 'localtime')",
        cutoff_ms,
        12,
    )?;
    let monthly_stats = query_time_buckets(
        &conn,
        "strftime('%Y-%m', started_at / 1000, 'unixepoch', 'localtime')",
        cutoff_ms,
        12,
    )?;

    Ok(AnalyticsSummary {
        total_listened_ms: total_listened_ms.max(0) as u64,
        total_counted_plays: total_counted_plays.max(0) as u64,
        legacy_total_plays: legacy_total_plays.max(0) as u64,
        top_tracks,
        top_artists,
        top_albums,
        recently_played,
        daily_stats,
        weekly_stats,
        monthly_stats,
    })
}

fn query_ranked_artists(
    conn: &rusqlite::Connection,
    cutoff_ms: Option<i64>,
) -> Result<Vec<RankedStat>, AppError> {
    let sql = if cutoff_ms.is_some() {
        "SELECT t.artist_display,
                NULL,
                COALESCE(SUM(lh.listened_ms), 0) AS listened_ms,
                COALESCE(SUM(CASE WHEN lh.counted_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                MIN(t.id),
                MIN(t.path)
         FROM listening_history lh
         JOIN tracks t ON t.id = lh.track_id
         WHERE lh.started_at >= ?1
         GROUP BY t.artist_display COLLATE NOCASE
         ORDER BY listened_ms DESC, play_count DESC
         LIMIT 10;"
    } else {
        "SELECT t.artist_display,
                NULL,
                COALESCE((SELECT SUM(lh.listened_ms) FROM listening_history lh JOIN tracks t2 ON t2.id = lh.track_id WHERE t2.artist_display = t.artist_display COLLATE NOCASE), 0) AS listened_ms,
                (COALESCE(SUM(t.legacy_play_count), 0) + COALESCE((SELECT COUNT(*) FROM listening_history lh JOIN tracks t2 ON t2.id = lh.track_id WHERE t2.artist_display = t.artist_display COLLATE NOCASE AND lh.counted_play = 1), 0)) AS play_count,
                MIN(t.id),
                MIN(t.path)
         FROM tracks t
         GROUP BY t.artist_display COLLATE NOCASE
         HAVING listened_ms > 0 OR play_count > 0
         ORDER BY listened_ms DESC, play_count DESC
         LIMIT 10;"
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| AppError::io(format!("Failed to prepare top artists query: {e}")))?;
    let rows = if let Some(cutoff) = cutoff_ms {
        stmt.query_map(params![cutoff], map_ranked_row)
    } else {
        stmt.query_map([], map_ranked_row)
    }
    .map_err(|e| AppError::io(format!("Failed to query top artists: {e}")))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| AppError::io(format!("Ranked artist row error: {e}")))?);
    }
    Ok(out)
}

fn query_ranked_albums(
    conn: &rusqlite::Connection,
    cutoff_ms: Option<i64>,
) -> Result<Vec<RankedStat>, AppError> {
    let sql = if cutoff_ms.is_some() {
        "SELECT t.album_title,
                COALESCE(MAX(t.album_artist), MIN(t.artist_display)),
                COALESCE(SUM(lh.listened_ms), 0) AS listened_ms,
                COALESCE(SUM(CASE WHEN lh.counted_play = 1 THEN 1 ELSE 0 END), 0) AS play_count,
                MIN(t.id),
                MIN(t.path)
         FROM listening_history lh
         JOIN tracks t ON t.id = lh.track_id
         WHERE lh.started_at >= ?1
         GROUP BY t.album_title COLLATE NOCASE
         ORDER BY listened_ms DESC, play_count DESC
         LIMIT 10;"
    } else {
        "SELECT t.album_title,
                COALESCE(MAX(t.album_artist), MIN(t.artist_display)),
                COALESCE((SELECT SUM(lh.listened_ms) FROM listening_history lh JOIN tracks t2 ON t2.id = lh.track_id WHERE t2.album_title = t.album_title COLLATE NOCASE), 0) AS listened_ms,
                (COALESCE(SUM(t.legacy_play_count), 0) + COALESCE((SELECT COUNT(*) FROM listening_history lh JOIN tracks t2 ON t2.id = lh.track_id WHERE t2.album_title = t.album_title COLLATE NOCASE AND lh.counted_play = 1), 0)) AS play_count,
                MIN(t.id),
                MIN(t.path)
         FROM tracks t
         GROUP BY t.album_title COLLATE NOCASE
         HAVING listened_ms > 0 OR play_count > 0
         ORDER BY listened_ms DESC, play_count DESC
         LIMIT 10;"
    };

    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| AppError::io(format!("Failed to prepare top albums query: {e}")))?;
    let rows = if let Some(cutoff) = cutoff_ms {
        stmt.query_map(params![cutoff], map_ranked_row)
    } else {
        stmt.query_map([], map_ranked_row)
    }
    .map_err(|e| AppError::io(format!("Failed to query top albums: {e}")))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| AppError::io(format!("Ranked album row error: {e}")))?);
    }
    Ok(out)
}

fn map_ranked_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RankedStat> {
    Ok(RankedStat {
        name: row.get(0)?,
        subtitle: row.get(1)?,
        listened_ms: row.get::<_, i64>(2)?.max(0) as u64,
        play_count: row.get::<_, i64>(3)?.max(0) as u64,
        sample_track_id: row.get(4)?,
        sample_track_path: row.get(5)?,
    })
}

fn query_time_buckets(
    conn: &rusqlite::Connection,
    bucket_expr: &str,
    cutoff_ms: Option<i64>,
    limit: i64,
) -> Result<Vec<TimeBucketStat>, AppError> {
    let where_clause = if cutoff_ms.is_some() {
        "WHERE started_at >= ?1"
    } else {
        ""
    };
    let limit_param = if cutoff_ms.is_some() { "?2" } else { "?1" };
    let sql = format!(
        "SELECT {bucket_expr} AS bucket,
                COALESCE(SUM(listened_ms), 0) AS listened_ms,
                COALESCE(SUM(CASE WHEN counted_play = 1 THEN 1 ELSE 0 END), 0) AS play_count
         FROM listening_history
         {where_clause}
         GROUP BY bucket
         ORDER BY bucket DESC
         LIMIT {limit_param};"
    );

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::io(format!("Failed to prepare time-bucket query: {e}")))?;
    let rows = if let Some(cutoff) = cutoff_ms {
        stmt.query_map(params![cutoff, limit], map_bucket_row)
    } else {
        stmt.query_map(params![limit], map_bucket_row)
    }
    .map_err(|e| AppError::io(format!("Failed to query time buckets: {e}")))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| AppError::io(format!("Time bucket row error: {e}")))?);
    }
    out.reverse();
    Ok(out)
}

fn map_bucket_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TimeBucketStat> {
    Ok(TimeBucketStat {
        label: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
        listened_ms: row.get::<_, i64>(1)?.max(0) as u64,
        play_count: row.get::<_, i64>(2)?.max(0) as u64,
    })
}

pub fn clear_listening_history(db: &Database) -> Result<(), AppError> {
    let mut conn = db.lock_conn()?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::io(format!("Failed to start clear-history transaction: {e}")))?;
    tx.execute("DELETE FROM listening_history;", [])
        .map_err(|e| AppError::io(format!("Failed to clear listening history: {e}")))?;
    tx.execute(
        "UPDATE tracks SET legacy_play_count = 0, legacy_last_played_at = NULL;",
        [],
    )
    .map_err(|e| AppError::io(format!("Failed to clear legacy play counts: {e}")))?;
    tx.commit()
        .map_err(|e| AppError::io(format!("Failed to commit clear-history transaction: {e}")))?;
    Ok(())
}
