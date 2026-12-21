use crate::database::repositories::library_repo::{self, ScannedTrackRecord};
use crate::database::Database;
use crate::fs_security::AuthorizedLibraryState;
use crate::library::{encode_optimized_image, scan_folder_into_db, ScanControlState};
use crate::models::LibraryQuery;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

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
            "aura_bench_{}_{}_{}",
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

fn seed_synthetic_tracks(db: &Database, count: usize) {
    let mut batch = Vec::with_capacity(500);
    for i in 0..count {
        batch.push(ScannedTrackRecord {
            id: format!("bench-{i}"),
            path: format!("/music/artist_{}/album_{}/track_{i}.mp3", i % 200, i % 500),
            title: format!("Track Title {i}"),
            artist_display: format!("Artist {}", i % 200),
            artists: vec![format!("Artist {}", i % 200)],
            album_title: format!("Album {}", i % 500),
            album_artist: Some(format!("Artist {}", i % 200)),
            genre_display: Some(format!("Genre {}", i % 20)),
            genres: vec![format!("Genre {}", i % 20)],
            year: Some(2000 + (i % 25) as u32),
            track_number: Some((i % 20 + 1) as u32),
            disc_number: Some(1),
            duration_ms: 180_000 + (i as u64 % 120) * 1000,
            bitrate: Some(320),
            sample_rate: Some(44100),
            channels: Some(2),
            format: Some("MP3".to_string()),
            file_size: 4_000_000,
            modified_at: 1_700_000_000_000,
        });
        if batch.len() >= 500 {
            library_repo::upsert_scanned_tracks_batch(db, None, &batch).unwrap();
            batch.clear();
        }
    }
    if !batch.is_empty() {
        library_repo::upsert_scanned_tracks_batch(db, None, &batch).unwrap();
    }
}

#[test]
#[ignore]
fn bench_database_and_scan_baseline() {
    for &size in &[100usize, 1_000, 10_000, 50_000] {
        let db = Database::open_in_memory().unwrap();
        let t_seed = Instant::now();
        seed_synthetic_tracks(&db, size);
        let seed_ms = t_seed.elapsed().as_secs_f64() * 1000.0;

        let t_search = Instant::now();
        let res = library_repo::query_tracks(
            &db,
            &LibraryQuery {
                search: Some("Title 99".to_string()),
                sort_by: Some("title".to_string()),
                limit: Some(50),
                offset: Some(0),
                ..Default::default()
            },
        )
        .unwrap();
        let search_ms = t_search.elapsed().as_secs_f64() * 1000.0;

        let t_artists = Instant::now();
        let _ = library_repo::list_artists(&db).unwrap();
        let artists_ms = t_artists.elapsed().as_secs_f64() * 1000.0;

        let t_albums = Instant::now();
        let _ = library_repo::list_albums(&db).unwrap();
        let albums_ms = t_albums.elapsed().as_secs_f64() * 1000.0;

        let t_genres = Instant::now();
        let _ = library_repo::list_genres(&db).unwrap();
        let genres_ms = t_genres.elapsed().as_secs_f64() * 1000.0;

        println!(
            "[BENCH size={size}] seed={seed_ms:.2}ms | search={search_ms:.2}ms (hits={}) | artists={artists_ms:.2}ms | albums={albums_ms:.2}ms | genres={genres_ms:.2}ms",
            res.total
        );
    }

    // EXPLAIN QUERY PLAN for FTS5 search + composite index ORDER BY
    let db = Database::open_in_memory().unwrap();
    let conn = db.lock_conn().unwrap();
    let mut stmt = conn
        .prepare("EXPLAIN QUERY PLAN SELECT id FROM tracks WHERE is_available = 1 AND rowid IN (SELECT rowid FROM tracks_fts WHERE tracks_fts MATCH '\"Title\"* \"99\"*') ORDER BY title COLLATE NOCASE, path ASC LIMIT 50;")
        .unwrap();
    let rows = stmt.query_map([], |r| r.get::<_, String>(3)).unwrap();
    for r in rows {
        println!("[EQP] {}", r.unwrap());
    }

    // Real WAV scan benchmark (100 files)
    let dir = TempDirGuard::new("scan_100");
    for i in 0..100 {
        write_test_wav(&dir.path.join(format!("song_{i:03}.wav")), 1);
    }
    let db2 = Database::open_in_memory().unwrap();
    let lib_state = AuthorizedLibraryState::default();
    let ctrl = ScanControlState::default();
    let c = lib_state
        .authorize_directory(&dir.path.to_string_lossy())
        .unwrap();
    let f = library_repo::add_music_folder(&db2, &c.to_string_lossy()).unwrap();

    let t_cold = Instant::now();
    scan_folder_into_db(&lib_state, &db2, &ctrl, f.id, &c.to_string_lossy(), None).unwrap();
    let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;

    let t_inc = Instant::now();
    scan_folder_into_db(&lib_state, &db2, &ctrl, f.id, &c.to_string_lossy(), None).unwrap();
    let inc_ms = t_inc.elapsed().as_secs_f64() * 1000.0;

    println!("[BENCH scan 100 WAV] cold={cold_ms:.2}ms | incremental={inc_ms:.2}ms");

    // Artwork encode benchmark (1024x1024 PNG -> 720x720 JPEG)
    let img = image::RgbaImage::from_fn(1024, 1024, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
    });
    let mut png_bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut png_bytes, image::ImageFormat::Png)
        .unwrap();
    let raw = png_bytes.into_inner();
    let t_art = Instant::now();
    let _ = encode_optimized_image(&raw);
    let art_ms = t_art.elapsed().as_secs_f64() * 1000.0;
    println!(
        "[BENCH artwork 1024x1024 PNG ({} bytes)] encode={art_ms:.2}ms",
        raw.len()
    );
}
