use crate::audio::{
    validate_seek_offset, validate_seek_position, validate_volume, MAX_SEEK_SECONDS,
};
use crate::fs_security::{
    validate_and_read_lyrics_import, AuthorizedLibraryState, MAX_ARTWORK_INPUT_BYTES,
    MAX_LYRICS_BYTES,
};
use crate::library::{encode_optimized_image, scan_authorized_directory_blocking};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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
            "aura_sec_test_{}_{}_{}",
            prefix,
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[test]
fn test_authorized_and_unauthorized_paths() {
    let music_dir = TempDirGuard::new("auth_music");
    let outside_dir = TempDirGuard::new("outside");

    let allowed_song = music_dir.path().join("song.mp3");
    let outside_song = outside_dir.path().join("secret.mp3");
    let non_audio = music_dir.path().join("notes.txt");

    fs::write(&allowed_song, b"dummy mp3").unwrap();
    fs::write(&outside_song, b"outside mp3").unwrap();
    fs::write(&non_audio, b"not audio").unwrap();

    let state = AuthorizedLibraryState::default();

    // Before authorization, directory and track must be rejected
    assert!(state
        .resolve_authorized_directory(&music_dir.path().to_string_lossy())
        .is_err());
    assert!(state
        .resolve_authorized_track(None, Some(&allowed_song.to_string_lossy()))
        .is_err());

    // Authorize music_dir
    let canonical_dir = state
        .authorize_directory(&music_dir.path().to_string_lossy())
        .expect("authorize directory");
    assert!(canonical_dir.is_dir());

    // Authorized audio file succeeds and returns deterministic ID
    let (id, resolved) = state
        .resolve_authorized_track(None, Some(&allowed_song.to_string_lossy()))
        .expect("resolve authorized track");
    assert!(!id.is_empty());
    assert_eq!(resolved, fs::canonicalize(&allowed_song).unwrap());

    // Lookup by track_id succeeds
    let (id2, resolved2) = state
        .resolve_authorized_track(Some(&id), None)
        .expect("resolve by track_id");
    assert_eq!(id, id2);
    assert_eq!(resolved, resolved2);

    // Outside directory and non-audio extension are rejected
    assert!(state
        .resolve_authorized_track(None, Some(&outside_song.to_string_lossy()))
        .is_err());
    assert!(state
        .resolve_authorized_track(None, Some(&non_audio.to_string_lossy()))
        .is_err());
}

#[cfg(unix)]
#[test]
fn test_symlink_escape_rejected() {
    use std::os::unix::fs::symlink;

    let music_dir = TempDirGuard::new("sym_music");
    let outside_dir = TempDirGuard::new("sym_outside");

    let outside_mp3 = outside_dir.path().join("escaped.mp3");
    let outside_lrc = outside_dir.path().join("escaped.lrc");
    fs::write(&outside_mp3, b"outside").unwrap();
    fs::write(&outside_lrc, b"[00:01.00]Outside").unwrap();

    let link_mp3 = music_dir.path().join("link.mp3");
    symlink(&outside_mp3, &link_mp3).unwrap();

    let real_mp3 = music_dir.path().join("real.mp3");
    fs::write(&real_mp3, b"real").unwrap();
    let link_lrc = music_dir.path().join("real.lrc");
    symlink(&outside_lrc, &link_lrc).unwrap();

    let state = AuthorizedLibraryState::default();
    state
        .authorize_directory(&music_dir.path().to_string_lossy())
        .unwrap();

    // Symlink audio file must be rejected
    assert!(state
        .resolve_authorized_track(None, Some(&link_mp3.to_string_lossy()))
        .is_err());

    // Symlink sidecar read and write must be rejected
    let canonical_real = fs::canonicalize(&real_mp3).unwrap();
    assert!(state.validate_sidecar_read(&canonical_real).is_err());
    assert!(state
        .save_authorized_sidecar(
            None,
            Some(&real_mp3.to_string_lossy()),
            "[00:01.00]Overwrite",
            true
        )
        .is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn test_case_sensitive_linux_paths() {
    let music_dir = TempDirGuard::new("linux_case");
    let exact_file = music_dir.path().join("TrackOne.MP3");
    let wrong_case = music_dir.path().join("trackone.mp3");
    fs::write(&exact_file, b"audio").unwrap();

    let state = AuthorizedLibraryState::default();
    state
        .authorize_directory(&music_dir.path().to_string_lossy())
        .unwrap();

    // Exact case succeeds (and uppercase .MP3 extension is accepted)
    assert!(state
        .resolve_authorized_track(None, Some(&exact_file.to_string_lossy()))
        .is_ok());

    // Wrong filename case on Linux fails
    assert!(state
        .resolve_authorized_track(None, Some(&wrong_case.to_string_lossy()))
        .is_err());
}

#[test]
fn test_invalid_seek_and_volume_inputs() {
    assert!(validate_seek_position(0.0).is_ok());
    assert!(validate_seek_position(123.45).is_ok());
    assert!(validate_seek_position(-0.1).is_err());
    assert!(validate_seek_position(f64::NAN).is_err());
    assert!(validate_seek_position(f64::INFINITY).is_err());
    assert!(validate_seek_position(MAX_SEEK_SECONDS + 1.0).is_err());

    assert!(validate_seek_offset(-10.0).is_ok());
    assert!(validate_seek_offset(f64::NAN).is_err());
    assert!(validate_seek_offset(f64::NEG_INFINITY).is_err());
    assert!(validate_seek_offset(MAX_SEEK_SECONDS + 10.0).is_err());

    assert!(validate_volume(0.0).is_ok());
    assert!(validate_volume(0.5).is_ok());
    assert!(validate_volume(1.0).is_ok());
    assert!(validate_volume(-0.01).is_err());
    assert!(validate_volume(1.01).is_err());
    assert!(validate_volume(f32::NAN).is_err());
    assert!(validate_volume(f32::INFINITY).is_err());
}

#[test]
fn test_oversized_artwork_and_corrupt_image_rejected() {
    // Oversized artwork (> MAX_ARTWORK_INPUT_BYTES) must return None
    let oversized = vec![0xFFu8; MAX_ARTWORK_INPUT_BYTES + 1];
    assert!(encode_optimized_image(&oversized).is_none());

    // Corrupt/non-image bytes must return None (no raw base64 fallback)
    let corrupt = b"not-a-valid-image-payload";
    assert!(encode_optimized_image(corrupt).is_none());

    // Empty bytes must return None
    assert!(encode_optimized_image(&[]).is_none());
}

#[test]
fn test_oversized_and_invalid_lyrics_import() {
    let dir = TempDirGuard::new("lyrics_import");
    let big_lrc = dir.path().join("big.lrc");
    let bad_ext = dir.path().join("evil.exe");
    let valid_lrc = dir.path().join("valid.lrc");

    fs::write(&big_lrc, vec![b'a'; MAX_LYRICS_BYTES + 1]).unwrap();
    fs::write(&bad_ext, b"[00:01.00]Hello").unwrap();
    fs::write(&valid_lrc, b"[00:01.00]Hello world").unwrap();

    assert!(validate_and_read_lyrics_import(&big_lrc.to_string_lossy()).is_err());
    assert!(validate_and_read_lyrics_import(&bad_ext.to_string_lossy()).is_err());
    assert_eq!(
        validate_and_read_lyrics_import(&valid_lrc.to_string_lossy()).unwrap(),
        "[00:01.00]Hello world"
    );
}

#[test]
fn test_corrupted_metadata_handled_gracefully() {
    let music_dir = TempDirGuard::new("corrupt_meta");
    let corrupt_mp3 = music_dir.path().join("corrupt.mp3");
    fs::write(&corrupt_mp3, b"totally corrupted non-mp3 bytes 12345").unwrap();

    let state = AuthorizedLibraryState::default();
    state
        .authorize_directory(&music_dir.path().to_string_lossy())
        .unwrap();

    // Must not panic; corrupted file is skipped cleanly
    let tracks =
        scan_authorized_directory_blocking(&state, &music_dir.path().to_string_lossy()).unwrap();
    assert!(tracks.is_empty());
}

#[test]
fn test_sidecar_authorization_and_overwrite_protection() {
    let music_dir = TempDirGuard::new("sidecar");
    let outside_dir = TempDirGuard::new("sidecar_outside");

    let auth_song = music_dir.path().join("track.mp3");
    let unauth_song = outside_dir.path().join("other.mp3");
    fs::write(&auth_song, b"audio").unwrap();
    fs::write(&unauth_song, b"audio").unwrap();

    let state = AuthorizedLibraryState::default();
    state
        .authorize_directory(&music_dir.path().to_string_lossy())
        .unwrap();

    // Unauthorized sidecar write must fail
    assert!(state
        .save_authorized_sidecar(
            None,
            Some(&unauth_song.to_string_lossy()),
            "[00:01.00]Nope",
            false
        )
        .is_err());

    // First write succeeds
    state
        .save_authorized_sidecar(
            None,
            Some(&auth_song.to_string_lossy()),
            "[00:01.00]First",
            false,
        )
        .expect("initial sidecar write");

    // Second write with overwrite=false must fail with LYRICS_FILE_EXISTS and preserve original
    let err = state
        .save_authorized_sidecar(
            None,
            Some(&auth_song.to_string_lossy()),
            "[00:01.00]Second",
            false,
        )
        .unwrap_err();
    assert!(err.contains("LYRICS_FILE_EXISTS"));
    assert_eq!(
        fs::read_to_string(music_dir.path().join("track.lrc")).unwrap(),
        "[00:01.00]First"
    );

    // Write with overwrite=true replaces atomically
    state
        .save_authorized_sidecar(
            None,
            Some(&auth_song.to_string_lossy()),
            "[00:01.00]Second",
            true,
        )
        .expect("overwrite sidecar");
    assert_eq!(
        fs::read_to_string(music_dir.path().join("track.lrc")).unwrap(),
        "[00:01.00]Second"
    );
}

#[test]
fn test_csp_and_capability_configuration() {
    let conf_raw = include_str!("../tauri.conf.json");
    let conf: serde_json::Value = serde_json::from_str(conf_raw).expect("valid tauri.conf.json");
    let csp = conf["app"]["security"]["csp"]
        .as_str()
        .expect("production csp must be a string");
    assert!(!csp.contains("unsafe-eval"));
    assert!(!csp.contains("*"));
    assert!(csp.contains("https://lrclib.net"));
    assert!(csp.contains("img-src 'self' data: blob:"));

    let cap_raw = include_str!("../capabilities/default.json");
    let cap: serde_json::Value =
        serde_json::from_str(cap_raw).expect("valid capabilities/default.json");
    let perms = cap["permissions"].as_array().expect("permissions array");
    let perm_strs: Vec<&str> = perms.iter().filter_map(|v| v.as_str()).collect();
    assert!(perm_strs.contains(&"global-shortcut:allow-register"));
    assert!(perm_strs.contains(&"global-shortcut:allow-unregister-all"));
    assert!(!perm_strs.contains(&"dialog:allow-open"));
    assert!(!perm_strs.contains(&"dialog:allow-save"));
    assert!(!perm_strs.contains(&"opener:default"));
}

#[test]
fn test_revoked_directory_stays_revoked_after_restart() {
    let storage = TempDirGuard::new("revocation_storage");
    let music = TempDirGuard::new("revocation_music");
    let path = music.path().join("track.mp3");
    fs::write(&path, b"audio").unwrap();
    let registry = storage.path().join("authorized.json");
    let state = AuthorizedLibraryState::with_storage(registry.clone());
    let canonical = state
        .authorize_directory(&music.path().to_string_lossy())
        .unwrap();
    let (track_id, _) = state
        .resolve_authorized_track(None, Some(&path.to_string_lossy()))
        .unwrap();
    state
        .revoke_directory(&canonical.to_string_lossy())
        .unwrap();
    assert!(state
        .resolve_authorized_track(Some(&track_id), Some(&path.to_string_lossy()))
        .is_err());
    let reopened = AuthorizedLibraryState::with_storage(registry);
    assert!(reopened.authorized_directories().unwrap().is_empty());
    assert!(reopened
        .resolve_authorized_track(None, Some(&path.to_string_lossy()))
        .is_err());
}
