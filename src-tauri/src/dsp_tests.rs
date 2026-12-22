use crate::audio::{AudioEngineInner, QueuedGaplessTrack};
use crate::dsp::analyzer::{
    generate_waveform_from_file, SpectrumAnalyzer, FFT_SIZE, NUM_SPECTRUM_BANDS,
};
use crate::dsp::equalizer::{EqConfig, GraphicEqualizer};
use crate::dsp::pipeline::DspSource;
use crate::dsp::replay_gain::{compute_replay_gain_linear, ReplayGainMetadata, ReplayGainMode};
use crate::dsp::{DspConfig, DspSharedState};
use crate::models::PlaybackStatus;
use rodio::{Decoder, Player, Source};
use std::f32::consts::PI;
use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn write_test_wav(path: &Path, sample_rate: u32, freq_hz: f32, amp: f32, secs: f32) {
    let total_frames = (sample_rate as f32 * secs) as u32;
    let data_bytes = total_frames * 4; // stereo 16-bit
    let mut f = File::create(path).expect("create wav");
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data_bytes).to_le_bytes()).unwrap();
    f.write_all(b"WAVE").unwrap();
    f.write_all(b"fmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&2u16.to_le_bytes()).unwrap(); // stereo
    f.write_all(&sample_rate.to_le_bytes()).unwrap();
    f.write_all(&(sample_rate * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&data_bytes.to_le_bytes()).unwrap();

    for n in 0..total_frames {
        let s = (2.0 * PI * freq_hz * (n as f32 / sample_rate as f32)).sin() * amp;
        let i16_s = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        let bytes = i16_s.to_le_bytes();
        f.write_all(&bytes).unwrap();
        f.write_all(&bytes).unwrap();
    }
}

#[test]
fn test_eq_bypass_and_frequency_response() {
    let sr = 44_100;
    let mut bypass_eq = GraphicEqualizer::new(sr, 2, &EqConfig::default());
    for n in 0..2000 {
        let x = 0.5 * (2.0 * PI * 1000.0 * n as f32 / sr as f32).sin();
        let y = bypass_eq.process_sample(x, 0);
        assert!((x - y).abs() < 1e-6);
    }

    let mut cfg = EqConfig {
        enabled: true,
        preamp_db: 0.0,
        gains_db: [0.0; 10],
        active_preset: "Test".to_string(),
    };
    cfg.gains_db[5] = 12.0; // 1 kHz band
    let mut boost_eq = GraphicEqualizer::new(sr, 1, &cfg);

    // Measure steady-state RMS at 1 kHz vs 62.5 Hz
    let mut rms_1k = 0.0_f64;
    let mut rms_62 = 0.0_f64;
    for n in 0..4410 {
        let x1k = 0.2 * (2.0 * PI * 1000.0 * n as f32 / sr as f32).sin();
        let y1k = boost_eq.process_sample(x1k, 0);
        if n >= 2000 {
            rms_1k += (y1k as f64) * (y1k as f64);
        }
    }
    let mut boost_eq_low = GraphicEqualizer::new(sr, 1, &cfg);
    for n in 0..4410 {
        let x62 = 0.2 * (2.0 * PI * 62.5 * n as f32 / sr as f32).sin();
        let y62 = boost_eq_low.process_sample(x62, 0);
        if n >= 2000 {
            rms_62 += (y62 as f64) * (y62 as f64);
        }
    }
    assert!(rms_1k > rms_62 * 4.0, "1kHz boost must dominate 62.5Hz");
}

#[test]
fn test_eq_stability_across_sample_rates_and_stereo_isolation() {
    let mut cfg = EqConfig {
        enabled: true,
        preamp_db: 12.0,
        gains_db: [12.0; 10],
        active_preset: "Extreme".to_string(),
    };
    cfg.clamp();

    // Includes 22050 Hz where 16 kHz band exceeds Nyquist and must be safely bypassed
    for &sr in &[22_050, 44_100, 48_000, 96_000, 192_000] {
        let mut eq = GraphicEqualizer::new(sr, 2, &cfg);
        for n in 0..2000 {
            let l = eq.process_sample(0.9 * (n as f32 * 0.1).sin(), 0);
            let r = eq.process_sample(0.0, 1);
            assert!(l.is_finite() && l.abs() <= 1.0, "clipped or NaN at {sr}Hz");
            assert!(r.abs() < 1e-6, "right channel crosstalk at {sr}Hz: {r}");
        }
    }
}

#[test]
fn test_dsp_config_clamping_and_replay_gain() {
    let mut cfg = DspConfig::default();
    cfg.eq.preamp_db = 99.0;
    cfg.eq.gains_db[0] = -99.0;
    cfg.eq.gains_db[1] = f32::NAN;
    cfg.crossfade_secs = 50.0;
    cfg.clamp();
    assert_eq!(cfg.eq.preamp_db, 12.0);
    assert_eq!(cfg.eq.gains_db[0], -12.0);
    assert_eq!(cfg.eq.gains_db[1], 0.0);
    assert_eq!(cfg.crossfade_secs, 10.0);
    assert!(!cfg.gapless_enabled);

    let meta = ReplayGainMetadata {
        track_gain_db: Some(-6.0),
        track_peak: Some(0.95),
        album_gain_db: Some(3.0),
        album_peak: Some(0.9),
    };
    assert_eq!(
        compute_replay_gain_linear(ReplayGainMode::Disabled, &meta),
        1.0
    );
    let track_lin = compute_replay_gain_linear(ReplayGainMode::Track, &meta);
    assert!((track_lin - 0.501187).abs() < 0.01);

    // Album gain +3 dB (~1.4125) with peak 0.9 would exceed 0.99 -> clamped to 0.99 / 0.9 = 1.1
    let album_lin = compute_replay_gain_linear(ReplayGainMode::Album, &meta);
    assert!((album_lin - 1.1).abs() < 0.02);

    // Missing metadata safely returns unity
    assert_eq!(
        compute_replay_gain_linear(ReplayGainMode::Track, &ReplayGainMetadata::default()),
        1.0
    );
}

#[test]
fn test_fft_detects_known_frequency_and_stereo_levels() {
    let mut analyzer = SpectrumAnalyzer::default();
    let sr = 44_100;
    let mut left = vec![0.0_f32; FFT_SIZE];
    let right = vec![0.0_f32; FFT_SIZE];
    for (i, sample) in left.iter_mut().enumerate().take(FFT_SIZE) {
        *sample = 0.8 * (2.0 * PI * 1000.0 * i as f32 / sr as f32).sin();
    }
    let frame = analyzer.analyze_samples_slice(&left, &right, sr, 2, 0.0, 1.0);
    assert_eq!(frame.spectrum.len(), NUM_SPECTRUM_BANDS);
    assert!(frame.left_rms > 0.3 && frame.right_rms < 1e-5);

    let peak_band = frame
        .spectrum
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
        .map(|(idx, _)| idx)
        .unwrap();
    // 1 kHz in a 24 Hz..20 kHz log scale sits around bands 16..20
    assert!(
        (14..=22).contains(&peak_band),
        "expected 1kHz peak in mid band, got {peak_band}"
    );
}

#[test]
fn test_waveform_accuracy_and_crossfade_seek_cancellation() {
    let tmp = std::env::temp_dir().join("aura_phase8_dsp_tests");
    let _ = std::fs::create_dir_all(&tmp);
    let wav_a = tmp.join("track_a.wav");
    let wav_b = tmp.join("track_b.wav");
    write_test_wav(&wav_a, 44_100, 440.0, 0.5, 1.0);
    write_test_wav(&wav_b, 44_100, 880.0, 0.5, 1.0);

    let wf = generate_waveform_from_file(&wav_a, 64).expect("waveform");
    assert_eq!(wf.len(), 64);
    assert!(wf.iter().all(|&v| v > 0.1 && v <= 1.0));

    let shared = Arc::new(DspSharedState::default());
    let dec_in = Decoder::try_from(BufReader::new(File::open(&wav_b).unwrap())).unwrap();
    let dec_out = Decoder::try_from(BufReader::new(File::open(&wav_a).unwrap())).unwrap();
    let flag = Arc::new(AtomicBool::new(false));
    let mut mixed = DspSource::new(
        dec_in,
        shared,
        ReplayGainMetadata::default(),
        Some(Arc::clone(&flag)),
    )
    .with_crossfade(Box::new(dec_out), 0.5);

    // Pull 500 samples of crossfade, then seek (which must cancel outgoing crossfade cleanly)
    for _ in 0..500 {
        let s = mixed.next().unwrap();
        assert!(s.is_finite() && s.abs() <= 1.0);
    }
    mixed
        .try_seek(Duration::from_millis(200))
        .expect("seek cancels crossfade");
    for s in mixed {
        assert!(s.is_finite() && s.abs() <= 1.0);
    }
    assert!(flag.load(Ordering::Acquire));
}

#[test]
fn test_gapless_sync_completion_advances_session() {
    let mut inner = AudioEngineInner::new_without_device();
    let (player, mixer) = Player::new();
    std::thread::spawn(move || for _ in mixer {});
    inner.player = Some(player);
    inner.status = PlaybackStatus::Playing;
    inner.session_id = 1;
    inner.current_track_id = Some("track_a".to_string());
    inner.duration = Some(10.0);

    let flag_a = Arc::new(AtomicBool::new(true));
    let flag_b = Arc::new(AtomicBool::new(false));
    inner.active_track_finished_flag = Some(flag_a);
    inner.queued_gapless = Some(QueuedGaplessTrack {
        session_id: 2,
        cancelled: Arc::new(AtomicBool::new(false)),
        track_id: "track_b".to_string(),
        path: std::path::PathBuf::from("track_b.wav"),
        duration: Some(12.0),
        finished_flag: flag_b,
        source_sample_rate: 44_100,
        channels: 2,
    });

    inner.sync_completion();
    assert_eq!(inner.session_id, 2);
    assert_eq!(inner.current_track_id.as_deref(), Some("track_b"));
    assert!(inner.pending_completed_session.is_some());
    assert_eq!(
        inner.pending_completed_session.as_ref().unwrap().track_id,
        "track_a"
    );
    assert!(inner.pending_completed_session.as_ref().unwrap().completed);
}

#[test]
fn test_cancelled_prepared_source_does_not_play() {
    use rodio::source::SineWave;
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut source = DspSource::new(
        SineWave::new(440.0),
        Arc::new(DspSharedState::default()),
        ReplayGainMetadata::default(),
        None,
    )
    .with_cancellation(Arc::clone(&cancelled));
    assert!(source.next().is_some());
    cancelled.store(true, Ordering::Release);
    assert!(source.next().is_none());
}
