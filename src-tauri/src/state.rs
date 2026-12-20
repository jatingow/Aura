use crate::audio::AudioState;
use crate::fs_security::AuthorizedLibraryState;
use std::sync::Arc;
use tauri::{App, Manager};

pub fn initialize_managed_state(app: &App) -> Result<(), String> {
    let storage_path = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("Could not resolve app local data directory: {e}"))?
        .join("authorized_library.json");

    app.manage(AudioState::default());
    app.manage(Arc::new(AuthorizedLibraryState::with_storage(storage_path)));
    Ok(())
}
