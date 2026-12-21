use crate::error::AppError;
use rodio::{Decoder, Source};
use rustfft::{num_complex::Complex, FftPlanner};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const FFT_SIZE: usize = 2048;
pub const NUM_SPECTRUM_BANDS: usize = 32;
pub const RING_FRAMES: usize = 4096;
pub const MAX_WAVEFORM_CACHE_ENTRIES: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct VisualizationFrame {
    pub spectrum: Vec<f32>,
    pub left_rms: f32,
    pub right_rms: f32,
    pub left_peak: f32,
    pub right_peak: f32,
    pub clipping: bool,
    pub sample_rate: u32,
    pub channels: u16,
}

pub struct AnalysisRingBuffer {
    left: Vec<f32>,
    right: Vec<f32>,
    write_pos: usize,
    filled: usize,
    pub sample_rate: u32,
    pub channels: u16,
    pub clipping_hold: usize,
}

impl Default for AnalysisRingBuffer {
    fn default() -> Self {
        Self {
            left: vec![0.0; RING_FRAMES],
            right: vec![0.0; RING_FRAMES],
            write_pos: 0,
            filled: 0,
            sample_rate: 44_100,
            channels: 2,
            clipping_hold: 0,
        }
    }
}

impl AnalysisRingBuffer {
    #[inline]
    pub fn push_frame(&mut self, l: f32, r: f32, sample_rate: u32, channels: u16) {
        self.sample_rate = sample_rate;
        self.channels = channels;
        self.left[self.write_pos] = l;
        self.right[self.write_pos] = r;
        self.write_pos = (self.write_pos + 1) % RING_FRAMES;
        if self.filled < RING_FRAMES {
            self.filled += 1;
        }
        if l.abs() >= 0.995 || r.abs() >= 0.995 {
            self.clipping_hold = 12;
        }
    }

    pub fn clear(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.write_pos = 0;
        self.filled = 0;
        self.clipping_hold = 0;
    }

    pub fn copy_recent(&mut self, out_left: &mut [f32], out_right: &mut [f32]) -> (u32, u16, bool) {
        let len = out_left.len().min(out_right.len()).min(RING_FRAMES);
        let available = self.filled.min(len);
        let start = (self.write_pos + RING_FRAMES - available) % RING_FRAMES;
        for i in 0..(len - available) {
            out_left[i] = 0.0;
            out_right[i] = 0.0;
        }
        for i in 0..available {
            let idx = (start + i) % RING_FRAMES;
            out_left[len - available + i] = self.left[idx];
            out_right[len - available + i] = self.right[idx];
        }
        let clipping = self.clipping_hold > 0;
        if self.clipping_hold > 0 {
            self.clipping_hold -= 1;
        }
        (self.sample_rate, self.channels, clipping)
    }
}

pub struct SpectrumAnalyzer {
    fft: Arc<dyn rustfft::Fft<f32>>,
    hann_window: Vec<f32>,
    scratch_left: Vec<f32>,
    scratch_right: Vec<f32>,
    fft_buf: Vec<Complex<f32>>,
    smoothed_bands: Vec<f32>,
    smoothed_l_rms: f32,
    smoothed_r_rms: f32,
    smoothed_l_peak: f32,
    smoothed_r_peak: f32,
}

impl Default for SpectrumAnalyzer {
    fn default() -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let hann_window: Vec<f32> = (0..FFT_SIZE)
            .map(|n| {
                0.5 * (1.0 - (2.0 * std::f32::consts::PI * n as f32 / (FFT_SIZE - 1) as f32).cos())
            })
            .collect();
        Self {
            fft,
            hann_window,
            scratch_left: vec![0.0; FFT_SIZE],
            scratch_right: vec![0.0; FFT_SIZE],
            fft_buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            smoothed_bands: vec![0.0; NUM_SPECTRUM_BANDS],
            smoothed_l_rms: 0.0,
            smoothed_r_rms: 0.0,
            smoothed_l_peak: 0.0,
            smoothed_r_peak: 0.0,
        }
    }
}

impl SpectrumAnalyzer {
    pub fn compute_frame(
        &mut self,
        ring: &mut AnalysisRingBuffer,
        smoothing: f32,
        sensitivity: f32,
    ) -> VisualizationFrame {
        let (sample_rate, channels, clipping) =
            ring.copy_recent(&mut self.scratch_left, &mut self.scratch_right);
        self.analyze_buffers(sample_rate, channels, clipping, smoothing, sensitivity)
    }

    #[cfg(test)]
    pub fn analyze_samples_slice(
        &mut self,
        left: &[f32],
        right: &[f32],
        sample_rate: u32,
        channels: u16,
        smoothing: f32,
        sensitivity: f32,
    ) -> VisualizationFrame {
        let copy_len = left.len().min(right.len()).min(FFT_SIZE);
        self.scratch_left.fill(0.0);
        self.scratch_right.fill(0.0);
        self.scratch_left[FFT_SIZE - copy_len..].copy_from_slice(&left[left.len() - copy_len..]);
        self.scratch_right[FFT_SIZE - copy_len..].copy_from_slice(&right[right.len() - copy_len..]);
        let clipping = self
            .scratch_left
            .iter()
            .chain(self.scratch_right.iter())
            .any(|s| s.abs() >= 0.995);
        self.analyze_buffers(sample_rate, channels, clipping, smoothing, sensitivity)
    }

    fn analyze_buffers(
        &mut self,
        sample_rate: u32,
        channels: u16,
        clipping: bool,
        smoothing: f32,
        sensitivity: f32,
    ) -> VisualizationFrame {
        let smooth = smoothing.clamp(0.0, 0.95);
        let sens = sensitivity.clamp(0.25, 3.0);

        let mut l_sq_sum = 0.0_f32;
        let mut r_sq_sum = 0.0_f32;
        let mut l_peak = 0.0_f32;
        let mut r_peak = 0.0_f32;

        for i in 0..FFT_SIZE {
            let l = self.scratch_left[i];
            let r = self.scratch_right[i];
            l_sq_sum += l * l;
            r_sq_sum += r * r;
            l_peak = l_peak.max(l.abs());
            r_peak = r_peak.max(r.abs());

            let mono = 0.5 * (l + r);
            self.fft_buf[i] = Complex::new(mono * self.hann_window[i], 0.0);
        }

        let l_rms = (l_sq_sum / FFT_SIZE as f32).sqrt().min(1.0);
        let r_rms = (r_sq_sum / FFT_SIZE as f32).sqrt().min(1.0);

        self.smoothed_l_rms = self.smoothed_l_rms * smooth + l_rms * (1.0 - smooth);
        self.smoothed_r_rms = self.smoothed_r_rms * smooth + r_rms * (1.0 - smooth);
        self.smoothed_l_peak = self.smoothed_l_peak.max(l_peak).min(1.0) * 0.92 + l_peak * 0.08;
        self.smoothed_r_peak = self.smoothed_r_peak.max(r_peak).min(1.0) * 0.92 + r_peak * 0.08;

        self.fft.process(&mut self.fft_buf);

        let sr = sample_rate.max(8_000) as f32;
        let nyquist = sr * 0.48;
        let f_min = 24.0_f32;
        let f_max = nyquist.min(20_000.0).max(f_min * 2.0);
        let half_bins = FFT_SIZE / 2;
        let bin_hz = sr / FFT_SIZE as f32;

        for band in 0..NUM_SPECTRUM_BANDS {
            let t0 = band as f32 / NUM_SPECTRUM_BANDS as f32;
            let t1 = (band + 1) as f32 / NUM_SPECTRUM_BANDS as f32;
            let f0 = f_min * (f_max / f_min).powf(t0);
            let f1 = f_min * (f_max / f_min).powf(t1);

            let b0 = ((f0 / bin_hz).floor() as usize).clamp(1, half_bins - 1);
            let b1 = ((f1 / bin_hz).ceil() as usize).clamp(b0 + 1, half_bins);

            let mut max_mag = 0.0_f32;
            for c in self.fft_buf.iter().take(b1).skip(b0) {
                let mag = c.norm() / (FFT_SIZE as f32 * 0.25);
                if mag > max_mag {
                    max_mag = mag;
                }
            }

            let db = 20.0 * (max_mag.max(1e-6)).log10();
            // Map -72 dB .. 0 dB to 0.0 .. 1.0
            let norm = (((db + 72.0) / 72.0) * sens).clamp(0.0, 1.0);
            self.smoothed_bands[band] = self.smoothed_bands[band] * smooth + norm * (1.0 - smooth);
        }

        VisualizationFrame {
            spectrum: self.smoothed_bands.clone(),
            left_rms: self.smoothed_l_rms,
            right_rms: self.smoothed_r_rms,
            left_peak: self.smoothed_l_peak,
            right_peak: self.smoothed_r_peak,
            clipping,
            sample_rate,
            channels,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CachedWaveform {
    pub file_size: u64,
    pub modified_at: i64,
    pub bins: Vec<f32>,
}

#[derive(Default)]
pub struct WaveformCache {
    entries: Mutex<HashMap<String, CachedWaveform>>,
}

impl WaveformCache {
    pub fn get(&self, key: &str, file_size: u64, modified_at: i64) -> Option<Vec<f32>> {
        let guard = self.entries.lock().ok()?;
        let item = guard.get(key)?;
        if item.file_size == file_size && item.modified_at == modified_at {
            Some(item.bins.clone())
        } else {
            None
        }
    }

    pub fn insert(&self, key: String, file_size: u64, modified_at: i64, bins: Vec<f32>) {
        if let Ok(mut guard) = self.entries.lock() {
            if guard.len() >= MAX_WAVEFORM_CACHE_ENTRIES {
                if let Some(first_key) = guard.keys().next().cloned() {
                    guard.remove(&first_key);
                }
            }
            guard.insert(
                key,
                CachedWaveform {
                    file_size,
                    modified_at,
                    bins,
                },
            );
        }
    }
}

/// Streams decoded samples in bounded memory to produce `num_bins` normalized peak amplitudes.
pub fn generate_waveform_from_file(path: &Path, num_bins: usize) -> Result<Vec<f32>, AppError> {
    let bins = num_bins.clamp(32, 512);
    let file = File::open(path).map_err(|_| AppError::io("Could not open audio file."))?;
    let len = file.metadata().ok().map(|m| m.len());
    let reader = BufReader::new(file);
    let mut builder = Decoder::builder().with_data(reader);
    if let Some(l) = len {
        builder = builder.with_byte_len(l);
    }
    let decoder = builder
        .build()
        .map_err(|_| AppError::decode("Could not decode audio for waveform."))?;

    let channels = decoder.channels().get() as usize;
    let sample_rate = decoder.sample_rate().get() as usize;
    let est_total_samples = decoder
        .total_duration()
        .map(|d| (d.as_secs_f64() * sample_rate as f64 * channels as f64) as usize)
        .unwrap_or(sample_rate * channels * 180)
        .max(bins * channels);

    let samples_per_bin = (est_total_samples / bins).max(channels);
    let mut peaks = Vec::with_capacity(bins);
    let mut current_peak = 0.0_f32;
    let mut count_in_bin = 0usize;

    // Hard cap at 2 hours @ 192kHz stereo (~2.7B samples) to avoid pathological streams
    let max_samples = 48_000usize * 2 * 3600 * 2;
    for (idx, sample) in decoder.enumerate() {
        if idx >= max_samples {
            break;
        }
        current_peak = current_peak.max(sample.abs());
        count_in_bin += 1;
        if count_in_bin >= samples_per_bin {
            peaks.push(current_peak.min(1.0));
            current_peak = 0.0;
            count_in_bin = 0;
        }
    }
    if count_in_bin > 0 && peaks.len() < bins {
        peaks.push(current_peak.min(1.0));
    }

    if peaks.is_empty() {
        return Ok(vec![0.05; bins]);
    }

    // Resample `peaks` to exact `bins` length
    let mut out = Vec::with_capacity(bins);
    let src_len = peaks.len();
    for i in 0..bins {
        let start = (i * src_len) / bins;
        let end = (((i + 1) * src_len) / bins).max(start + 1).min(src_len);
        let mut max_v = 0.0_f32;
        for &v in &peaks[start..end] {
            if v > max_v {
                max_v = v;
            }
        }
        out.push(max_v);
    }

    let global_max = out.iter().copied().fold(0.0_f32, f32::max);
    if global_max > 0.01 {
        for v in &mut out {
            *v = (*v / global_max).clamp(0.03, 1.0);
        }
    }
    Ok(out)
}
