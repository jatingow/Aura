use crate::artwork_cache::{ArtworkVariant, DiskArtworkCache};
use crate::audio::{seek_in_engine, AudioEngineInner};
use crate::database::migrations::LATEST_SCHEMA_VERSION;
use crate::database::repositories::{history_repo, library_repo, playlist_repo, settings_repo};
use crate::database::Database;
use crate::fs_security::AuthorizedLibraryState;
use crate::library::{scan_folder_into_db, ScanControlState};
use crate::models::{
    LegacyLyricsCacheInput, LegacyMigrationPayload, LegacyTrackInput, LibraryQuery, PlaybackStatus,
};
use rodio::Player;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "aura_db_test_{}_{}_{}",
            prefix,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write_test_wav(path: &Path, duration_secs: u32) {
    let sample_rate: u32 = 8000;
    let num_samples = sample_rate * duration_secs;
    let data_size = num_samples * 2;
    let mut bytes = Vec::with_capacity((44 + data_size) as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    bytes.resize((44 + data_size) as usize, 0);
    fs::write(path, bytes).unwrap();
}

#[test]
fn test_database_init_and_migrations() {
    let db = Database::open_in_memory().expect("open in-memory db");
    let conn = db.lock_conn().unwrap();
    let version: i64 = conn
        .query_row("SELECT MAX(version) FROM schema_migrations;", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(version, LATEST_SCHEMA_VERSION);

    let fk_enabled: i64 = conn
        .query_row("PRAGMA foreign_keys;", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk_enabled, 1);
}

#[test]
fn test_accent_mode_is_a_persistable_user_setting() {
    let db = Database::open_in_memory().unwrap();
    assert!(settings_repo::is_user_setting("aura_accent_mode"));
    settings_repo::set_setting(&db, "aura_accent_mode", "fixed").unwrap();
    settings_repo::set_setting(&db, "aura_accent_color", "purple").unwrap();
    let settings = settings_repo::get_all_settings(&db).unwrap();
    assert_eq!(
        settings.get("aura_accent_mode").map(String::as_str),
        Some("fixed")
    );
    assert_eq!(
        settings.get("aura_accent_color").map(String::as_str),
        Some("purple")
    );
}

#[test]
fn test_legacy_migration_idempotent_and_safe() {
    let db = Database::open_in_memory().unwrap();
    let mut offsets = HashMap::new();
    offsets.insert("/music/legacy.mp3".to_string(), 250);
    let mut prefs = HashMap::new();
    prefs.insert("aura_base_theme".to_string(), "amoled".to_string());

    let payload = LegacyMigrationPayload {
        tracks: vec![
            LegacyTrackInput {
                title: Some("Legacy Song".to_string()),
                artist: Some("Old Artist".to_string()),
                album: Some("Old Album".to_string()),
                path: "/music/legacy.mp3".to_string(),
                duration: Some(123.5),
                play_count: Some(7),
                last_played: Some(1_700_000_000_000),
            },
            // Malformed empty path should be skipped gracefully
            LegacyTrackInput {
                path: "   ".to_string(),
                ..Default::default()
            },
        ],
        favorites: vec!["/music/legacy.mp3".to_string()],
        lyrics_cache: vec![LegacyLyricsCacheInput {
            track_path: "/music/legacy.mp3".to_string(),
            source: Some("lrclib".to_string()),
            is_synced: Some(true),
            raw_lrc: Some("[00:01.00]Legacy lyric".to_string()),
            plain_lyrics: Some("Legacy lyric".to_string()),
        }],
        lyric_offsets: offsets,
        preferences: prefs,
    };

    let report1 = settings_repo::migrate_legacy_data(&db, &payload).unwrap();
    assert!(!report1.already_migrated);
    assert_eq!(report1.tracks_imported, 1);
    assert_eq!(report1.favorites_imported, 1);
    assert_eq!(report1.lyrics_imported, 1);
    assert_eq!(report1.settings_imported, 1);

    // Migrated tracks are NOT marked available/authorized until scanned from an authorized directory
    let avail_page = library_repo::query_tracks(
        &db,
        &LibraryQuery {
            available_only: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(avail_page.total, 0);

    let all_page = library_repo::query_tracks(
        &db,
        &LibraryQuery {
            available_only: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(all_page.total, 1);
    assert_eq!(all_page.tracks[0].legacy_play_count, 7);

    // Repeated migration is a safe no-op
    let report2 = settings_repo::migrate_legacy_data(&db, &payload).unwrap();
    assert!(report2.already_migrated);
    assert_eq!(report2.tracks_imported, 0);
}

#[test]
fn test_multiple_folders_incremental_scan_and_missing_files() {
    let dir1 = TempDirGuard::new("folder1");
    let dir2 = TempDirGuard::new("folder2");
    let song1 = dir1.path.join("alpha.wav");
    let song2 = dir2.path.join("beta.wav");
    write_test_wav(&song1, 2);
    write_test_wav(&song2, 3);

    let db = Database::open_in_memory().unwrap();
    let lib_state = AuthorizedLibraryState::default();
    let ctrl = ScanControlState::default();

    let c1 = lib_state
        .authorize_directory(&dir1.path.to_string_lossy())
        .unwrap();
    let c2 = lib_state
        .authorize_directory(&dir2.path.to_string_lossy())
        .unwrap();

    let f1 = library_repo::add_music_folder(&db, &c1.to_string_lossy()).unwrap();
    let f2 = library_repo::add_music_folder(&db, &c2.to_string_lossy()).unwrap();

    // Initial scan
    let p1 =
        scan_folder_into_db(&lib_state, &db, &ctrl, f1.id, &c1.to_string_lossy(), None).unwrap();
    assert_eq!(p1.added, 1);
    let p2 =
        scan_folder_into_db(&lib_state, &db, &ctrl, f2.id, &c2.to_string_lossy(), None).unwrap();
    assert_eq!(p2.added, 1);

    // Second scan skips unchanged files
    let p1_again =
        scan_folder_into_db(&lib_state, &db, &ctrl, f1.id, &c1.to_string_lossy(), None).unwrap();
    assert_eq!(p1_again.unchanged, 1);
    assert_eq!(p1_again.added, 0);

    // Favorite song1, then delete song1 from disk and rescan -> marked unavailable, favorite preserved
    let page = library_repo::query_tracks(&db, &LibraryQuery::default()).unwrap();
    let track1 = page
        .tracks
        .iter()
        .find(|t| t.title == "alpha")
        .unwrap()
        .clone();
    playlist_repo::toggle_favorite(&db, &track1.id).unwrap();

    fs::remove_file(&song1).unwrap();
    let p1_missing =
        scan_folder_into_db(&lib_state, &db, &ctrl, f1.id, &c1.to_string_lossy(), None).unwrap();
    assert_eq!(p1_missing.missing, 1);

    // Favorites still preserve track1
    let favs = playlist_repo::list_favorites(&db).unwrap();
    assert_eq!(favs.len(), 1);
    assert!(!favs[0].is_available);

    // Removing folder2 does NOT delete song2 from disk
    library_repo::remove_music_folder(&db, f2.id).unwrap();
    assert!(song2.exists());
}

#[test]
fn test_scan_cancellation_preserves_existing_tracks() {
    let dir = TempDirGuard::new("cancel_scan");
    let song = dir.path.join("track.wav");
    write_test_wav(&song, 1);

    let db = Database::open_in_memory().unwrap();
    let lib_state = AuthorizedLibraryState::default();
    let ctrl = ScanControlState::default();
    let c = lib_state
        .authorize_directory(&dir.path.to_string_lossy())
        .unwrap();
    let f = library_repo::add_music_folder(&db, &c.to_string_lossy()).unwrap();

    scan_folder_into_db(&lib_state, &db, &ctrl, f.id, &c.to_string_lossy(), None).unwrap();

    // Request cancellation before scanning -> cancelled=true and track is NOT marked missing
    ctrl.request_cancel();
    let res =
        scan_folder_into_db(&lib_state, &db, &ctrl, f.id, &c.to_string_lossy(), None).unwrap();
    assert!(res.cancelled);
    assert_eq!(res.missing, 0);

    let page = library_repo::query_tracks(&db, &LibraryQuery::default()).unwrap();
    assert_eq!(page.total, 1);
}

#[test]
fn test_search_sorting_filtering_pagination_and_playlists() {
    let db = Database::open_in_memory().unwrap();
    for (idx, (title, artist, genre)) in [
        ("Alpha", "Zed", "Rock"),
        ("Beta", "Amy", "Jazz"),
        ("Gamma", "Amy", "Rock"),
    ]
    .iter()
    .enumerate()
    {
        let rec = library_repo::ScannedTrackRecord {
            id: format!("t-{idx}"),
            path: format!("/music/{title}.mp3"),
            title: title.to_string(),
            artist_display: artist.to_string(),
            artists: vec![artist.to_string()],
            album_title: "Test Album".to_string(),
            album_artist: None,
            genre_display: Some(genre.to_string()),
            genres: vec![genre.to_string()],
            year: Some(2024),
            track_number: Some((idx + 1) as u32),
            disc_number: Some(1),
            duration_ms: 180_000,
            bitrate: Some(320),
            sample_rate: Some(44100),
            channels: Some(2),
            format: Some("MP3".to_string()),
            file_size: 1024,
            modified_at: 1000,
        };
        library_repo::upsert_scanned_track(&db, None, &rec).unwrap();
    }

    // Filter by genre + pagination
    let rock_page = library_repo::query_tracks(
        &db,
        &LibraryQuery {
            genre: Some("Rock".to_string()),
            limit: Some(1),
            offset: Some(0),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(rock_page.total, 2);
    assert_eq!(rock_page.tracks.len(), 1);

    // Search
    let search_page = library_repo::query_tracks(
        &db,
        &LibraryQuery {
            search: Some("Amy".to_string()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(search_page.total, 2);

    // Playlists: repeated tracks, reordering, deletion
    let pl = playlist_repo::create_playlist(&db, "Workout").unwrap();
    let e1 = playlist_repo::add_track_to_playlist(&db, pl.id, "t-0").unwrap();
    let e2 = playlist_repo::add_track_to_playlist(&db, pl.id, "t-0").unwrap(); // repeated track!
    let e3 = playlist_repo::add_track_to_playlist(&db, pl.id, "t-1").unwrap();
    assert_ne!(e1, e2);

    playlist_repo::reorder_playlist_tracks(&db, pl.id, &[e3, e1, e2]).unwrap();
    let entries = playlist_repo::get_playlist_tracks(&db, pl.id).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].entry_id, e3);
    assert_eq!(entries[1].entry_id, e1);

    playlist_repo::delete_playlist(&db, pl.id).unwrap();
    assert!(playlist_repo::list_playlists(&db).unwrap().is_empty());
}

#[test]
fn test_listening_time_excludes_pauses_and_seeks_and_dedups_sessions() {
    let dir = TempDirGuard::new("listen_time");
    let wav = dir.path.join("tone.wav");
    write_test_wav(&wav, 6);

    let (player, mixer) = Player::new();
    std::thread::spawn(move || for _ in mixer {});

    let mut inner = AudioEngineInner::new_without_device();
    let file = fs::File::open(&wav).unwrap();
    let decoder = rodio::Decoder::try_from(std::io::BufReader::new(file)).unwrap();
    player.append(decoder);
    player.play();

    inner.player = Some(player);
    inner.session_id = 10;
    inner.current_track_id = Some("track-10".to_string());
    inner.current_path = Some(wav);
    inner.duration = Some(6.0);
    inner.status = PlaybackStatus::Playing;
    inner.active_play_started = Some(std::time::Instant::now());

    std::thread::sleep(Duration::from_millis(60));
    // Seek forward by 4 seconds -> must NOT inflate actual listened_ms!
    seek_in_engine(&mut inner, 4.0).unwrap();
    // Pause -> stops accumulating
    inner.accumulate_listen_time();
    inner.status = PlaybackStatus::Paused;
    let paused_ms = inner.total_listened_ms();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(inner.total_listened_ms(), paused_ms);
    assert!(
        paused_ms < 500,
        "Seek jump must not inflate listened_ms (got {paused_ms})"
    );

    // Verify DB session deduplication and analytics aggregation
    let db = Database::open_in_memory().unwrap();
    let rec = library_repo::ScannedTrackRecord {
        id: "track-10".to_string(),
        path: "/music/tone.wav".to_string(),
        title: "Tone".to_string(),
        artist_display: "Synth".to_string(),
        artists: vec!["Synth".to_string()],
        album_title: "Waves".to_string(),
        album_artist: None,
        genre_display: Some("Electronic".to_string()),
        genres: vec!["Electronic".to_string()],
        year: Some(2025),
        track_number: Some(1),
        disc_number: Some(1),
        duration_ms: 6000,
        bitrate: None,
        sample_rate: Some(8000),
        channels: Some(1),
        format: Some("WAV".to_string()),
        file_size: 1000,
        modified_at: 1000,
    };
    library_repo::upsert_scanned_track(&db, None, &rec).unwrap();

    history_repo::record_or_update_listening_session(
        &db,
        10,
        "track-10",
        1000,
        36000,
        35_000,
        Some(60_000),
        false,
        false,
    )
    .unwrap();
    // Duplicate session_id updates instead of creating a second row
    history_repo::record_or_update_listening_session(
        &db,
        10,
        "track-10",
        1000,
        41000,
        40_000,
        Some(60_000),
        true,
        false,
    )
    .unwrap();

    let summary = history_repo::get_analytics_summary(&db, None).unwrap();
    assert_eq!(summary.total_counted_plays, 1);
    assert_eq!(summary.total_listened_ms, 40_000);
}

#[test]
fn test_database_backup_and_restore() {
    let dir = TempDirGuard::new("db_backup");
    let db_path = dir.path.join("live.db");
    let backup_path = dir.path.join("backup.db");
    let bad_path = dir.path.join("bad.db");

    let db = Database::open_at(&db_path).unwrap();
    let pl = playlist_repo::create_playlist(&db, "Roadtrip").unwrap();
    db.backup_to(&backup_path).unwrap();

    // Mutate live DB after backup
    playlist_repo::delete_playlist(&db, pl.id).unwrap();
    assert!(playlist_repo::list_playlists(&db).unwrap().is_empty());

    // Invalid backup file must be rejected
    fs::write(&bad_path, b"not a sqlite database").unwrap();
    assert!(db.restore_from(&bad_path).is_err());

    // Valid backup restores playlist
    db.restore_from(&backup_path).unwrap();
    let restored = playlist_repo::list_playlists(&db).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].name, "Roadtrip");
}

#[test]
fn test_disk_artwork_cache_fingerprint_invalidation_and_safety() {
    let dir = TempDirGuard::new("disk_art");
    let cache = DiskArtworkCache::new(dir.path.join("art_cache"));

    // Unsafe track_id with path traversal is rejected
    cache.put_jpeg("../evil", 100, 1000, ArtworkVariant::Thumb, b"jpegdata");
    assert!(cache
        .get("../evil", 100, 1000, ArtworkVariant::Thumb)
        .is_none());

    // Valid put + get
    cache.put_jpeg("abc123", 100, 1000, ArtworkVariant::Thumb, b"jpegdata");
    let hit = cache.get("abc123", 100, 1000, ArtworkVariant::Thumb);
    assert!(hit.is_some());

    // Changed file_size/modified_at invalidates cache lookup
    assert!(cache
        .get("abc123", 101, 1000, ArtworkVariant::Thumb)
        .is_none());
    assert!(cache
        .get("abc123", 100, 2000, ArtworkVariant::Full)
        .is_none());

    // Clear removes cached files
    let cleared = cache.clear().unwrap();
    assert_eq!(cleared, 1);
    assert!(cache
        .get("abc123", 100, 1000, ArtworkVariant::Thumb)
        .is_none());
}

#[test]
fn test_session_ids_survive_database_reopen() {
    let dir = TempDirGuard::new("session_reopen");
    let path = dir.path.join("aura.db");
    let first = {
        let db = Database::open_at(&path).unwrap();
        let first = history_repo::reserve_session_id(&db).unwrap();
        assert_eq!(history_repo::reserve_session_id(&db).unwrap(), first + 1);
        first
    };
    let db = Database::open_at(&path).unwrap();
    assert_eq!(history_repo::reserve_session_id(&db).unwrap(), first + 2);
    // A reserved identity must never be writable through user setting migration.
    assert!(!settings_repo::is_user_setting("internal_session_sequence"));
}

#[test]
fn test_restore_rejects_wrong_schema_and_backup_refuses_overwrite() {
    let dir = TempDirGuard::new("invalid_schema");
    let db = Database::open_in_memory().unwrap();
    playlist_repo::create_playlist(&db, "Keep me").unwrap();
    let backup = dir.path.join("backup.db");
    db.backup_to(&backup).unwrap();
    assert!(db.backup_to(&backup).is_err());

    let forged = dir.path.join("forged.db");
    let conn = rusqlite::Connection::open(&forged).unwrap();
    conn.execute_batch("CREATE TABLE tracks(id TEXT); CREATE TABLE schema_migrations (version INTEGER); INSERT INTO schema_migrations VALUES (2);").unwrap();
    drop(conn);
    assert!(db.restore_from(&forged).is_err());
    assert_eq!(
        playlist_repo::list_playlists(&db).unwrap()[0].name,
        "Keep me"
    );
}

#[test]
fn test_sqlite_lyrics_offset_survives_cache_clear() {
    let db = Database::open_in_memory().unwrap();
    let payload = LegacyMigrationPayload {
        tracks: vec![LegacyTrackInput {
            path: "/music/lyrics.mp3".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    settings_repo::migrate_legacy_data(&db, &payload).unwrap();
    let track = library_repo::query_tracks(
        &db,
        &LibraryQuery {
            available_only: Some(false),
            ..Default::default()
        },
    )
    .unwrap()
    .tracks
    .remove(0);
    settings_repo::set_lyrics_offset(&db, &track.id, 450).unwrap();
    settings_repo::save_cached_lyrics(
        &db,
        &track.id,
        "embedded",
        true,
        Some("[00:01.00]Test line"),
        Some("Test line"),
    )
    .unwrap();
    assert_eq!(settings_repo::get_cached_lyrics_count(&db).unwrap(), 1);
    assert_eq!(
        settings_repo::get_cached_lyrics(&db, &track.id)
            .unwrap()
            .unwrap()
            .offset_ms,
        450
    );
    assert_eq!(settings_repo::clear_lyrics_cache(&db).unwrap(), 1);
    assert_eq!(settings_repo::get_cached_lyrics_count(&db).unwrap(), 0);
    let cached = settings_repo::get_cached_lyrics(&db, &track.id)
        .unwrap()
        .unwrap();
    assert_eq!(cached.offset_ms, 450);
    assert!(cached.raw_lrc.is_none());
}

#[test]
fn test_restore_preserves_data_without_granting_folder_access() {
    let dir = TempDirGuard::new("restore_authorization");
    write_test_wav(&dir.path.join("protected.wav"), 1);
    let db = Database::open_in_memory().unwrap();
    let authorization = AuthorizedLibraryState::default();
    let root = authorization
        .authorize_directory(&dir.path.to_string_lossy())
        .unwrap();
    let folder = library_repo::add_music_folder(&db, &root.to_string_lossy()).unwrap();
    scan_folder_into_db(
        &authorization,
        &db,
        &ScanControlState::default(),
        folder.id,
        &root.to_string_lossy(),
        None,
    )
    .unwrap();
    let page = library_repo::query_tracks(&db, &LibraryQuery::default()).unwrap();
    playlist_repo::toggle_favorite(&db, &page.tracks[0].id).unwrap();
    settings_repo::set_setting(&db, "aura_offline_mode", "false").unwrap();

    let backup = dir.path.join("restore.db");
    db.backup_to(&backup).unwrap();
    let restored = Database::open_in_memory().unwrap();
    restored.restore_authorized(&backup, Some(&[])).unwrap();
    assert!(!library_repo::list_music_folders(&restored).unwrap()[0].enabled);
    assert_eq!(
        library_repo::query_tracks(
            &restored,
            &LibraryQuery {
                available_only: Some(true),
                ..Default::default()
            },
        )
        .unwrap()
        .total,
        0
    );
    assert!(!playlist_repo::list_favorites(&restored).unwrap()[0].is_available);
    assert_eq!(
        settings_repo::get_setting(&restored, "aura_offline_mode")
            .unwrap()
            .as_deref(),
        Some("true")
    );
    assert_eq!(
        settings_repo::get_setting(&restored, "aura_preferences_migrated_v2")
            .unwrap()
            .as_deref(),
        Some("true")
    );
}

#[test]
fn test_metadata_edit_updates_file_database_and_preserves_library_identity() {
    use crate::metadata::{update_track_metadata, MetadataEdit};
    use base64::{engine::general_purpose, Engine as _};
    use lofty::{
        file::TaggedFileExt,
        picture::PictureType,
        probe::Probe,
        tag::{Accessor, TagExt},
    };
    let dir = TempDirGuard::new("edit_metadata");
    let wav = dir.path.join("original.wav");
    write_test_wav(&wav, 2);
    // Existing unrelated tags must survive edits.
    let mut tag = lofty::tag::Tag::new(lofty::tag::TagType::Id3v2);
    tag.set_comment("Keep this comment".into());
    tag.set_title("Original".into());
    tag.save_to_path(&wav, lofty::config::WriteOptions::default())
        .unwrap();
    let db = Database::open_in_memory().unwrap();
    let state = AuthorizedLibraryState::default();
    let root = state
        .authorize_directory(&dir.path.to_string_lossy())
        .unwrap();
    let folder = library_repo::add_music_folder(&db, &root.to_string_lossy()).unwrap();
    scan_folder_into_db(
        &state,
        &db,
        &ScanControlState::default(),
        folder.id,
        &root.to_string_lossy(),
        None,
    )
    .unwrap();
    let original = library_repo::query_tracks(&db, &LibraryQuery::default())
        .unwrap()
        .tracks
        .remove(0);
    playlist_repo::toggle_favorite(&db, &original.id).unwrap();
    let playlist = playlist_repo::create_playlist(&db, "Keep playlist").unwrap();
    playlist_repo::add_track_to_playlist(&db, playlist.id, &original.id).unwrap();
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        12,
        12,
        image::Rgb([12, 180, 45]),
    ));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let edit = MetadataEdit {
        title: Some("Edited title".into()),
        artist: Some("Edited artist".into()),
        album: Some("Edited album".into()),
        album_artist: Some("Album artist".into()),
        genre: Some("Jazz".into()),
        track_number: Some(7),
        disc_number: Some(2),
        cover_base64: Some(general_purpose::STANDARD.encode(png.into_inner())),
    };
    let updated = update_track_metadata(
        &db,
        &state,
        &original.id,
        original.file_size,
        original.modified_at,
        &edit,
    )
    .unwrap();
    assert_eq!(updated.id, original.id);
    assert_eq!(updated.title, "Edited title");
    assert_eq!(updated.artist, "Edited artist");
    assert_eq!(updated.album, "Edited album");
    assert_eq!(updated.album_artist.as_deref(), Some("Album artist"));
    assert_eq!(updated.genre.as_deref(), Some("Jazz"));
    assert_eq!(updated.track_number, Some(7));
    assert_eq!(updated.disc_number, Some(2));
    assert_eq!(updated.duration_ms, original.duration_ms);
    assert!(updated.is_favorite);
    assert_eq!(
        playlist_repo::get_playlist_tracks(&db, playlist.id).unwrap()[0]
            .track
            .title,
        "Edited title"
    );

    let tags = Probe::open(&wav).unwrap().read().unwrap();
    let primary = tags.primary_tag().unwrap();
    assert_eq!(primary.title().as_deref(), Some("Edited title"));
    assert_eq!(primary.comment().as_deref(), Some("Keep this comment"));
    assert!(primary
        .pictures()
        .iter()
        .any(|p| p.pic_type() == PictureType::CoverFront));
    let original_bytes = fs::read(&wav).unwrap();
    let invalid = MetadataEdit {
        track_number: Some(10000),
        ..Default::default()
    };
    assert!(update_track_metadata(
        &db,
        &state,
        &updated.id,
        updated.file_size,
        updated.modified_at,
        &invalid
    )
    .is_err());
    assert_eq!(fs::read(&wav).unwrap(), original_bytes);
    let invalid_cover = MetadataEdit {
        cover_base64: Some("not an image".into()),
        ..Default::default()
    };
    assert!(update_track_metadata(
        &db,
        &state,
        &updated.id,
        updated.file_size,
        updated.modified_at,
        &invalid_cover
    )
    .is_err());
    assert_eq!(fs::read(&wav).unwrap(), original_bytes);
    assert!(update_track_metadata(
        &db,
        &state,
        &updated.id,
        updated.file_size + 1,
        updated.modified_at,
        &edit
    )
    .is_err());
    assert_eq!(fs::read(&wav).unwrap(), original_bytes);
    // A revoked root cannot be edited even if a database record still exists.
    state.revoke_directory(&root.to_string_lossy()).unwrap();
    assert!(update_track_metadata(
        &db,
        &state,
        &updated.id,
        updated.file_size,
        updated.modified_at,
        &edit
    )
    .is_err());
    assert_eq!(fs::read(&wav).unwrap(), original_bytes);
    assert_eq!(fs::read_dir(&dir.path).unwrap().count(), 1);
}

#[test]
#[ignore = "requires local ffmpeg CLI and encoders"]
fn test_metadata_edit_common_audio_formats() {
    use crate::metadata::{update_track_metadata, MetadataEdit};
    use base64::{engine::general_purpose, Engine as _};
    use std::process::Command;
    let dir = TempDirGuard::new("metadata_formats");
    let db = Database::open_in_memory().unwrap();
    let state = AuthorizedLibraryState::default();
    let root = state
        .authorize_directory(&dir.path.to_string_lossy())
        .unwrap();
    let folder = library_repo::add_music_folder(&db, &root.to_string_lossy()).unwrap();
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        16,
        16,
        image::Rgb([80, 90, 200]),
    ));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let cover_base64 = general_purpose::STANDARD.encode(png.into_inner());
    for (ext, codec) in [
        ("mp3", "libmp3lame"),
        ("flac", "flac"),
        ("m4a", "aac"),
        ("ogg", "libvorbis"),
        ("wav", "pcm_s16le"),
    ] {
        let path = dir.path.join(format!("song.{ext}"));
        let status = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=1",
                "-c:a",
                codec,
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success(), "generate {ext}");
        let pcm_hash = |path: &Path| {
            let output = Command::new("ffmpeg")
                .args(["-hide_banner", "-loglevel", "error", "-i"])
                .arg(path)
                .args(["-map", "0:a:0", "-f", "hash", "-hash", "SHA256", "-"])
                .output()
                .unwrap();
            assert!(output.status.success(), "decode {ext}");
            output.stdout
        };
        let before = pcm_hash(&path);
        let (size, modified) = crate::artwork_cache::file_fingerprint(&path);
        let record = crate::library::extract_track_metadata(&path, size, modified).unwrap();
        library_repo::upsert_scanned_track(&db, Some(folder.id), &record).unwrap();
        let edit = MetadataEdit {
            title: Some("Updated".into()),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
            album_artist: Some("Album artist".into()),
            genre: Some("Jazz".into()),
            track_number: Some(3),
            disc_number: Some(2),
            cover_base64: Some(cover_base64.clone()),
        };
        let updated = update_track_metadata(&db, &state, &record.id, size, modified, &edit)
            .unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert_eq!(updated.title, "Updated", "{ext}");
        assert_eq!(updated.track_number, Some(3), "{ext}");
        assert_eq!(before, pcm_hash(&path), "{ext} decoded audio changed");
        assert!(
            crate::library::get_album_art_blocking(
                &state,
                None,
                Some(&record.id),
                Some(&record.path),
                ArtworkVariant::Full
            )
            .unwrap()
            .is_some(),
            "{ext} artwork missing"
        );
    }
}
