use crate::dsp::pipeline::DspSource;
use crate::dsp::replay_gain::{compute_replay_gain_linear, extract_replay_gain};
use crate::dsp::{AudioTechnicalInfo, DspSharedState};
use crate::error::AppError;
use crate::fs_security::AuthorizedLibraryState;
use crate::models::{AudioDeviceInfo, PlaybackStateSnapshot, PlaybackStatus};
use cpal::traits::{DeviceTrait, HostTrait};
use rodio::source::UniformSourceIterator;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const MAX_SEEK_SECONDS: f64 = 86_400.0; // 24 hours

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct ListeningSessionRecord {
    pub session_id: i64,
    pub track_id: String,
    pub started_at: i64,
    pub ended_at: i64,
    pub listened_ms: u64,
    pub duration_ms: Option<u64>,
    pub completed: bool,
    pub skipped: bool,
}

#[derive(Debug, Clone)]
pub struct QueuedGaplessTrack {
    pub session_id: u64,
    pub cancelled: Arc<AtomicBool>,
    pub track_id: String,
    pub path: PathBuf,
    pub duration: Option<f64>,
    pub finished_flag: Arc<AtomicBool>,
    pub source_sample_rate: u32,
    pub channels: u16,
}

pub struct AudioEngineInner {
    pub player: Option<Player>,
    pub _stream: Option<MixerDeviceSink>,
    pub dsp: Arc<DspSharedState>,
    pub session_id: u64,
    pub status: PlaybackStatus,
    pub current_track_id: Option<String>,
    pub current_path: Option<PathBuf>,
    pub seek_offset: f64,
    pub duration: Option<f64>,
    pub volume: f32,
    pub last_error: Option<String>,
    pub session_started_at: Option<i64>,
    pub active_play_started: Option<Instant>,
    pub accumulated_listened_ms: u64,
    pub last_persisted_listened_ms: u64,
    pub preferred_device_id: Option<String>,
    pub active_device_id: Option<String>,
    pub output_sample_rate: Option<u32>,
    pub active_track_finished_flag: Option<Arc<AtomicBool>>,
    pub queued_gapless: Option<QueuedGaplessTrack>,
    pub transition_revision: u64,
    pub pending_completed_session: Option<ListeningSessionRecord>,
}

impl AudioEngineInner {
    #[cfg(test)]
    pub fn new_without_device() -> Self {
        Self::new_without_device_with_dsp(Arc::new(DspSharedState::default()))
    }

    pub fn new_without_device_with_dsp(dsp: Arc<DspSharedState>) -> Self {
        Self {
            player: None,
            _stream: None,
            dsp,
            session_id: 0,
            status: PlaybackStatus::Idle,
            current_track_id: None,
            current_path: None,
            seek_offset: 0.0,
            duration: None,
            volume: 0.25,
            last_error: None,
            session_started_at: None,
            active_play_started: None,
            accumulated_listened_ms: 0,
            last_persisted_listened_ms: 0,
            preferred_device_id: None,
            active_device_id: None,
            output_sample_rate: None,
            active_track_finished_flag: None,
            queued_gapless: None,
            transition_revision: 0,
            pending_completed_session: None,
        }
    }

    pub fn accumulate_listen_time(&mut self) {
        if let Some(started) = self.active_play_started.take() {
            self.accumulated_listened_ms = self
                .accumulated_listened_ms
                .saturating_add(started.elapsed().as_millis() as u64);
        }
    }

    pub fn total_listened_ms(&self) -> u64 {
        let active = self
            .active_play_started
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        self.accumulated_listened_ms.saturating_add(active)
    }

    pub fn build_session_record(
        &self,
        completed: bool,
        skipped: bool,
    ) -> Option<ListeningSessionRecord> {
        let track_id = self.current_track_id.clone()?;
        if self.session_id == 0 {
            return None;
        }
        let started_at = self.session_started_at.unwrap_or_else(now_epoch_ms);
        let ended_at = now_epoch_ms();
        let listened_ms = self.total_listened_ms();
        let duration_ms = self.duration.map(|d| (d * 1000.0).round() as u64);
        Some(ListeningSessionRecord {
            session_id: self.session_id as i64,
            track_id,
            started_at,
            ended_at,
            listened_ms,
            duration_ms,
            completed,
            skipped,
        })
    }

    pub fn cancel_prepared_track(&mut self) {
        if let Some(queued) = self.queued_gapless.take() {
            queued.cancelled.store(true, Ordering::Release);
        }
    }

    /// Synchronizes engine state with Rodio's player queue and gapless track boundaries.
    pub fn sync_completion(&mut self) {
        if self.status == PlaybackStatus::Playing {
            let Some(player) = self.player.as_ref() else {
                return;
            };
            let current_finished = self
                .active_track_finished_flag
                .as_ref()
                .map(|f| f.load(Ordering::Acquire))
                .unwrap_or(false);
            let is_empty = player.empty();
            let player_pos = player.get_pos().as_secs_f64();

            if (current_finished || is_empty) && self.queued_gapless.is_some() {
                // Gapless transition: finalize Track A session and advance to Track B seamlessly
                self.accumulate_listen_time();
                if let Some(rec) = self.build_session_record(true, false) {
                    self.pending_completed_session = Some(rec);
                }
                if let Some(next) = self.queued_gapless.take() {
                    self.session_id = next.session_id;
                    self.current_track_id = Some(next.track_id);
                    self.current_path = Some(next.path.clone());
                    self.duration = next.duration;
                    self.active_track_finished_flag = Some(next.finished_flag);
                    // Rodio tracks position per appended source, not across the queue.
                    self.seek_offset = 0.0;
                    self.session_started_at = Some(now_epoch_ms());
                    self.active_play_started = Some(Instant::now());
                    self.accumulated_listened_ms = 0;
                    self.last_persisted_listened_ms = 0;
                    update_technical_info_for_path(
                        &self.dsp,
                        &next.path,
                        next.duration,
                        Some(next.source_sample_rate),
                        Some(next.channels as u8),
                        self.output_sample_rate,
                        self.active_device_id.clone(),
                    );
                }
                if is_empty {
                    // Edge case: queued track also finished immediately
                    self.status = PlaybackStatus::Finished;
                }
                return;
            }

            if is_empty {
                self.accumulate_listen_time();
                self.status = PlaybackStatus::Finished;
                if let Some(dur) = self.duration {
                    self.seek_offset = dur;
                } else {
                    self.seek_offset += player_pos;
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
        Self::with_dsp(Arc::new(DspSharedState::default()))
    }
}

impl AudioState {
    pub fn with_dsp(dsp: Arc<DspSharedState>) -> Self {
        let mut inner = AudioEngineInner::new_without_device_with_dsp(dsp);
        match DeviceSinkBuilder::open_default_sink() {
            Ok(stream) => {
                inner.output_sample_rate = Some(stream.config().sample_rate().get());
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

fn update_technical_info_for_path(
    dsp: &DspSharedState,
    path: &Path,
    duration_secs: Option<f64>,
    source_sample_rate: Option<u32>,
    channels: Option<u8>,
    output_sample_rate: Option<u32>,
    active_device: Option<String>,
) {
    use lofty::file::AudioFile;
    use lofty::probe::Probe;

    let file_size = std::fs::metadata(path).ok().map(|m| m.len());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_uppercase());
    let (bitrate, bit_depth, codec_sr, codec_ch, codec_dur) = Probe::open(path)
        .and_then(|p| p.read())
        .ok()
        .map(|tf| {
            let props = tf.properties();
            (
                props.audio_bitrate(),
                props.bit_depth(),
                props.sample_rate(),
                props.channels(),
                Some(props.duration().as_secs_f64()),
            )
        })
        .unwrap_or((None, None, None, None, None));

    let rg_meta = extract_replay_gain(path);
    let (cfg, _) = dsp.snapshot_config();
    let applied_rg_db = match cfg.replay_gain_mode {
        crate::dsp::replay_gain::ReplayGainMode::Disabled => None,
        crate::dsp::replay_gain::ReplayGainMode::Track => {
            rg_meta.track_gain_db.or(rg_meta.album_gain_db)
        }
        crate::dsp::replay_gain::ReplayGainMode::Album => {
            rg_meta.album_gain_db.or(rg_meta.track_gain_db)
        }
    };

    if let Ok(mut info) = dsp.technical_info.lock() {
        *info = AudioTechnicalInfo {
            format: ext.clone(),
            codec: ext,
            bitrate_kbps: bitrate,
            source_sample_rate: source_sample_rate.or(codec_sr),
            output_sample_rate,
            bit_depth,
            channels: channels.or(codec_ch),
            file_size,
            duration_secs: duration_secs.or(codec_dur),
            active_device: active_device.or_else(|| Some("System Default".to_string())),
            eq_enabled: cfg.eq.enabled,
            replay_gain_mode: cfg.replay_gain_mode,
            applied_replay_gain_db: applied_rg_db,
            gapless_enabled: cfg.gapless_enabled,
            crossfade_secs: cfg.crossfade_secs,
        };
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

    inner.cancel_prepared_track();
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

    let rg_meta = extract_replay_gain(&path);
    let finished_flag = Arc::new(AtomicBool::new(false));
    let dsp_source = DspSource::new(
        source,
        Arc::clone(&inner.dsp),
        rg_meta,
        Some(Arc::clone(&finished_flag)),
    );

    player.stop();
    inner.queued_gapless = None;
    inner.active_track_finished_flag = Some(finished_flag);
    player.append(dsp_source);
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
    session_id: u64,
    state: &AudioState,
    library: &AuthorizedLibraryState,
) -> Result<(PlaybackStateSnapshot, Option<ListeningSessionRecord>), AppError> {
    let (resolved_id, canonical_path) = library
        .resolve_authorized_track(track_id.as_deref(), path.as_deref())
        .map_err(AppError::unauthorized_path)?;

    let source = match open_and_decode_audio(&canonical_path) {
        Ok(src) => src,
        Err(err) => {
            if let Ok(mut inner) = state.inner.lock() {
                inner.accumulate_listen_time();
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
    let source_sr = source.sample_rate().get();
    let source_ch = source.channels().get() as u8;
    let rg_meta = extract_replay_gain(&canonical_path);

    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;

    inner.sync_completion();
    if session_id <= inner.session_id {
        return Err(AppError::validation("Playback request was superseded."));
    }
    let prev_session = inner.pending_completed_session.take().or_else(|| {
        if inner.session_id > 0 {
            inner.accumulate_listen_time();
            let finished = inner.status == PlaybackStatus::Finished;
            inner.build_session_record(finished, !finished)
        } else {
            None
        }
    });

    let finished_flag = Arc::new(AtomicBool::new(false));
    let dsp_source = DspSource::new(
        source,
        Arc::clone(&inner.dsp),
        rg_meta,
        Some(Arc::clone(&finished_flag)),
    );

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
    player.append(dsp_source);
    player.play();

    inner.queued_gapless = None;
    inner.active_track_finished_flag = Some(finished_flag);
    inner.session_id = session_id;
    inner.transition_revision = 0;
    inner.status = PlaybackStatus::Playing;
    inner.current_track_id = Some(resolved_id);
    inner.current_path = Some(canonical_path.clone());
    inner.seek_offset = 0.0;
    inner.duration = decoded_duration;
    inner.last_error = None;
    inner.session_started_at = Some(now_epoch_ms());
    inner.active_play_started = Some(Instant::now());
    inner.accumulated_listened_ms = 0;
    inner.last_persisted_listened_ms = 0;

    update_technical_info_for_path(
        &inner.dsp,
        &canonical_path,
        decoded_duration,
        Some(source_sr),
        Some(source_ch),
        inner.output_sample_rate,
        inner.active_device_id.clone(),
    );

    Ok((inner.snapshot(), prev_session))
}

/// Queues the next track on the active Rodio Player for gapless playback without stopping the device.
pub fn queue_next_gapless(
    track_id: Option<String>,
    path: Option<String>,
    expected_session: u64,
    revision: u64,
    session_id: u64,
    state: &AudioState,
    library: &AuthorizedLibraryState,
) -> Result<bool, AppError> {
    let (resolved_id, canonical_path) = library
        .resolve_authorized_track(track_id.as_deref(), path.as_deref())
        .map_err(AppError::unauthorized_path)?;

    let source = open_and_decode_audio(&canonical_path).map_err(AppError::decode)?;
    let decoded_duration = source
        .total_duration()
        .map(|d| d.as_secs_f64())
        .filter(|d| d.is_finite() && *d > 0.0);
    let source_sr = source.sample_rate().get();
    let source_ch = source.channels().get();
    let rg_meta = extract_replay_gain(&canonical_path);

    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();

    let config = inner.dsp.snapshot_config().0;
    if inner.status != PlaybackStatus::Playing
        || inner.session_id != expected_session
        || revision < inner.transition_revision
        || !config.gapless_enabled
        || config.crossfade_secs > 0.0
    {
        return Ok(false);
    }
    inner.transition_revision = revision;

    // Avoid duplicate queueing for the same track
    if let Some(ref existing) = inner.queued_gapless {
        if existing.track_id == resolved_id {
            return Ok(true);
        }
    }

    inner.cancel_prepared_track();
    let finished_flag = Arc::new(AtomicBool::new(false));
    let cancelled = Arc::new(AtomicBool::new(false));
    let dsp_source = DspSource::new(
        source,
        Arc::clone(&inner.dsp),
        rg_meta,
        Some(Arc::clone(&finished_flag)),
    )
    .with_cancellation(Arc::clone(&cancelled));

    let Some(player) = inner.player.as_ref() else {
        return Ok(false);
    };
    player.append(dsp_source);

    inner.queued_gapless = Some(QueuedGaplessTrack {
        session_id,
        cancelled,
        track_id: resolved_id,
        path: canonical_path,
        duration: decoded_duration,
        finished_flag,
        source_sample_rate: source_sr,
        channels: source_ch,
    });
    Ok(true)
}

pub fn cancel_gapless(
    state: &AudioState,
    expected_session: u64,
    revision: u64,
) -> Result<(), AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    if inner.session_id == expected_session && revision >= inner.transition_revision {
        inner.transition_revision = revision;
        inner.cancel_prepared_track();
    }
    Ok(())
}

/// Starts the incoming track with true overlapping crossfade mixing against the outgoing track.
#[allow(clippy::too_many_arguments)]
pub fn crossfade_to_track(
    track_id: Option<String>,
    path: Option<String>,
    crossfade_secs: f32,
    expected_session: u64,
    revision: u64,
    session_id: u64,
    state: &AudioState,
    library: &AuthorizedLibraryState,
) -> Result<(PlaybackStateSnapshot, Option<ListeningSessionRecord>), AppError> {
    if !crossfade_secs.is_finite()
        || crossfade_secs <= 0.0
        || crossfade_secs > crate::dsp::MAX_CROSSFADE_SECS
    {
        return Err(AppError::validation(
            "Crossfade duration must be greater than 0 and at most 10 seconds.",
        ));
    }
    let (resolved_id, canonical_path) = library
        .resolve_authorized_track(track_id.as_deref(), path.as_deref())
        .map_err(AppError::unauthorized_path)?;

    let incoming = open_and_decode_audio(&canonical_path).map_err(AppError::decode)?;
    let decoded_duration = incoming
        .total_duration()
        .map(|d| d.as_secs_f64())
        .filter(|d| d.is_finite() && *d > 0.0);
    let in_sr = incoming.sample_rate();
    let in_ch = incoming.channels();
    let rg_meta = extract_replay_gain(&canonical_path);

    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();

    let configured_crossfade = inner.dsp.snapshot_config().0.crossfade_secs;
    if inner.session_id != expected_session
        || revision < inner.transition_revision
        || inner.status != PlaybackStatus::Playing
        || configured_crossfade <= 0.0
    {
        return Err(AppError::validation(
            "Playback transition is no longer current.",
        ));
    }
    inner.cancel_prepared_track();
    let prev_pos = inner.current_position();
    let crossfade_secs = crossfade_secs
        .min(configured_crossfade)
        .min(
            inner
                .duration
                .map(|duration| (duration - prev_pos).max(0.0) as f32)
                .unwrap_or(crossfade_secs),
        )
        .min(
            decoded_duration
                .map(|duration| duration as f32)
                .unwrap_or(crossfade_secs),
        );
    if crossfade_secs <= 0.0 {
        return Err(AppError::validation("Track has already finished."));
    }
    let prev_path = inner.current_path.clone();
    let prev_session = if inner.session_id > 0 && inner.status != PlaybackStatus::Finished {
        inner.accumulate_listen_time();
        // Natural crossfade transition counts as completed (not skipped)
        inner.build_session_record(true, false)
    } else {
        inner.pending_completed_session.take()
    };

    // Prepare outgoing source seeked to `prev_pos` and adapted to incoming format
    let outgoing_box: Option<Box<dyn Source<Item = f32> + Send>> =
        if let Some(ref out_p) = prev_path {
            if let Ok(mut out_dec) = open_and_decode_audio(out_p) {
                let seek_ok = if prev_pos > 0.0 {
                    validate_seek_position(prev_pos)
                        .ok()
                        .and_then(|d| out_dec.try_seek(d).ok())
                        .is_some()
                } else {
                    true
                };
                if seek_ok {
                    let out_rg = compute_replay_gain_linear(
                        inner.dsp.snapshot_config().0.replay_gain_mode,
                        &extract_replay_gain(out_p),
                    );
                    let uniform = UniformSourceIterator::new(out_dec.amplify(out_rg), in_ch, in_sr);
                    Some(Box::new(uniform))
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

    let finished_flag = Arc::new(AtomicBool::new(false));
    let mut dsp_source = DspSource::new(
        incoming,
        Arc::clone(&inner.dsp),
        rg_meta,
        Some(Arc::clone(&finished_flag)),
    );
    if let Some(out_box) = outgoing_box {
        dsp_source = dsp_source.with_crossfade(out_box, crossfade_secs);
    }

    let player = inner
        .player
        .as_ref()
        .ok_or_else(|| AppError::audio_device("No audio output device is available."))?;

    player.stop();
    player.append(dsp_source);
    player.play();

    inner.queued_gapless = None;
    inner.active_track_finished_flag = Some(finished_flag);
    inner.session_id = session_id;
    inner.transition_revision = 0;
    inner.status = PlaybackStatus::Playing;
    inner.current_track_id = Some(resolved_id);
    inner.current_path = Some(canonical_path.clone());
    inner.seek_offset = 0.0;
    inner.duration = decoded_duration;
    inner.last_error = None;
    inner.session_started_at = Some(now_epoch_ms());
    inner.active_play_started = Some(Instant::now());
    inner.accumulated_listened_ms = 0;
    inner.last_persisted_listened_ms = 0;

    update_technical_info_for_path(
        &inner.dsp,
        &canonical_path,
        decoded_duration,
        Some(in_sr.get()),
        Some(in_ch.get() as u8),
        inner.output_sample_rate,
        inner.active_device_id.clone(),
    );

    Ok((inner.snapshot(), prev_session))
}

pub fn pause_audio(
    state: &AudioState,
) -> Result<(PlaybackStateSnapshot, Option<ListeningSessionRecord>), AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    inner.accumulate_listen_time();
    let player = inner
        .player
        .as_ref()
        .ok_or_else(|| AppError::audio_device("No audio output device is available."))?;
    player.pause();
    if inner.status == PlaybackStatus::Playing {
        inner.status = PlaybackStatus::Paused;
    }
    let session = inner.build_session_record(inner.status == PlaybackStatus::Finished, false);
    if let Some(ref s) = session {
        inner.last_persisted_listened_ms = s.listened_ms;
    }
    Ok((inner.snapshot(), session))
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
    inner.active_play_started = Some(Instant::now());
    inner.last_error = None;
    Ok(inner.snapshot())
}

pub fn stop_audio(
    state: &AudioState,
) -> Result<(PlaybackStateSnapshot, Option<ListeningSessionRecord>), AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    inner.accumulate_listen_time();
    let session = inner.build_session_record(inner.status == PlaybackStatus::Finished, false);
    if let Some(player) = inner.player.as_ref() {
        player.stop();
    }
    inner.queued_gapless = None;
    inner.active_track_finished_flag = None;
    inner.status = PlaybackStatus::Stopped;
    inner.seek_offset = 0.0;
    inner.last_error = None;
    inner.active_play_started = None;
    Ok((inner.snapshot(), session))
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

pub fn get_playback_state(
    state: &AudioState,
) -> Result<(PlaybackStateSnapshot, Option<ListeningSessionRecord>), AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    let snap = inner.snapshot();
    if let Some(completed_prev) = inner.pending_completed_session.take() {
        return Ok((snap, Some(completed_prev)));
    }
    let total_ms = inner.total_listened_ms();
    let should_checkpoint = snap.status == PlaybackStatus::Finished
        || total_ms.saturating_sub(inner.last_persisted_listened_ms) >= 10_000;
    let session = if should_checkpoint {
        let rec = inner.build_session_record(snap.status == PlaybackStatus::Finished, false);
        if rec.is_some() {
            inner.last_persisted_listened_ms = total_ms;
        }
        rec
    } else {
        None
    };
    Ok((snap, session))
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

            let rg_meta = extract_replay_gain(&path);
            let finished_flag = Arc::new(AtomicBool::new(false));
            let dsp_source = DspSource::new(
                source,
                Arc::clone(&inner.dsp),
                rg_meta,
                Some(Arc::clone(&finished_flag)),
            );

            if let Some(player) = inner.player.as_ref() {
                inner.queued_gapless = None;
                inner.active_track_finished_flag = Some(finished_flag);
                player.append(dsp_source);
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

pub fn list_output_devices(active_id: Option<&str>) -> Result<Vec<AudioDeviceInfo>, AppError> {
    let host = cpal::default_host();
    let default_name = host
        .default_output_device()
        .and_then(|d| d.description().ok())
        .map(|desc| desc.name().to_string());

    let devices = host
        .output_devices()
        .map_err(|e| AppError::audio_device(format!("Could not enumerate audio devices: {e}")))?;

    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut result = Vec::new();

    for device in devices {
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "Unknown Audio Device".to_string());
        let entry = counts.entry(name.clone()).or_insert(0);
        *entry += 1;
        let id = if *entry == 1 {
            name.clone()
        } else {
            format!("{name} ({})", *entry)
        };
        let is_default = default_name.as_deref() == Some(name.as_str()) && *entry == 1;
        let is_active = match active_id {
            Some(aid) if aid != "default" => aid == id,
            _ => is_default,
        };
        result.push(AudioDeviceInfo {
            id,
            name,
            is_default,
            is_active,
        });
    }

    Ok(result)
}

fn find_cpal_device_by_id(target_id: &str) -> Option<cpal::Device> {
    let host = cpal::default_host();
    let devices = host.output_devices().ok()?;
    let mut counts: HashMap<String, usize> = HashMap::new();
    for device in devices {
        let name = device
            .description()
            .map(|d| d.name().to_string())
            .unwrap_or_else(|_| "Unknown Audio Device".to_string());
        let entry = counts.entry(name.clone()).or_insert(0);
        *entry += 1;
        let id = if *entry == 1 {
            name.clone()
        } else {
            format!("{name} ({})", *entry)
        };
        if id == target_id {
            return Some(device);
        }
    }
    None
}

pub fn list_audio_devices(state: &AudioState) -> Result<Vec<AudioDeviceInfo>, AppError> {
    let inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    list_output_devices(inner.active_device_id.as_deref())
}

pub fn select_audio_device(
    state: &AudioState,
    device_id: Option<String>,
) -> Result<PlaybackStateSnapshot, AppError> {
    let mut inner = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?;
    inner.sync_completion();
    inner.accumulate_listen_time();

    let prev_status = inner.status;
    let prev_path = inner.current_path.clone();
    let prev_pos = inner.current_position();

    let normalized_id = device_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "default");

    let new_stream = if let Some(ref target_id) = normalized_id {
        if let Some(dev) = find_cpal_device_by_id(target_id) {
            DeviceSinkBuilder::from_device(dev)
                .map_err(|e| {
                    AppError::audio_device(format!(
                        "Could not prepare audio device '{target_id}': {e}"
                    ))
                })?
                .open_stream()
                .map_err(|e| {
                    AppError::audio_device(format!(
                        "Could not open audio device '{target_id}': {e}"
                    ))
                })?
        } else {
            // Selected device disconnected/unavailable: recover gracefully to system default
            DeviceSinkBuilder::open_default_sink().map_err(|e| {
                AppError::audio_device(format!(
                    "Selected device unavailable and default fallback failed: {e}"
                ))
            })?
        }
    } else {
        DeviceSinkBuilder::open_default_sink().map_err(|e| {
            AppError::audio_device(format!("Could not open default audio output device: {e}"))
        })?
    };

    inner.preferred_device_id = normalized_id.clone();
    inner.active_device_id = normalized_id.clone();
    inner.output_sample_rate = Some(new_stream.config().sample_rate().get());

    if let Ok(mut info) = inner.dsp.technical_info.lock() {
        info.output_sample_rate = inner.output_sample_rate;
        info.active_device = normalized_id.or_else(|| Some("System Default".to_string()));
    }

    let new_player = Player::connect_new(new_stream.mixer());
    inner._stream = Some(new_stream);

    let snap = restore_playback_on_player(&mut inner, new_player, prev_status, prev_path, prev_pos)
        .map_err(AppError::audio_device)?;
    if inner.status == PlaybackStatus::Playing {
        inner.active_play_started = Some(Instant::now());
    }
    Ok(snap)
}

pub fn refresh_audio_device(state: &AudioState) -> Result<PlaybackStateSnapshot, AppError> {
    let preferred = state
        .inner
        .lock()
        .map_err(|_| AppError::lock("Audio player state lock error."))?
        .preferred_device_id
        .clone();
    select_audio_device(state, preferred)
}
