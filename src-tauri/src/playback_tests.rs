use crate::audio::{
    restore_playback_on_player, seek_in_engine, validate_seek_offset, validate_seek_position,
    validate_volume, AudioEngineInner,
};
use crate::fs_security::AuthorizedLibraryState;
use crate::library::scan_authorized_directory_blocking;
use crate::models::PlaybackStatus;
use rodio::source::SineWave;
use rodio::{Player, Source};
use std::fs;
use std::path::PathBuf;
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
            "aura_pb_test_{}_{}_{}",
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

/// Generates a minimal valid PCM WAV file (16-bit mono, 8000 Hz) for real Decoder + seek tests.
fn write_test_wav(path: &std::path::Path, duration_secs: u32) {
    let sample_rate: u32 = 8000;
    let num_samples = sample_rate * duration_secs;
    let data_size = num_samples * 2;
    let chunk_size = 36 + data_size;

    let mut bytes = Vec::with_capacity((44 + data_size) as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&chunk_size.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // AudioFormat = 1
    bytes.extend_from_slice(&1u16.to_le_bytes()); // NumChannels = 1
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // ByteRate
    bytes.extend_from_slice(&2u16.to_le_bytes()); // BlockAlign
    bytes.extend_from_slice(&16u16.to_le_bytes()); // BitsPerSample
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_size.to_le_bytes());
    bytes.resize((44 + data_size) as usize, 0);
    fs::write(path, bytes).unwrap();
}

#[test]
fn test_rodio_natural_completion_detection() {
    let (player, mut mixer_iter) = Player::new();
    let mut inner = AudioEngineInner::new_without_device();

    // Append a very short 20ms sine wave
    let short_source = SineWave::new(440.0).take_duration(Duration::from_millis(20));
    player.append(short_source);
    player.play();

    inner.player = Some(player);
    inner.session_id = 1;
    inner.status = PlaybackStatus::Playing;
    inner.duration = Some(0.02);

    // Before mixer drains samples, status is Playing
    assert_eq!(inner.snapshot().status, PlaybackStatus::Playing);

    // Drain mixer until source completes naturally
    for _ in 0..4000 {
        if mixer_iter.next().is_none() {
            break;
        }
    }

    // Now Rodio player.empty() is true -> snapshot transitions to Finished once
    let snap = inner.snapshot();
    assert_eq!(snap.status, PlaybackStatus::Finished);
    assert_eq!(snap.session_id, 1);
    assert_eq!(snap.position, 0.02);

    // Subsequent snapshot preserves Finished with same session_id
    let snap2 = inner.snapshot();
    assert_eq!(snap2.status, PlaybackStatus::Finished);
    assert_eq!(snap2.session_id, 1);
}

#[test]
fn test_seeking_while_playing_and_while_paused() {
    let dir = TempDirGuard::new("seek_wav");
    let wav_path = dir.path.join("tone.wav");
    write_test_wav(&wav_path, 5);

    let (player, mixer) = Player::new();
    std::thread::spawn(move || for _ in mixer {});
    let mut inner = AudioEngineInner::new_without_device();
    let file = fs::File::open(&wav_path).unwrap();
    let decoder = rodio::Decoder::try_from(std::io::BufReader::new(file)).unwrap();
    player.append(decoder);
    player.play();

    inner.player = Some(player);
    inner.session_id = 1;
    inner.status = PlaybackStatus::Playing;
    inner.current_path = Some(wav_path.clone());
    inner.duration = Some(5.0);

    // Seek while playing
    let snap_playing = seek_in_engine(&mut inner, 2.5).expect("seek while playing");
    assert_eq!(snap_playing.status, PlaybackStatus::Playing);

    // Pause and seek while paused -> must preserve Paused status
    inner.player.as_ref().unwrap().pause();
    inner.status = PlaybackStatus::Paused;
    let snap_paused = seek_in_engine(&mut inner, 1.25).expect("seek while paused");
    assert_eq!(snap_paused.status, PlaybackStatus::Paused);
    assert!(inner.player.as_ref().unwrap().is_paused());
}

#[test]
fn test_failed_seek_preserves_previous_playback_state() {
    struct UnseekableSource(rodio::source::TakeDuration<SineWave>);
    impl Iterator for UnseekableSource {
        type Item = f32;
        fn next(&mut self) -> Option<Self::Item> {
            self.0.next()
        }
    }
    impl Source for UnseekableSource {
        fn current_span_len(&self) -> Option<usize> {
            self.0.current_span_len()
        }
        fn channels(&self) -> std::num::NonZero<u16> {
            self.0.channels()
        }
        fn sample_rate(&self) -> std::num::NonZero<u32> {
            self.0.sample_rate()
        }
        fn total_duration(&self) -> Option<Duration> {
            self.0.total_duration()
        }
        fn try_seek(&mut self, _pos: Duration) -> Result<(), rodio::source::SeekError> {
            Err(rodio::source::SeekError::NotSupported {
                underlying_source: "UnseekableSource",
            })
        }
    }

    let dir = TempDirGuard::new("seek_fail");
    let missing_path = dir.path.join("missing.wav");

    let (player, mixer) = Player::new();
    std::thread::spawn(move || for _ in mixer {});
    let mut inner = AudioEngineInner::new_without_device();
    player.append(UnseekableSource(
        SineWave::new(440.0).take_duration(Duration::from_secs(5)),
    ));
    player.play();

    inner.player = Some(player);
    inner.session_id = 42;
    inner.status = PlaybackStatus::Playing;
    // Point current_path to a missing file so fallback decoder fails when native seek fails
    inner.current_path = Some(missing_path);
    inner.duration = Some(5.0);

    let err = seek_in_engine(&mut inner, 2.0);
    assert!(err.is_err());

    // Previous playback state and session_id must be preserved
    assert_eq!(inner.status, PlaybackStatus::Playing);
    assert_eq!(inner.session_id, 42);
    assert!(!inner.player.as_ref().unwrap().empty());
}

#[test]
fn test_fractional_duration_and_corrupted_audio_handling() {
    let dir = TempDirGuard::new("frac_corrupt");
    let wav_path = dir.path.join("short.wav");
    let corrupt_path = dir.path.join("corrupt.mp3");

    // 1.5s WAV
    let sample_rate: u32 = 8000;
    let num_samples = 12000u32;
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
    fs::write(&wav_path, bytes).unwrap();

    fs::write(&corrupt_path, b"not-valid-mp3-data").unwrap();

    let state = AuthorizedLibraryState::default();
    state
        .authorize_directory(&dir.path.to_string_lossy())
        .unwrap();

    let tracks = scan_authorized_directory_blocking(&state, &dir.path.to_string_lossy()).unwrap();
    assert_eq!(tracks.len(), 1);
    assert!((tracks[0].duration - 1.5).abs() < 0.05);
}

#[test]
fn test_audio_validation_boundaries() {
    assert!(validate_seek_position(0.0).is_ok());
    assert!(validate_seek_position(f64::NAN).is_err());
    assert!(validate_seek_offset(f64::INFINITY).is_err());
    assert!(validate_volume(0.0).is_ok());
    assert!(validate_volume(1.0).is_ok());
    assert!(validate_volume(1.5).is_err());
}

#[test]
fn test_device_replacement_during_playback_and_while_paused() {
    let dir = TempDirGuard::new("device_swap");
    let wav_path = dir.path.join("song.wav");
    write_test_wav(&wav_path, 4);

    // 1. Replacement while Playing
    let (old_player, m1) = Player::new();
    std::thread::spawn(move || for _ in m1 {});
    let (new_player, m2) = Player::new();
    std::thread::spawn(move || for _ in m2 {});
    let mut inner = AudioEngineInner::new_without_device();
    inner.player = Some(old_player);
    inner.session_id = 5;
    inner.status = PlaybackStatus::Playing;
    inner.current_path = Some(wav_path.clone());
    inner.duration = Some(4.0);
    inner.volume = 0.65;

    let snap = restore_playback_on_player(
        &mut inner,
        new_player,
        PlaybackStatus::Playing,
        Some(wav_path.clone()),
        1.5,
    )
    .expect("restore while playing");
    assert_eq!(snap.status, PlaybackStatus::Playing);
    assert!((snap.position - 1.5).abs() < 0.01);
    assert!((snap.volume - 0.65).abs() < 0.001);
    assert!(!inner.player.as_ref().unwrap().is_paused());

    // 2. Replacement while Paused
    let (new_player_paused, m3) = Player::new();
    std::thread::spawn(move || for _ in m3 {});
    let snap_paused = restore_playback_on_player(
        &mut inner,
        new_player_paused,
        PlaybackStatus::Paused,
        Some(wav_path),
        2.0,
    )
    .expect("restore while paused");
    assert_eq!(snap_paused.status, PlaybackStatus::Paused);
    assert!((snap_paused.position - 2.0).abs() < 0.01);
    assert!(inner.player.as_ref().unwrap().is_paused());
}

#[test]
fn test_list_output_devices_handles_gracefully() {
    match crate::audio::list_output_devices(None) {
        Ok(devices) => {
            for dev in &devices {
                assert!(!dev.id.is_empty());
                assert!(!dev.name.is_empty());
            }
        }
        Err(err) => {
            // In headless environments without an audio daemon, an AppError is acceptable
            assert!(!err.message.is_empty());
        }
    }
}

#[test]
fn test_show_in_file_manager_rejects_missing_file() {
    let missing = std::path::PathBuf::from("/nonexistent/aura_missing_track_12345.flac");
    let res = crate::platform::show_in_file_manager(&missing);
    assert!(res.is_err());
}

#[test]
fn test_media_controls_state_default_and_shutdown() {
    let state = crate::media_controls::MediaControlsState::default();
    assert!(!state.is_active());
    state.set_playback(PlaybackStatus::Paused, 0.0);
    state.set_metadata("Title", "Artist", "Album", None, None);
    state.shutdown();
    assert!(!state.is_active());
}

#[test]
fn test_tauri_conf_bundle_metadata_valid() {
    let raw = include_str!("../tauri.conf.json");
    let conf: serde_json::Value = serde_json::from_str(raw).expect("valid tauri.conf.json");
    assert_eq!(conf["bundle"]["category"], "AudioVideo");
    assert_eq!(
        conf["bundle"]["windows"]["nsis"]["installMode"],
        "currentUser"
    );
    let deb_deps = conf["bundle"]["linux"]["deb"]["depends"]
        .as_array()
        .expect("deb depends array");
    assert!(deb_deps.iter().any(|v| v == "libwebkit2gtk-4.1-0"));
    assert!(deb_deps.iter().any(|v| v == "libasound2"));
}
