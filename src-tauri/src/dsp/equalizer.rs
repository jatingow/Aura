use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub const EQ_BAND_FREQUENCIES: [f64; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
pub const EQ_MIN_GAIN_DB: f32 = -12.0;
pub const EQ_MAX_GAIN_DB: f32 = 12.0;
pub const EQ_DEFAULT_Q: f64 = std::f64::consts::SQRT_2; // ~1 octave bandwidth

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EqPreset {
    pub name: String,
    pub gains_db: [f32; 10],
    pub preamp_db: f32,
    pub is_builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EqConfig {
    pub enabled: bool,
    pub preamp_db: f32,
    pub gains_db: [f32; 10],
    pub active_preset: String,
}

impl Default for EqConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            gains_db: [0.0; 10],
            active_preset: "Flat".to_string(),
        }
    }
}

impl EqConfig {
    pub fn clamp(&mut self) {
        self.preamp_db = if self.preamp_db.is_finite() {
            self.preamp_db.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
        } else {
            0.0
        };
        for g in &mut self.gains_db {
            *g = if g.is_finite() {
                g.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
            } else {
                0.0
            };
        }
    }
}

pub fn builtin_presets() -> Vec<EqPreset> {
    vec![
        EqPreset {
            name: "Flat".to_string(),
            gains_db: [0.0; 10],
            preamp_db: 0.0,
            is_builtin: true,
        },
        EqPreset {
            name: "Bass".to_string(),
            gains_db: [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
            preamp_db: -2.0,
            is_builtin: true,
        },
        EqPreset {
            name: "Treble".to_string(),
            gains_db: [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 6.0],
            preamp_db: -2.0,
            is_builtin: true,
        },
        EqPreset {
            name: "Rock".to_string(),
            gains_db: [4.5, 3.5, 1.5, -1.0, -1.5, 0.5, 2.5, 3.5, 4.0, 4.5],
            preamp_db: -1.5,
            is_builtin: true,
        },
        EqPreset {
            name: "Pop".to_string(),
            gains_db: [-1.0, 1.5, 3.5, 4.0, 2.5, 0.0, -1.0, -1.0, 1.5, 2.5],
            preamp_db: -1.0,
            is_builtin: true,
        },
        EqPreset {
            name: "Classical".to_string(),
            gains_db: [3.5, 2.5, 1.5, 0.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.5],
            preamp_db: -1.0,
            is_builtin: true,
        },
        EqPreset {
            name: "Jazz".to_string(),
            gains_db: [3.0, 2.0, 1.0, 1.5, -1.5, -1.5, 0.0, 1.5, 2.5, 3.0],
            preamp_db: -1.0,
            is_builtin: true,
        },
        EqPreset {
            name: "Vocal".to_string(),
            gains_db: [-2.0, -2.0, -0.5, 1.5, 3.5, 4.5, 3.5, 1.5, 0.0, -1.0],
            preamp_db: -1.0,
            is_builtin: true,
        },
    ]
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    bypass: bool,
}

impl BiquadCoeffs {
    fn unity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            bypass: true,
        }
    }

    /// Robert Bristow-Johnson Audio EQ Cookbook Peaking EQ filter.
    fn peaking_eq(sample_rate: u32, freq_hz: f64, gain_db: f64, q: f64) -> Self {
        let sr = sample_rate as f64;
        if sr <= 0.0 || freq_hz <= 0.0 || freq_hz >= sr * 0.45 || gain_db.abs() < 0.01 {
            return Self::unity();
        }
        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega = 2.0 * PI * freq_hz / sr;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let alpha = sin_w / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / a;

        if a0.abs() < 1e-12 {
            return Self::unity();
        }

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            bypass: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, x: f64, c: &BiquadCoeffs) -> f64 {
        if c.bypass {
            return x;
        }
        // Direct Form II Transposed for numerical stability
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        if !y.is_finite() {
            self.z1 = 0.0;
            self.z2 = 0.0;
            return x;
        }
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// 10-band graphic equalizer with independent per-channel state and smooth gain ramping.
pub struct GraphicEqualizer {
    sample_rate: u32,
    channels: usize,
    coeffs: [BiquadCoeffs; 10],
    states: Vec<[BiquadState; 10]>,
    target_gains_db: [f32; 10],
    current_gains_db: [f32; 10],
    target_preamp_linear: f64,
    current_preamp_linear: f64,
    target_wet: f64,
    current_wet: f64,
    smooth_coeff: f64,
    samples_since_coeff_update: usize,
}

impl GraphicEqualizer {
    pub fn new(sample_rate: u32, channels: usize, config: &EqConfig) -> Self {
        let sr = sample_rate.max(8_000);
        let ch = channels.max(1);
        let mut eq = Self {
            sample_rate: sr,
            channels: ch,
            coeffs: [BiquadCoeffs::unity(); 10],
            states: vec![[BiquadState::default(); 10]; ch],
            target_gains_db: config.gains_db,
            current_gains_db: config.gains_db,
            target_preamp_linear: db_to_linear(config.preamp_db as f64),
            current_preamp_linear: db_to_linear(config.preamp_db as f64),
            target_wet: if config.enabled { 1.0 } else { 0.0 },
            current_wet: if config.enabled { 1.0 } else { 0.0 },
            smooth_coeff: 1.0 - (-1.0 / (sr as f64 * 0.008)).exp(), // ~8ms time constant
            samples_since_coeff_update: 0,
        };
        eq.recompute_coeffs();
        eq
    }

    pub fn update_format(&mut self, sample_rate: u32, channels: usize) {
        let sr = sample_rate.max(8_000);
        let ch = channels.max(1);
        if self.sample_rate != sr {
            self.sample_rate = sr;
            self.smooth_coeff = 1.0 - (-1.0 / (sr as f64 * 0.008)).exp();
            self.recompute_coeffs();
        }
        if self.channels != ch {
            self.channels = ch;
            self.states.resize(ch, [BiquadState::default(); 10]);
            for band_states in &mut self.states {
                for st in band_states {
                    st.reset();
                }
            }
        }
    }

    pub fn apply_config(&mut self, config: &EqConfig) {
        let mut clamped = config.clone();
        clamped.clamp();
        self.target_gains_db = clamped.gains_db;
        self.target_preamp_linear = db_to_linear(clamped.preamp_db as f64);
        self.target_wet = if clamped.enabled { 1.0 } else { 0.0 };
    }

    fn recompute_coeffs(&mut self) {
        for (i, &freq) in EQ_BAND_FREQUENCIES.iter().enumerate() {
            self.coeffs[i] = BiquadCoeffs::peaking_eq(
                self.sample_rate,
                freq,
                self.current_gains_db[i] as f64,
                EQ_DEFAULT_Q,
            );
        }
    }

    /// Process a single interleaved sample for `channel_idx`.
    #[inline]
    pub fn process_sample(&mut self, sample: f32, channel_idx: usize) -> f32 {
        if channel_idx == 0 {
            self.samples_since_coeff_update += 1;
            self.current_wet += (self.target_wet - self.current_wet) * self.smooth_coeff;
            self.current_preamp_linear +=
                (self.target_preamp_linear - self.current_preamp_linear) * self.smooth_coeff;

            let mut any_gain_moving = false;
            for i in 0..10 {
                let diff = self.target_gains_db[i] - self.current_gains_db[i];
                if diff.abs() > 0.005 {
                    self.current_gains_db[i] += diff * (self.smooth_coeff as f32);
                    any_gain_moving = true;
                } else {
                    self.current_gains_db[i] = self.target_gains_db[i];
                }
            }
            if any_gain_moving && self.samples_since_coeff_update >= 64 {
                self.samples_since_coeff_update = 0;
                self.recompute_coeffs();
            } else if !any_gain_moving && self.samples_since_coeff_update >= 64 {
                self.samples_since_coeff_update = 0;
            }
        }

        // Fast-path clean bypass when wet mix has settled to 0
        if self.current_wet < 1e-4 && self.target_wet == 0.0 {
            return sample;
        }

        let ch = channel_idx.min(self.channels - 1);
        let dry = sample as f64;
        let mut wet = dry * self.current_preamp_linear;
        let band_states = &mut self.states[ch];
        for i in 0..10 {
            wet = band_states[i].process(wet, &self.coeffs[i]);
        }

        let mixed = dry * (1.0 - self.current_wet) + wet * self.current_wet;
        soft_limit(mixed as f32)
    }
}

#[inline]
pub fn db_to_linear(db: f64) -> f64 {
    10.0_f64.powf(db / 20.0)
}

/// Transparent soft-clipper above 0.95 amplitude to prevent harsh digital clipping.
#[inline]
pub fn soft_limit(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let abs = sample.abs();
    if abs <= 0.95 {
        sample
    } else {
        let sign = sample.signum();
        let excess = abs - 0.95;
        sign * (0.95 + 0.05 * (excess / 0.05).tanh())
    }
}
