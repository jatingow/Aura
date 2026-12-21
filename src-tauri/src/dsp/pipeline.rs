use crate::dsp::equalizer::{soft_limit, GraphicEqualizer};
use crate::dsp::DspSharedState;
use rodio::source::SeekError;
use rodio::{ChannelCount, SampleRate, Source};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Wraps an audio `Source<Item = f32>` with ReplayGain, 10-band EQ, headroom limiting,
/// and non-blocking sample tapping for FFT/level visualization.
pub struct DspSource<S>
where
    S: Source<Item = f32>,
{
    inner: S,
    shared: Arc<DspSharedState>,
    eq: GraphicEqualizer,
    last_config_version: u64,
    replay_gain_linear: f32,
    current_rg_linear: f32,
    track_rg_meta: crate::dsp::replay_gain::ReplayGainMetadata,
    channels: usize,
    sample_rate: u32,
    channel_cursor: usize,
    left_sample: f32,
    visualizer_enabled: bool,
    finished_flag: Option<Arc<AtomicBool>>,
    cancelled: Option<Arc<AtomicBool>>,
    /// Optional secondary source for true crossfade mixing
    crossfade_outgoing: Option<Box<dyn Source<Item = f32> + Send>>,
    crossfade_total_samples: usize,
    crossfade_elapsed_samples: usize,
}

impl<S> DspSource<S>
where
    S: Source<Item = f32>,
{
    pub fn new(
        inner: S,
        shared: Arc<DspSharedState>,
        rg_meta: crate::dsp::replay_gain::ReplayGainMetadata,
        finished_flag: Option<Arc<AtomicBool>>,
    ) -> Self {
        let sr = inner.sample_rate().get();
        let ch = inner.channels().get() as usize;
        let (cfg, ver) = shared.snapshot_config();
        let rg =
            crate::dsp::replay_gain::compute_replay_gain_linear(cfg.replay_gain_mode, &rg_meta);
        let eq = GraphicEqualizer::new(sr, ch, &cfg.eq);
        Self {
            inner,
            shared,
            eq,
            last_config_version: ver,
            replay_gain_linear: rg,
            current_rg_linear: rg,
            track_rg_meta: rg_meta,
            channels: ch.max(1),
            sample_rate: sr,
            channel_cursor: 0,
            left_sample: 0.0,
            visualizer_enabled: cfg.visualizer_active,
            finished_flag,
            cancelled: None,
            crossfade_outgoing: None,
            crossfade_total_samples: 0,
            crossfade_elapsed_samples: 0,
        }
    }

    pub fn with_cancellation(mut self, flag: Arc<AtomicBool>) -> Self {
        self.cancelled = Some(flag);
        self
    }

    pub fn with_crossfade(
        mut self,
        outgoing: Box<dyn Source<Item = f32> + Send>,
        duration_secs: f32,
    ) -> Self {
        let total_frames = ((duration_secs.clamp(0.5, 12.0)) * self.sample_rate as f32) as usize;
        self.crossfade_total_samples = total_frames.saturating_mul(self.channels);
        self.crossfade_elapsed_samples = 0;
        self.crossfade_outgoing = Some(outgoing);
        self
    }

    #[inline]
    fn maybe_refresh_config(&mut self) {
        let ver = self.shared.config_version.load(Ordering::Relaxed);
        if ver != self.last_config_version {
            if let Ok(cfg) = self.shared.config.try_lock() {
                self.last_config_version = ver;
                self.eq.apply_config(&cfg.eq);
                self.replay_gain_linear = crate::dsp::replay_gain::compute_replay_gain_linear(
                    cfg.replay_gain_mode,
                    &self.track_rg_meta,
                );
                self.visualizer_enabled = cfg.visualizer_active;
            }
        }
    }
}

impl<S> Iterator for DspSource<S>
where
    S: Source<Item = f32>,
{
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self
            .cancelled
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return None;
        }
        let incoming_raw = match self.inner.next() {
            Some(s) => s,
            None => {
                if let Some(ref flag) = self.finished_flag {
                    flag.store(true, Ordering::Release);
                }
                return None;
            }
        };

        if self.channel_cursor == 0 {
            self.maybe_refresh_config();
            let sr = self.inner.sample_rate().get();
            let ch = self.inner.channels().get() as usize;
            if sr != self.sample_rate || ch != self.channels {
                self.sample_rate = sr;
                self.channels = ch.max(1);
                self.eq.update_format(sr, self.channels);
            }
            // Smooth ReplayGain transitions (~10ms)
            self.current_rg_linear += (self.replay_gain_linear - self.current_rg_linear) * 0.003;
        }

        let incoming_rg = incoming_raw * self.current_rg_linear;

        // Mix outgoing track if inside an active true crossfade
        let combined = if let Some(ref mut out_src) = self.crossfade_outgoing {
            if self.crossfade_elapsed_samples < self.crossfade_total_samples {
                let t = (self.crossfade_elapsed_samples as f32
                    / self.crossfade_total_samples.max(1) as f32)
                    .clamp(0.0, 1.0);
                self.crossfade_elapsed_samples += 1;
                // Equal-power cosine/sine crossfade curve
                let angle = t * std::f32::consts::FRAC_PI_2;
                let in_gain = angle.sin();
                let out_gain = angle.cos();
                if let Some(out_sample) = out_src.next() {
                    soft_limit(incoming_rg * in_gain + out_sample * out_gain)
                } else {
                    self.crossfade_outgoing = None;
                    incoming_rg * in_gain
                }
            } else {
                self.crossfade_outgoing = None;
                incoming_rg
            }
        } else {
            incoming_rg
        };

        let processed = self.eq.process_sample(combined, self.channel_cursor);

        // Non-blocking tap into analysis ring buffer when visualizer is active
        if self.visualizer_enabled {
            if self.channels == 1 {
                if let Ok(mut ring) = self.shared.analysis_ring.try_lock() {
                    ring.push_frame(processed, processed, self.sample_rate, 1);
                }
            } else if self.channel_cursor == 0 {
                self.left_sample = processed;
            } else if self.channel_cursor == 1 {
                if let Ok(mut ring) = self.shared.analysis_ring.try_lock() {
                    ring.push_frame(
                        self.left_sample,
                        processed,
                        self.sample_rate,
                        self.channels as u16,
                    );
                }
            }
        }

        self.channel_cursor += 1;
        if self.channel_cursor >= self.channels {
            self.channel_cursor = 0;
        }

        Some(processed)
    }
}

impl<S> Source for DspSource<S>
where
    S: Source<Item = f32>,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        // Cancel any active crossfade on seek so the user hears the exact target position
        self.crossfade_outgoing = None;
        self.channel_cursor = 0;
        self.inner.try_seek(pos)
    }
}
