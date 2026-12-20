use crate::error::AppError;
use crate::fs_security::AuthorizedLibraryState;
use crate::models::{PlaybackStateSnapshot, PlaybackStatus};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub const MAX_SEEK_SECONDS: f64 = 86_400.0; // 24 hours

pub struct AudioEngineInner {
    pub player: Option<Player>,
    pub _stream: Option<MixerDeviceSink>,
    pub session_id: u64,
    pub status: PlaybackStatus,
    pub current_track_id: Option<String>,
    pub current_path: Option<PathBuf>,
    pub seek_offset: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub last_error: Option<String>,
}

impl AudioEngineInner {
    pub fn new_without_device() -> Self {
        Self {
            player: None,
            _stream: None,
            session_id: 0,
            status: PlaybackStatus::Idle,
            current_track_id: None,
            current_path: None,
            seek_offset: 0.0,
            duration: None,
            volume: 0.25,
            last_error: None,
        }
    }

    /// Synchronizes engine state with Rodio's player queue.
    /// If the engine was Playing and Rodio's queue is now empty, the track finished naturally.
    pub fn sync_completion(&mut self) {
        if self.status == PlaybackStatus::Playing {
            if let Some(player) = self.player.as_ref() {
                if player.empty() {
                    self.status = PlaybackStatus::Finished;
                    if let Some(dur) = self.duration {
                        self.seek_offset = dur;
                    } else {
                        self.seek_offset += player.get_pos().as_secs_f64();
                    }
                }
            }
        }
    }

    pub fn current_position(&self) -> f64 {
        match self.status {
            PlaybackStatus::Idle | PlaybackStatus::Stopped => 0.0,
            PlaybackStatus::Finished => self.duration.unwrap_or(self.seek_offset),
            PlaybackStatus::Playing | PlaybackStatus::Paused => {
                let player_pos = self
                    .player
                    .as_ref()
                    .map(|p| p.get_pos().as_secs_f64())
                    .unwrap_or(0.0);
                let pos = self.seek_offset + player_pos;
                if let Some(dur) = self.duration {
                    pos.min(dur.max(0.0))
                } else {
                    pos.max(0.0)
                }
            }
            PlaybackStatus::Loading | PlaybackStatus::Error => self.seek_offset.max(0.0),
        }
    }

    pub fn snapshot(&mut self) -> PlaybackStateSnapshot {
        self.sync_completion();
        PlaybackStateSnapshot {
            session_id: self.session_id,
            status: self.status,
            position: self.current_position(),
            duration: self.duration,
            volume: self.volume,
            track_id: self.current_track_id.clone(),
            error: self.last_error.clone(),
        }
    }
}

pub struct AudioState {
    pub inner: Mutex<AudioEngineInner>,
}

impl Default for AudioState {
    fn default() -> Self {
        let mut inner = AudioEngineInner::new_without_device();
        match DeviceSinkBuilder::open_default_sink() {
            Ok(stream) => {
                let player = Player::connect_new(stream.mixer());
                player.set_volume(inner.volume);
                inner.player = Some(player);
                inner._stream = Some(stream);
            }
            Err(error) => {
                eprintln!("No default audio device available: {error}");
                inner.last_error = Some(format!("No audio output device is available: {error}"));
            }
        }
        Self {
            inner: Mutex::new(inner),
        }
    }
}

pub fn validate_seek_position(position: f64) -> Result<Duration, String> {
    if !position.is_finite() || position < 0.0 || position > MAX_SEEK_SECONDS {
        return Err("Seek position must be a finite value within valid track bounds.".to_string());
    }
    Duration::try_from_secs_f64(position)
        .map_err(|_| "Seek position could not be converted to a valid duration.".to_string())
}

pub fn validate_seek_offset(offset: f64) -> Result<f64, String> {
    if !offset.is_finite() || offset.abs() > MAX_SEEK_SECONDS {
        return Err("Seek offset must be a finite value within valid bounds.".to_string());
    }
    Ok(offset)
}

pub fn validate_volume(volume: f32) -> Result<f32, String> {
    if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
        return Err("Volume must be a finite value between 0.0 and 1.0.".to_string());
    }
    Ok(volume)
}

fn open_and_decode_audio(path: &Path) -> Result<Decoder<BufReader<File>>, String> {
    let file =
        File::open(path).map_err(|_| "Could not open the authorized audio file.".to_string())?;
    let len = file.metadata().ok().map(|m| m.len());
    let reader = BufReader::new(file);
    let mut builder = Decoder::builder().with_data(reader).with_seekable(true);
    if let Some(l) = len {
        builder = builder.with_byte_len(l);
    }
    builder.build().or_else(|_| {
        let f2 = File::open(path)
            .map_err(|_| "Could not open the authorized audio file.".to_string())?;
        Decoder::try_from(BufReader::new(f2))
            .map_err(|_| "Could not decode the audio file.".to_string())
    })
}

pub fn seek_in_engine(
    inner: &mut AudioEngineInner,
    position: f64,
) -> Result<PlaybackStateSnapshot, String> {
    let clamped = if let Some(dur) = inner.duration {
        if dur > 0.0 && position.is_finite() && position >= 0.0 {
            position.min(dur)
        } else {
            position
        }
    } else {
        position
    };
    let target_dur = validate_seek_position(clamped)?;

    let was_paused = inner.status == PlaybackStatus::Paused;
    let player = inner
        .player
        .as_ref()
        .ok_or_else(|| "No audio output device is available.".to_string())?;

    if inner.current_path.is_none() {
        return Err("No active track to seek.".to_string());
    }

    // 1. Attempt native Player try_seek first
    if player.try_seek(target_dur).is_ok() {
        inner.seek_offset = 0.0;
        inner.status = if was_paused {
            PlaybackStatus::Paused
        } else {
            PlaybackStatus::Playing
        };
        inner.last_error = None;
        return Ok(inner.snapshot());
    }

    // 2. Fallback: Reload the file and seek BEFORE replacing the active player source
    let path = inner
        .current_path
        .clone()
        .ok_or_else(|| "No active track to seek.".to_string())?;
    let mut source = open_and_decode_audio(&path)?;

    if let Err(err) = source.try_seek(target_dur) {
        // Preserve previous playback state when decoder seeking fails
        return Err(format!(
            "Decoder does not support seeking to this position: {err:?}"
        ));
    }

    player.stop();
    player.append(source);
    if was_paused {
        player.pause();
        inner.status = PlaybackStatus::Paused;
    } else {
        player.play();
        inner.status = PlaybackStatus::Playing;
    }
    inner.seek_offset = clamped;
    inner.last_error = None;
    Ok(inner.snapshot())
}

pub fn play_audio(
    track_id: Option<String>,
    path: Option<String>,
    state: &AudioState,
    library: &AuthorizedLibraryState,
) -> Result<PlaybackStateSnapshot, AppError> {
    let (resolved_id, canonical_path) = library
        .resolve_authorized_track(track_id.as_deref(), path.as_deref())
        .map_err(AppError::unauthorized_path)?;

    let source = match open_and_decode_audio(&canonical_path) {
        Ok(src) => src,
        Err(err) => {
            if let Ok(mut inner) = state.inner.lock() {
                inner.status = PlaybackStatus::Error;
                inner.last_error = Some(err.clone());
            }
            return Err(AppError::decode(err));
        }
    };

    let decoded_duration = source
        .total_duration()
        .map(|d| d.as_secs_f64())
        .filter(|d| d.is_finite() && *d > 0.0);

    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;

    let player = match inner.player.as_ref() {
        Some(p) => p,
        None => {
            inner.status = PlaybackStatus::Error;
            inner.last_error = Some("No audio output device is available.".to_string());
            return Err(AppError::audio_device(
                "No audio output device is available.",
            ));
        }
    };

    player.stop();
    player.append(source);
    player.play();

    inner.session_id = inner.session_id.saturating_add(1);
    inner.status = PlaybackStatus::Playing;
    inner.current_track_id = Some(resolved_id);
    inner.current_path = Some(canonical_path);
    inner.seek_offset = 0.0;
    inner.duration = decoded_duration;
    inner.last_error = None;

    Ok(inner.snapshot())
}

pub fn pause_audio(state: &AudioState) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    let player = inner
        .player
        .as_ref()
        .ok_or_else(|| AppError::audio_device("No audio output device is available."))?;
    player.pause();
    if inner.status == PlaybackStatus::Playing {
        inner.status = PlaybackStatus::Paused;
    }
    Ok(inner.snapshot())
}

pub fn resume_audio(state: &AudioState) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    let player = inner
        .player
        .as_ref()
        .ok_or_else(|| AppError::audio_device("No audio output device is available."))?;
    if player.empty() {
        return Err(AppError::validation("No active audio track to resume."));
    }
    player.play();
    inner.status = PlaybackStatus::Playing;
    inner.last_error = None;
    Ok(inner.snapshot())
}

pub fn stop_audio(state: &AudioState) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    if let Some(player) = inner.player.as_ref() {
        player.stop();
    }
    inner.status = PlaybackStatus::Stopped;
    inner.seek_offset = 0.0;
    inner.last_error = None;
    Ok(inner.snapshot())
}

pub fn seek_by(state: &AudioState, offset: f64) -> Result<PlaybackStateSnapshot, AppError> {
    let valid_offset = validate_seek_offset(offset).map_err(AppError::validation)?;
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    let current_pos = inner.current_position();
    let target_pos = (current_pos + valid_offset).clamp(0.0, MAX_SEEK_SECONDS);
    seek_in_engine(&mut inner, target_pos).map_err(AppError::seek)
}

pub fn get_playback_position(state: &AudioState) -> Result<f64, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    Ok(inner.current_position())
}

pub fn get_playback_state(state: &AudioState) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    Ok(inner.snapshot())
}

pub fn seek_to(state: &AudioState, position: f64) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    seek_in_engine(&mut inner, position).map_err(AppError::seek)
}

pub fn set_volume(state: &AudioState, volume: f32) -> Result<(), AppError> {
    let valid_volume = validate_volume(volume).map_err(AppError::validation)?;
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.volume = valid_volume;
    if let Some(player) = inner.player.as_ref() {
        player.set_volume(valid_volume);
    }
    Ok(())
}

pub fn restore_playback_on_player(
    inner: &mut AudioEngineInner,
    new_player: Player,
    prev_status: PlaybackStatus,
    prev_path: Option<PathBuf>,
    prev_pos: f64,
) -> Result<PlaybackStateSnapshot, String> {
    new_player.set_volume(inner.volume);

    if let Some(old_player) = inner.player.as_ref() {
        old_player.stop();
    }

    inner.player = Some(new_player);

    if matches!(
        prev_status,
        PlaybackStatus::Playing | PlaybackStatus::Paused
    ) {
        if let Some(path) = prev_path {
            let mut source = match open_and_decode_audio(&path) {
                Ok(src) => src,
                Err(err) => {
                    inner.status = PlaybackStatus::Error;
                    inner.last_error = Some(err.clone());
                    return Err(err);
                }
            };

            let seek_pos = if prev_pos > 0.0 {
                if let Ok(dur) = validate_seek_position(prev_pos) {
                    if source.try_seek(dur).is_ok() {
                        prev_pos
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            } else {
                0.0
            };

            if let Some(player) = inner.player.as_ref() {
                player.append(source);
                if prev_status == PlaybackStatus::Paused {
                    player.pause();
                    inner.status = PlaybackStatus::Paused;
                } else {
                    player.play();
                    inner.status = PlaybackStatus::Playing;
                }
            }
            inner.seek_offset = seek_pos;
            inner.last_error = None;
        }
    }

    Ok(inner.snapshot())
}

pub fn refresh_audio_device(state: &AudioState) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();

    let prev_status = inner.status;
    let prev_path = inner.current_path.clone();
    let prev_pos = inner.current_position();

    let new_stream = match DeviceSinkBuilder::open_default_sink() {
        Ok(stream) => stream,
        Err(error) => {
            if let Some(old_player) = inner.player.as_ref() {
                old_player.stop();
            }
            inner.player = None;
            inner._stream = None;
            inner.status = PlaybackStatus::Error;
            let msg = format!("Could not open the audio output device: {error}");
            inner.last_error = Some(msg.clone());
            return Err(AppError::audio_device(msg));
        }
    };

    let new_player = Player::connect_new(new_stream.mixer());
    inner._stream = Some(new_stream);

    restore_playback_on_player(&mut inner, new_player, prev_status, prev_path, prev_pos)
        .map_err(AppError::audio_device)
}
