pub mod analyzer;
pub mod equalizer;
pub mod pipeline;
pub mod replay_gain;

use analyzer::{AnalysisRingBuffer, SpectrumAnalyzer, VisualizationFrame, WaveformCache};
use equalizer::{EqConfig, EqPreset};
use replay_gain::ReplayGainMode;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DspConfig {
    pub eq: EqConfig,
    pub replay_gain_mode: ReplayGainMode,
    pub gapless_enabled: bool,
    pub crossfade_secs: f32,
    pub visualizer_active: bool,
    pub visualizer_smoothing: f32,
    pub visualizer_sensitivity: f32,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            eq: EqConfig::default(),
            replay_gain_mode: ReplayGainMode::Disabled,
            gapless_enabled: true,
            crossfade_secs: 0.0,
            visualizer_active: false,
            visualizer_smoothing: 0.65,
            visualizer_sensitivity: 1.0,
        }
    }
}

pub const MAX_CROSSFADE_SECS: f32 = 10.0;

impl DspConfig {
    pub fn clamp(&mut self) {
        self.eq.clamp();
        self.crossfade_secs = if self.crossfade_secs.is_finite() {
            self.crossfade_secs.clamp(0.0, MAX_CROSSFADE_SECS)
        } else {
            0.0
        };
        if self.crossfade_secs > 0.0 {
            // Gapless and overlapping crossfade are mutually exclusive modes.
            self.gapless_enabled = false;
        }
        self.visualizer_smoothing = if self.visualizer_smoothing.is_finite() {
            self.visualizer_smoothing.clamp(0.0, 0.95)
        } else {
            0.65
        };
        self.visualizer_sensitivity = if self.visualizer_sensitivity.is_finite() {
            self.visualizer_sensitivity.clamp(0.25, 3.0)
        } else {
            1.0
        };
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AudioTechnicalInfo {
    pub format: Option<String>,
    pub codec: Option<String>,
    pub bitrate_kbps: Option<u32>,
    pub source_sample_rate: Option<u32>,
    pub output_sample_rate: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub file_size: Option<u64>,
    pub duration_secs: Option<f64>,
    pub active_device: Option<String>,
    pub eq_enabled: bool,
    pub replay_gain_mode: ReplayGainMode,
    pub applied_replay_gain_db: Option<f32>,
    pub gapless_enabled: bool,
    pub crossfade_secs: f32,
}

pub struct DspSharedState {
    pub config: Mutex<DspConfig>,
    pub config_version: AtomicU64,
    pub analysis_ring: Mutex<AnalysisRingBuffer>,
    pub analyzer: Mutex<SpectrumAnalyzer>,
    pub waveform_cache: WaveformCache,
    pub custom_presets: Mutex<Vec<EqPreset>>,
    pub technical_info: Mutex<AudioTechnicalInfo>,
}

impl Default for DspSharedState {
    fn default() -> Self {
        Self {
            config: Mutex::new(DspConfig::default()),
            config_version: AtomicU64::new(1),
            analysis_ring: Mutex::new(AnalysisRingBuffer::default()),
            analyzer: Mutex::new(SpectrumAnalyzer::default()),
            waveform_cache: WaveformCache::default(),
            custom_presets: Mutex::new(Vec::new()),
            technical_info: Mutex::new(AudioTechnicalInfo::default()),
        }
    }
}

impl DspSharedState {
    pub fn snapshot_config(&self) -> (DspConfig, u64) {
        let ver = self.config_version.load(Ordering::Acquire);
        let cfg = self.config.lock().map(|g| g.clone()).unwrap_or_default();
        (cfg, ver)
    }

    pub fn update_config<F>(&self, f: F) -> DspConfig
    where
        F: FnOnce(&mut DspConfig),
    {
        let mut guard = self.config.lock().expect("dsp config lock");
        f(&mut guard);
        guard.clamp();
        self.config_version.fetch_add(1, Ordering::Release);
        guard.clone()
    }

    pub fn sample_visualization(&self) -> VisualizationFrame {
        let (smoothing, sensitivity, active) = self
            .config
            .lock()
            .map(|c| {
                (
                    c.visualizer_smoothing,
                    c.visualizer_sensitivity,
                    c.visualizer_active,
                )
            })
            .unwrap_or((0.65, 1.0, false));
        if !active {
            return VisualizationFrame::default();
        }
        let Ok(mut ring) = self.analysis_ring.lock() else {
            return VisualizationFrame::default();
        };
        let Ok(mut analyzer) = self.analyzer.lock() else {
            return VisualizationFrame::default();
        };
        analyzer.compute_frame(&mut ring, smoothing, sensitivity)
    }
}
