use crate::models::PlaybackStatus;
use crate::platform;
use serde::Serialize;
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use std::sync::Mutex;
use std::time::Duration;
#[cfg(target_os = "windows")]
use tauri::Manager;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
pub struct NativeMediaActionEvent {
    pub action: String,
    pub position_secs: Option<f64>,
}

pub struct MediaControlsState {
    controls: Mutex<Option<MediaControls>>,
    metadata_track: Mutex<Option<String>>,
}

impl Default for MediaControlsState {
    fn default() -> Self {
        Self {
            controls: Mutex::new(None),
            metadata_track: Mutex::new(None),
        }
    }
}

impl MediaControlsState {
    pub fn initialize(&self, app: &AppHandle) -> bool {
        #[cfg(target_os = "windows")]
        let hwnd = app
            .get_webview_window("main")
            .and_then(|w| w.hwnd().ok())
            .map(|h| h.0 as *mut std::ffi::c_void);

        #[cfg(not(target_os = "windows"))]
        let hwnd: Option<*mut std::ffi::c_void> = None;

        let config = PlatformConfig {
            dbus_name: "aura",
            display_name: "Aura",
            hwnd,
        };

        let mut controls = match MediaControls::new(config) {
            Ok(c) => c,
            Err(err) => {
                eprintln!("Native media controls unavailable: {err:?}");
                return false;
            }
        };

        let app_handle = app.clone();
        if let Err(err) = controls.attach(move |event: MediaControlEvent| {
            handle_media_event(&app_handle, event);
        }) {
            eprintln!("Failed to attach native media controls listener: {err:?}");
            return false;
        }

        let _ = controls.set_playback(MediaPlayback::Stopped);
        if let Ok(mut guard) = self.controls.lock() {
            *guard = Some(controls);
        }
        true
    }

    pub fn is_active(&self) -> bool {
        self.controls.lock().map(|g| g.is_some()).unwrap_or(false)
    }

    pub fn metadata_needs_update(&self, track_id: &str) -> bool {
        self.metadata_track
            .lock()
            .map(|mut id| {
                if id.as_deref() == Some(track_id) {
                    false
                } else {
                    *id = Some(track_id.to_string());
                    true
                }
            })
            .unwrap_or(false)
    }

    pub fn set_metadata(
        &self,
        title: &str,
        artist: &str,
        album: &str,
        duration_secs: Option<f64>,
        cover_file_uri: Option<&str>,
    ) {
        let Ok(mut guard) = self.controls.lock() else {
            return;
        };
        let Some(controls) = guard.as_mut() else {
            return;
        };
        let duration = duration_secs
            .filter(|d| d.is_finite() && *d > 0.0)
            .and_then(|d| Duration::try_from_secs_f64(d).ok());

        let _ = controls.set_metadata(MediaMetadata {
            title: Some(title),
            artist: Some(artist),
            album: Some(album),
            duration,
            cover_url: cover_file_uri,
        });
    }

    pub fn set_playback(&self, status: PlaybackStatus, position_secs: f64) {
        let Ok(mut guard) = self.controls.lock() else {
            return;
        };
        let Some(controls) = guard.as_mut() else {
            return;
        };

        let progress = if position_secs.is_finite() && position_secs >= 0.0 {
            Duration::try_from_secs_f64(position_secs)
                .ok()
                .map(MediaPosition)
        } else {
            None
        };

        let playback = match status {
            PlaybackStatus::Playing => MediaPlayback::Playing { progress },
            PlaybackStatus::Paused => MediaPlayback::Paused { progress },
            PlaybackStatus::Idle
            | PlaybackStatus::Loading
            | PlaybackStatus::Stopped
            | PlaybackStatus::Finished
            | PlaybackStatus::Error => MediaPlayback::Stopped,
        };
        let _ = controls.set_playback(playback);
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.controls.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.set_playback(MediaPlayback::Stopped);
                let _ = c.detach();
            }
        }
    }
}

fn handle_media_event(app: &AppHandle, event: MediaControlEvent) {
    match event {
        MediaControlEvent::Play => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "play".to_string(),
                    position_secs: None,
                },
            );
        }
        MediaControlEvent::Pause => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "pause".to_string(),
                    position_secs: None,
                },
            );
        }
        MediaControlEvent::Toggle => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "play_pause".to_string(),
                    position_secs: None,
                },
            );
        }
        MediaControlEvent::Stop => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "stop".to_string(),
                    position_secs: None,
                },
            );
        }
        MediaControlEvent::Next => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "next".to_string(),
                    position_secs: None,
                },
            );
        }
        MediaControlEvent::Previous => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "prev".to_string(),
                    position_secs: None,
                },
            );
        }
        MediaControlEvent::Seek(direction) => {
            let delta = match direction {
                SeekDirection::Forward => 5.0,
                SeekDirection::Backward => -5.0,
            };
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "seek_by".to_string(),
                    position_secs: Some(delta),
                },
            );
        }
        MediaControlEvent::SeekBy(direction, dur) => {
            let secs = dur.as_secs_f64();
            let delta = match direction {
                SeekDirection::Forward => secs,
                SeekDirection::Backward => -secs,
            };
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "seek_by".to_string(),
                    position_secs: Some(delta),
                },
            );
        }
        MediaControlEvent::SetPosition(MediaPosition(dur)) => {
            let _ = app.emit(
                "native-media-action",
                NativeMediaActionEvent {
                    action: "seek_to".to_string(),
                    position_secs: Some(dur.as_secs_f64()),
                },
            );
        }
        MediaControlEvent::Raise => {
            platform::show_and_focus_main_window(app);
        }
        MediaControlEvent::Quit => {
            app.exit(0);
        }
        _ => {}
    }
}
