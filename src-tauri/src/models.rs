use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrackInfo {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub path: String,
    pub duration: f64,
    pub duration_ms: u64,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u8>,
    pub format: Option<String>,
    pub file_size: u64,
    pub modified_at: i64,
    pub is_available: bool,
    pub folder_id: Option<i64>,
    pub play_count: u64,
    pub legacy_play_count: u64,
    pub last_played: Option<i64>,
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalLyrics {
    pub lyrics: String,
    pub source: String, // "embedded" | "sidecar"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaybackStatus {
    Idle,
    Loading,
    Playing,
    Paused,
    Stopped,
    Finished,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackStateSnapshot {
    pub session_id: u64,
    pub status: PlaybackStatus,
    pub position: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub track_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MusicFolderRecord {
    pub id: i64,
    pub path: String,
    pub enabled: bool,
    pub added_at: i64,
    pub last_scanned_at: Option<i64>,
    pub track_count: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LibraryQuery {
    pub search: Option<String>,
    pub sort_by: Option<String>,
    pub sort_dir: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub favorites_only: Option<bool>,
    pub available_only: Option<bool>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaginatedTracks {
    pub tracks: Vec<TrackInfo>,
    pub total: u64,
    pub limit: u32,
    pub offset: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtistSummary {
    pub name: String,
    pub track_count: u64,
    pub album_count: u64,
    pub sample_track_id: Option<String>,
    pub sample_track_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlbumSummary {
    pub title: String,
    pub album_artist: Option<String>,
    pub year: Option<u32>,
    pub track_count: u64,
    pub total_duration_ms: u64,
    pub sample_track_id: Option<String>,
    pub sample_track_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenreSummary {
    pub name: String,
    pub track_count: u64,
    pub total_duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistSummary {
    pub id: i64,
    pub name: String,
    pub track_count: u64,
    pub total_duration_ms: u64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaylistEntry {
    pub entry_id: i64,
    pub playlist_id: i64,
    pub position: i64,
    pub track: TrackInfo,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlaybackContext {
    Library,
    Album { title: String },
    Artist { name: String },
    Genre { name: String },
    Favorites,
    Search { query: String },
    Playlist { playlist_id: i64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgressEvent {
    pub folder_id: i64,
    pub scanned: usize,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub missing: usize,
    pub finished: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeBucketStat {
    pub label: String,
    pub listened_ms: u64,
    pub play_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedStat {
    pub name: String,
    pub subtitle: Option<String>,
    pub listened_ms: u64,
    pub play_count: u64,
    pub sample_track_id: Option<String>,
    pub sample_track_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalyticsSummary {
    pub total_listened_ms: u64,
    pub total_counted_plays: u64,
    pub legacy_total_plays: u64,
    pub top_tracks: Vec<TrackInfo>,
    pub top_artists: Vec<RankedStat>,
    pub top_albums: Vec<RankedStat>,
    pub recently_played: Vec<TrackInfo>,
    pub daily_stats: Vec<TimeBucketStat>,
    pub weekly_stats: Vec<TimeBucketStat>,
    pub monthly_stats: Vec<TimeBucketStat>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LegacyTrackInput {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub path: String,
    pub duration: Option<f64>,
    #[serde(rename = "playCount")]
    pub play_count: Option<u64>,
    #[serde(rename = "lastPlayed")]
    pub last_played: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LegacyLyricsCacheInput {
    #[serde(rename = "trackPath")]
    pub track_path: String,
    pub source: Option<String>,
    #[serde(rename = "isSynced")]
    pub is_synced: Option<bool>,
    #[serde(rename = "rawLrc")]
    pub raw_lrc: Option<String>,
    #[serde(rename = "plainLyrics")]
    pub plain_lyrics: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LegacyMigrationPayload {
    pub tracks: Vec<LegacyTrackInput>,
    pub favorites: Vec<String>,
    pub lyrics_cache: Vec<LegacyLyricsCacheInput>,
    pub lyric_offsets: HashMap<String, i64>,
    pub preferences: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationReport {
    pub already_migrated: bool,
    pub tracks_imported: usize,
    pub favorites_imported: usize,
    pub lyrics_imported: usize,
    pub settings_imported: usize,
}
