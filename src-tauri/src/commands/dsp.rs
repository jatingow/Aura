use crate::artwork_cache::file_fingerprint;
use crate::audio::AudioState;
use crate::database::repositories::settings_repo;
use crate::database::Database;
use crate::dsp::analyzer::{generate_waveform_from_file, VisualizationFrame};
use crate::dsp::equalizer::{builtin_presets, EqPreset, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB};
use crate::dsp::{AudioTechnicalInfo, DspConfig, DspSharedState};
use crate::fs_security::AuthorizedLibraryState;
use std::sync::Arc;
use tauri::State;

fn persist_dsp_config(db: &Database, cfg: &DspConfig) {
    if let Ok(json) = serde_json::to_string(cfg) {
        let _ = settings_repo::set_setting(db, "dsp_config", &json);
    }
}

fn persist_custom_presets(db: &Database, presets: &[EqPreset]) {
    if let Ok(json) = serde_json::to_string(presets) {
        let _ = settings_repo::set_setting(db, "eq_custom_presets", &json);
    }
}

#[tauri::command]
pub fn get_dsp_config(dsp: State<'_, Arc<DspSharedState>>) -> DspConfig {
    dsp.snapshot_config().0
}

#[tauri::command]
pub fn update_dsp_config(
    mut config: DspConfig,
    dsp: State<'_, Arc<DspSharedState>>,
    db: State<'_, Arc<Database>>,
    audio: State<'_, AudioState>,
) -> DspConfig {
    config.clamp();
    // Synchronize the engine before changing a prepared next-track policy.
    let mut engine = audio.inner.lock().ok();
    if let Some(inner) = engine.as_mut() {
        inner.sync_completion();
    }
    let previous = dsp.snapshot_config().0;
    let updated = dsp.update_config(|c| *c = config);
    if previous.gapless_enabled != updated.gapless_enabled
        || previous.crossfade_secs != updated.crossfade_secs
    {
        if let Some(inner) = engine.as_mut() {
            inner.cancel_prepared_track();
        }
    }
    drop(engine);
    if let Ok(mut info) = dsp.technical_info.lock() {
        info.eq_enabled = updated.eq.enabled;
        info.replay_gain_mode = updated.replay_gain_mode;
        info.gapless_enabled = updated.gapless_enabled;
        info.crossfade_secs = updated.crossfade_secs;
    }
    persist_dsp_config(&db, &updated);
    updated
}

#[tauri::command]
pub fn get_eq_presets(dsp: State<'_, Arc<DspSharedState>>) -> Vec<EqPreset> {
    let mut all = builtin_presets();
    if let Ok(custom) = dsp.custom_presets.lock() {
        all.extend(custom.iter().cloned());
    }
    all
}

#[tauri::command]
pub fn save_custom_eq_preset(
    name: String,
    gains_db: [f32; 10],
    preamp_db: f32,
    dsp: State<'_, Arc<DspSharedState>>,
    db: State<'_, Arc<Database>>,
) -> Result<Vec<EqPreset>, String> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return Err("Preset name must be between 1 and 48 characters.".to_string());
    }
    if builtin_presets()
        .iter()
        .any(|p| p.name.eq_ignore_ascii_case(&trimmed))
    {
        return Err("Cannot overwrite a built-in preset.".to_string());
    }

    let mut clamped_gains = gains_db;
    for g in &mut clamped_gains {
        *g = if g.is_finite() {
            g.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
        } else {
            0.0
        };
    }
    let clamped_preamp = if preamp_db.is_finite() {
        preamp_db.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
    } else {
        0.0
    };

    let mut guard = dsp
        .custom_presets
        .lock()
        .map_err(|_| "Could not access preset storage.".to_string())?;
    if let Some(existing) = guard
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case(&trimmed))
    {
        existing.gains_db = clamped_gains;
        existing.preamp_db = clamped_preamp;
    } else {
        if guard.len() >= 32 {
            return Err("Maximum of 32 custom presets reached.".to_string());
        }
        guard.push(EqPreset {
            name: trimmed,
            gains_db: clamped_gains,
            preamp_db: clamped_preamp,
            is_builtin: false,
        });
    }
    persist_custom_presets(&db, &guard);

    let mut all = builtin_presets();
    all.extend(guard.iter().cloned());
    Ok(all)
}

#[tauri::command]
pub fn rename_custom_eq_preset(
    old_name: String,
    new_name: String,
    dsp: State<'_, Arc<DspSharedState>>,
    db: State<'_, Arc<Database>>,
) -> Result<Vec<EqPreset>, String> {
    let trimmed = new_name.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 48 {
        return Err("Preset name must be between 1 and 48 characters.".to_string());
    }
    if builtin_presets()
        .iter()
        .any(|p| p.name.eq_ignore_ascii_case(&trimmed))
    {
        return Err("Cannot use a built-in preset name.".to_string());
    }

    let mut guard = dsp
        .custom_presets
        .lock()
        .map_err(|_| "Could not access preset storage.".to_string())?;
    let Some(target) = guard.iter_mut().find(|p| p.name == old_name) else {
        return Err("Custom preset not found.".to_string());
    };
    target.name = trimmed;
    persist_custom_presets(&db, &guard);

    let mut all = builtin_presets();
    all.extend(guard.iter().cloned());
    Ok(all)
}

#[tauri::command]
pub fn delete_custom_eq_preset(
    name: String,
    dsp: State<'_, Arc<DspSharedState>>,
    db: State<'_, Arc<Database>>,
) -> Result<Vec<EqPreset>, String> {
    let mut guard = dsp
        .custom_presets
        .lock()
        .map_err(|_| "Could not access preset storage.".to_string())?;
    let before = guard.len();
    guard.retain(|p| p.name != name);
    if guard.len() == before {
        return Err("Custom preset not found.".to_string());
    }
    persist_custom_presets(&db, &guard);

    let mut all = builtin_presets();
    all.extend(guard.iter().cloned());
    Ok(all)
}

#[tauri::command]
pub fn get_visualization_frame(dsp: State<'_, Arc<DspSharedState>>) -> VisualizationFrame {
    dsp.sample_visualization()
}

#[tauri::command]
pub fn set_visualizer_active(active: bool, dsp: State<'_, Arc<DspSharedState>>) {
    dsp.update_config(|c| {
        c.visualizer_active = active;
    });
    if !active {
        if let Ok(mut ring) = dsp.analysis_ring.lock() {
            ring.clear();
        }
    }
}

#[tauri::command]
pub async fn get_track_waveform(
    track_id: Option<String>,
    path: Option<String>,
    bins: Option<usize>,
    dsp: State<'_, Arc<DspSharedState>>,
    library: State<'_, Arc<AuthorizedLibraryState>>,
) -> Result<Vec<f32>, String> {
    let (resolved_id, canonical_path) = library
        .resolve_authorized_track(track_id.as_deref(), path.as_deref())
        .map_err(|e| e.to_string())?;
    let num_bins = bins.unwrap_or(160).clamp(32, 512);
    let (size, mtime) = file_fingerprint(&canonical_path);
    let cache_key = format!("{resolved_id}:{num_bins}");

    if let Some(cached) = dsp.waveform_cache.get(&cache_key, size, mtime) {
        return Ok(cached);
    }

    let dsp_arc = Arc::clone(&dsp);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let waveform = generate_waveform_from_file(&canonical_path, num_bins)?;
        dsp_arc
            .waveform_cache
            .insert(cache_key, size, mtime, waveform.clone());
        Ok::<Vec<f32>, crate::error::AppError>(waveform)
    })
    .await
    .map_err(|e| format!("Waveform task failed: {e}"))?;

    result.map_err(String::from)
}

#[tauri::command]
pub fn get_audio_technical_info(dsp: State<'_, Arc<DspSharedState>>) -> AudioTechnicalInfo {
    let mut info = dsp
        .technical_info
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let (cfg, _) = dsp.snapshot_config();
    info.eq_enabled = cfg.eq.enabled;
    info.replay_gain_mode = cfg.replay_gain_mode;
    info.gapless_enabled = cfg.gapless_enabled;
    info.crossfade_secs = cfg.crossfade_secs;
    info
}
