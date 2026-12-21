# Aura (Vibe Engine) — Project Description

**Aura** is a local desktop music player built with **Tauri v2 (Rust)** and **React 19 + TypeScript (Vite)**. It combines a native Rust audio and filesystem backend with a frameless, customizable React UI featuring library management, synced lyrics, listening analytics, sleep timers, and an immersive full-screen player.

---

## 1. Tech Stack

### Frontend
- **Framework:** React 19 + TypeScript
- **Bundler:** Vite 7
- **Tauri APIs & Plugins:**
  - `@tauri-apps/api` (IPC `invoke`)
  - `@tauri-apps/plugin-dialog` (native folder/file picker)
  - `@tauri-apps/plugin-global-shortcut` (global media key bindings)
  - `@tauri-apps/plugin-opener`
- **Utilities:** `@material/material-color-utilities`
- **Styling:** Dynamic CSS custom properties (`--bg`, `--surface`, `--primary`, etc.) injected from React state + `src/App.css`.

### Backend (`src-tauri`)
- **Framework:** Tauri v2 (`tray-icon`, `image-ico`, `image-png`)
- **Audio Engine:** `rodio` (`0.22.2`) for cross-platform audio decoding and playback
- **Metadata & Artwork:** `lofty` (`0.24.0`) for reading audio tags, durations, embedded lyrics, and cover art
- **Filesystem Traversal:** `walkdir` (`2.5.0`)
- **Encoding & Imaging:** `base64` (`0.22.1`), `image` (`0.25`, JPEG/PNG)
- **Serialization:** `serde`, `serde_json`
- **Release Profile:** Configured in `src-tauri/Cargo.toml` with `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, and `strip = true`.

---

## 2. Architecture & Data Flow

Aura uses a **Tauri IPC architecture** where the React frontend manages UI state, queues, themes, and persistence, while the Rust backend handles audio output, disk scanning, tag parsing, and window/tray control.

- **Frameless Window:** `src-tauri/tauri.conf.json` sets `"decorations": false` (`1200x780`, minimum `900x580`). A custom `TitleBar` component (`src/components/TitleBar.tsx`) provides drag regions and invokes Rust commands (`minimize_window`, `maximize_window`, `close_window`, `toggle_fullscreen`).
- **Frontend-to-Backend Communication:** React calls Rust `#[tauri::command]` handlers via `invoke(...)`.
- **Persistence:** User state is stored in `localStorage` under keys such as:
  - `vibe_library` (scanned `Track[]` including `playCount` and `lastPlayed`)
  - `vibe_favorites` (liked track paths)
  - `vibe_scan_path` (selected music folder)
  - `vibe_active_tab` (last open navigation tab)
  - `aura_base_theme` (`dark` | `amoled` | `light`)
  - `aura_accent_color` (selected accent ID)
  - `aura_fade_duration` (audio fade duration in ms, default `280`)
  - `aura_user_profile` (profile name, bio, avatar color, joined date)
  - `aura_lyrics_v1_*` (cached lyrics, bounded to 200 tracks)

---

## 3. Core Subsystems

### Audio Engine (`src-tauri/src/audio.rs` & `src/App.tsx`)
- **Rust State:** `AudioState` wraps `rodio::Player` and `rodio::MixerDeviceSink` in `Mutex<Option<...>>`, initialized via `DeviceSinkBuilder::open_default_sink()`.
- **IPC Commands:**
  - `play_audio(path)` — stops the current track, opens and decodes the file with `rodio::Decoder::try_from`, appends it to the player, and starts playback (logging errors gracefully if a file is missing or unreadable).
  - `pause_audio`, `resume_audio`, `stop_audio` — playback state control.
  - `seek_to(position)` & `seek_by(offset)` — seeks to an absolute timestamp or relative offset using `player.try_seek(...)`.
  - `get_playback_position` — returns the current position in seconds (`f64`).
  - `set_volume(volume)` — adjusts `rodio` player volume (`0.0`–`1.0`).
  - `refresh_audio_device` — rebuilds the default OS audio sink while preserving the previous volume level.
- **Frontend Sync & Smooth Fading (`src/App.tsx`):**
  - Polls `get_playback_position` every `250ms` while playing (with a `1s` seek lock `isSeekingUntilRef` to prevent scrubber snapback after seeking).
  - Automatically triggers `playNext(true)` when `pos >= duration - 0.4`.
  - Implements `fadeAudio(fromVol, toVol, durationMs)` across 6 steps for smooth fade-in/fade-out on track switches, pause/resume, and sleep timer completion.

### Library Scanner, Metadata & Artwork (`src-tauri/src/scanner.rs` & `src/utils.ts`)
- **`scan_directory(path)`:** Recursively walks the target directory with `walkdir`, filtering for `mp3`, `flac`, `m4a`, `wav`, and `ogg` files. Uses `lofty::Probe` to extract `title`, `artist`, `album`, and `duration` (in seconds), returning a `Vec<TrackInfo>`.
- **Play Count Preservation:** When re-scanning in `App.tsx`, existing `playCount` and `lastPlayed` values are merged back by normalized file path so listening stats are preserved.
- **Album Artwork (`get_album_art` + `utils.ts`):** Artwork is loaded on demand rather than during the initial scan. Rust extracts the first embedded picture via `lofty` and encodes it as a `data:<mime>;base64,...` URI. On the frontend, `utils.ts` maintains a **250-entry in-memory LRU cache** (`artMemoryCache`) with negative caching (`null` for tracks without art) and in-flight request deduplication (`inFlightRequests`).

### Lyrics System (`src/lyricsService.ts`, `src/components/LyricsView.tsx`, `src-tauri/src/scanner.rs`)
- **Multi-Source Support:** Supports `embedded` lyrics (read via `lofty` in `scanner::get_lyrics`), `.lrc` `sidecar` files next to the audio file (`get_lyrics` / `save_lyrics_sidecar`), online `lrclib` lookup, user-`imported` lyrics, and `localStorage` `cache`.
- **LRC Parser (`parseLrc`):** Parses `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss]`, and `[offset:+-ms]` tags, handles multiple timestamps per line, merges dual-language lines sharing the same timestamp, computes per-line `end` timestamps, and falls back to untimed plain lyrics when no timestamps exist.

### Queue, Playback Modes & Sleep Timer (`src/App.tsx`)
- **Queue:** Supports "Play Next" (`insertNext`) and "Add to Queue" (`addToQueue`), plus removing items from the upcoming queue.
- **Shuffle & Repeat:** Supports `shuffle` (with a 50-track `playbackHistoryRef` stack for `playPrev`) and `repeat` modes (`off`, `one`, `all`).
- **Sleep Timer:** Two mutually exclusive modes:
  - **Time-based (`setSleepTimer(minutes)`):** Counts down every second and fades out + pauses when it hits `0`.
  - **Track-based (`setSleepTimerTracks(count)`):** Stops playback with a `1600ms` fade-out after *N* tracks finish naturally (ignoring `repeat: "one"` loops on the same track).

### Themes & Customization (`src/types.ts` & `src/components/Settings.tsx`)
- **Base Themes (`themePalettes`):** `dark` (deep slate `#0c0f14`), `amoled` (pure black `#000000`), and `light` (`#f4f6f9`).
- **Accent Colors (`ACCENT_COLORS`):** 7 presets — Cyan (`#00e5cc`), Neon Purple (`#a855f7`), Emerald (`#10b981`), Rose Pink (`#f43f5e`), Electric Blue (`#3b82f6`), Sunset Orange (`#f97316`), and Canary Gold (`#eab308`).

### System Tray, Shortcuts & OS Integration (`src-tauri/src/main.rs` & `tray.rs`)
- **System Tray:** Creates a tray icon with `"Show Player"` and `"Quit Vibe Engine"` menu items, restores/focuses the window on double-click, and exposes `send_app_to_tray` to hide the main window.
- **Global & Window Shortcuts (`src/App.tsx`):**
  - Registers global `MediaPlayPause`, `MediaNextTrack`, and `MediaPreviousTrack` shortcuts (falling back to `Alt+Shift+Space`, `Alt+Shift+Right`, `Alt+Shift+Left` if media key registration fails).
  - Window-level `F11` toggles the full-screen player + native fullscreen, and `Space` toggles play/pause when not typing in an input/textarea.
- **Reveal in Explorer (`show_in_explorer`):** Opens Windows File Explorer highlighting the track (`explorer /select, <path>`); currently a no-op on non-Windows targets.

---

## 4. UI Views & Components (`src/components/`)

| Component | Purpose |
| :--- | :--- |
| `TitleBar.tsx` | Custom frameless window header with drag region and minimize/maximize/fullscreen/close controls |
| `Sidebar.tsx` | Left navigation menu (tabs, sleep timer toggle/status, user profile trigger) |
| `MainContent.tsx` | Home dashboard view with quick sync, hero/now-playing context, and track lists |
| `Library.tsx` | Searchable, sortable library view (used for both All Tracks and Liked Songs/Favorites) |
| `GenresView.tsx` | Browse tracks grouped by genre |
| `ArtistsView.tsx` | Browse tracks grouped by artist |
| `AlbumsView.tsx` | Browse tracks grouped by album |
| `AnalyticsView.tsx` | Listening statistics: total plays, library hours, most-played songs, and top artists |
| `TopArtistsPanel.tsx` | Right-hand panel displaying current artwork, upcoming queue, trending artists, or `LyricsView` |
| `LyricsView.tsx` | Synced/plain lyrics viewer and sidecar/import controls |
| `PlayerDock.tsx` & `Seekbar.tsx` | Bottom playback bar with transport controls, seekbar, volume/mute, sleep timer, lyrics, and fullscreen toggles |
| `FullScreenPlayer.tsx` | Immersive full-screen playback view with artwork, controls, queue, and lyrics |
| `Settings.tsx` | Music folder selection/sync, base theme & accent color picker, and audio fade duration |
| `ProfileModal.tsx` | User profile editor (name, bio, avatar color) and personal library summary |
| `ContextMenu.tsx` | Right-click track menu (Play, Play Next, Add to Queue, Favorite, View Lyrics, Show in Explorer) |
| `Artwork.tsx` & `ActivityPanel.tsx` | Reusable album artwork renderer and activity display |

---

## 5. Project Structure

```text
Aura/
├── src/
│   ├── components/           # Modular React UI views & controls
│   ├── App.tsx               # Root state manager, audio fade/sync loops, shortcuts, routing
│   ├── App.css               # Global styles & glassmorphism/scrollbar rules
│   ├── lyricsService.ts      # LRC parser, multi-source lyrics resolver & cache
│   ├── types.ts              # Track, Lyrics, Theme, AccentColor & UserProfile types
│   ├── utils.ts              # Time/count formatters & 250-entry LRU artwork cache
│   └── main.tsx              # React DOM entry point
├── src-tauri/
│   ├── src/
│   │   ├── main.rs           # Tauri builder, tray setup, window & explorer commands
│   │   ├── audio.rs          # rodio AudioState & playback/seek/volume IPC commands
│   │   ├── scanner.rs        # walkdir + lofty scanner, Base64 artwork & lyrics I/O
│   │   ├── tray.rs           # send_app_to_tray helper command
│   │   └── lib.rs            # Library crate entry
│   ├── capabilities/         # Tauri v2 permission capabilities (default.json)
│   ├── Cargo.toml            # Rust dependencies & release profile
│   └── tauri.conf.json       # Window config, bundle targets & app metadata
├── package.json              # Node dependencies & Vite/Tauri scripts
└── vite.config.ts            # Vite configuration
```

---

## 6. Running & Building

```bash
# Install frontend dependencies
npm install

# Run in development mode (Vite + Tauri Rust backend)
npm run tauri dev

# Build production installer/binary
npm run tauri build
```
