use crate::database::repositories::library_repo::{
    list_music_folders, mark_path_unavailable, upsert_scanned_track,
};
use crate::database::Database;
use crate::fs_security::{
    has_supported_extension, AuthorizedLibraryState, MAX_AUDIO_FILE_BYTES,
    SUPPORTED_AUDIO_EXTENSIONS,
};
use crate::library::extract_track_metadata;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

type WatcherWorker = (Arc<AtomicBool>, std::thread::JoinHandle<()>);

pub struct LibraryWatcherState {
    watcher: Mutex<Option<RecommendedWatcher>>,
    enabled: Mutex<bool>,
    worker: Mutex<Option<WatcherWorker>>,
}

impl Default for LibraryWatcherState {
    fn default() -> Self {
        Self {
            watcher: Mutex::new(None),
            enabled: Mutex::new(true),
            worker: Mutex::new(None),
        }
    }
}

impl LibraryWatcherState {
    pub fn set_enabled(
        &self,
        enabled: bool,
        db: &Arc<Database>,
        lib_state: &Arc<AuthorizedLibraryState>,
        app: Option<AppHandle>,
    ) {
        if let Ok(mut guard) = self.enabled.lock() {
            *guard = enabled;
        }
        if enabled {
            self.restart(db, lib_state, app);
        } else {
            self.stop();
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.lock().map(|g| *g).unwrap_or(false)
    }

    pub fn stop(&self) {
        let worker = self.worker.lock().ok().and_then(|mut guard| guard.take());
        if let Some((flag, _)) = worker.as_ref() {
            flag.store(true, Ordering::Release);
        }
        if let Ok(mut guard) = self.watcher.lock() {
            *guard = None;
        }
        if let Some((_, worker)) = worker {
            let _ = worker.join();
        }
    }

    pub fn restart(
        &self,
        db: &Arc<Database>,
        lib_state: &Arc<AuthorizedLibraryState>,
        app: Option<AppHandle>,
    ) {
        if !self.is_enabled() {
            return;
        }

        self.stop();
        let folders = match list_music_folders(db) {
            Ok(f) => f,
            Err(_) => return,
        };

        let (tx, rx) = mpsc::channel::<notify::Result<Event>>();
        let Ok(mut watcher) = notify::recommended_watcher(tx) else {
            return;
        };

        let mut watched_roots: Vec<(i64, PathBuf)> = Vec::new();
        for folder in folders {
            if !folder.enabled {
                continue;
            }
            if let Ok(canonical) = lib_state.resolve_authorized_directory(&folder.path) {
                if watcher.watch(&canonical, RecursiveMode::Recursive).is_ok() {
                    watched_roots.push((folder.id, canonical));
                }
            }
        }

        if watched_roots.is_empty() {
            self.stop();
            return;
        }

        if let Ok(mut guard) = self.watcher.lock() {
            *guard = Some(watcher);
        }

        let db_clone = Arc::clone(db);
        let lib_clone = Arc::clone(lib_state);

        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_shutdown = Arc::clone(&shutdown);
        let worker = std::thread::spawn(move || {
            let mut pending_paths: HashSet<PathBuf> = HashSet::new();
            let mut last_event = Instant::now();

            while !worker_shutdown.load(Ordering::Acquire) {
                match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(Ok(event)) => match event.kind {
                        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
                            for p in event.paths {
                                if has_supported_extension(&p, SUPPORTED_AUDIO_EXTENSIONS) {
                                    pending_paths.insert(p);
                                }
                            }
                            last_event = Instant::now();
                        }
                        _ => {}
                    },
                    Ok(Err(_)) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if !pending_paths.is_empty()
                            && last_event.elapsed() >= Duration::from_millis(600)
                        {
                            let batch: Vec<PathBuf> = pending_paths.drain().collect();
                            let mut changed = false;

                            for path in batch {
                                if worker_shutdown.load(Ordering::Acquire) {
                                    break;
                                }
                                if path.exists() {
                                    if let Ok((_, canonical)) = lib_clone.resolve_authorized_track(
                                        None,
                                        Some(&path.to_string_lossy()),
                                    ) {
                                        if let Ok(meta) = std::fs::metadata(&canonical) {
                                            if meta.len() <= MAX_AUDIO_FILE_BYTES {
                                                let modified_at = meta
                                                    .modified()
                                                    .ok()
                                                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                                    .map(|d| d.as_millis() as i64)
                                                    .unwrap_or(0);
                                                let folder_id = watched_roots
                                                    .iter()
                                                    .find(|(_, root)| canonical.starts_with(root))
                                                    .map(|(id, _)| *id);
                                                if let Some(rec) = extract_track_metadata(
                                                    &canonical,
                                                    meta.len(),
                                                    modified_at,
                                                ) {
                                                    if upsert_scanned_track(
                                                        &db_clone, folder_id, &rec,
                                                    )
                                                    .is_ok()
                                                    {
                                                        changed = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    let _ =
                                        mark_path_unavailable(&db_clone, &path.to_string_lossy());
                                    changed = true;
                                }
                            }

                            if changed {
                                if let Some(ref handle) = app {
                                    let _ = handle.emit("library-updated", ());
                                }
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });
        if let Ok(mut guard) = self.worker.lock() {
            *guard = Some((shutdown, worker));
        }
    }
}
