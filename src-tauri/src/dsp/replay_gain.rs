use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ReplayGainMode {
    #[default]
    Disabled,
    Track,
    Album,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ReplayGainMetadata {
    pub track_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub album_peak: Option<f32>,
}

fn parse_gain_db(raw: &str) -> Option<f32> {
    let cleaned = raw
        .trim()
        .trim_end_matches("dB")
        .trim_end_matches("db")
        .trim();
    let val: f32 = cleaned.parse().ok()?;
    if val.is_finite() && (-30.0..=30.0).contains(&val) {
        Some(val)
    } else {
        None
    }
}

fn parse_peak(raw: &str) -> Option<f32> {
    let val: f32 = raw.trim().parse().ok()?;
    if val.is_finite() && val > 0.0 && val <= 10.0 {
        Some(val)
    } else {
        None
    }
}

/// Extracts ReplayGain tags (Vorbis, ID3v2 TXXX, MP4 freeform, APEv2) without modifying files.
pub fn extract_replay_gain(path: &Path) -> ReplayGainMetadata {
    let mut meta = ReplayGainMetadata::default();
    let Ok(tagged_file) = Probe::open(path).and_then(|p| p.read()) else {
        return meta;
    };

    for tag in tagged_file.tags() {
        for item in tag.items() {
            let key_lower = format!("{:?}", item.key()).to_lowercase();
            let Some(val) = item.value().text() else {
                continue;
            };
            if key_lower.contains("replaygain_track_gain") {
                if meta.track_gain_db.is_none() {
                    meta.track_gain_db = parse_gain_db(val);
                }
            } else if key_lower.contains("replaygain_track_peak") {
                if meta.track_peak.is_none() {
                    meta.track_peak = parse_peak(val);
                }
            } else if key_lower.contains("replaygain_album_gain") {
                if meta.album_gain_db.is_none() {
                    meta.album_gain_db = parse_gain_db(val);
                }
            } else if key_lower.contains("replaygain_album_peak") && meta.album_peak.is_none() {
                meta.album_peak = parse_peak(val);
            }
        }
    }

    meta
}

/// Computes linear ReplayGain multiplier with peak headroom protection.
pub fn compute_replay_gain_linear(mode: ReplayGainMode, meta: &ReplayGainMetadata) -> f32 {
    if mode == ReplayGainMode::Disabled {
        return 1.0;
    }

    let (gain_db, peak) = match mode {
        ReplayGainMode::Disabled => return 1.0,
        ReplayGainMode::Track => (
            meta.track_gain_db.or(meta.album_gain_db),
            meta.track_peak.or(meta.album_peak),
        ),
        ReplayGainMode::Album => (
            meta.album_gain_db.or(meta.track_gain_db),
            meta.album_peak.or(meta.track_peak),
        ),
    };

    let Some(db) = gain_db else {
        return 1.0;
    };

    // Clamp boost/cut to safe bounds (-24 dB .. +12 dB)
    let clamped_db = db.clamp(-24.0, 12.0);
    let mut linear = 10.0_f32.powf(clamped_db / 20.0);

    // Prevent clipping using peak metadata if available
    if let Some(p) = peak {
        if p > 0.0 && linear * p > 0.99 {
            linear = (0.99 / p).max(0.05);
        }
    }

    linear.clamp(0.05, 4.0)
}
