import { invoke } from "@tauri-apps/api/core";
import {
    AnalyticsSummary,
    AudioDeviceInfo,
    AudioTechnicalInfo,
    DspConfig,
    EqPreset,
    GenreSummary,
    LegacyMigrationPayload,
    LibraryQuery,
    MigrationReport,
    MusicFolderRecord,
    PaginatedTracks,
    PlaylistEntry,
    PlaylistSummary,
    ScanProgressEvent,
    Track,
    TrackMetadataEdit,
    VisualizationFrame
} from "../types";
import { PlaybackStateSnapshot } from "../playbackController";

export const IPC_COMMANDS = {
    AUTHORIZE_MUSIC_DIRECTORY: "authorize_music_directory",
    GET_AUTHORIZED_DIRECTORIES: "get_authorized_directories",
    LIST_MUSIC_FOLDERS: "list_music_folders",
    REMOVE_MUSIC_FOLDER: "remove_music_folder",
    SCAN_DIRECTORY: "scan_directory",
    SCAN_ALL_FOLDERS: "scan_all_folders",
    CANCEL_SCAN: "cancel_scan",
    SET_AUTO_WATCH: "set_auto_watch",
    GET_AUTO_WATCH: "get_auto_watch",
    QUERY_TRACKS: "query_tracks",
    LIST_GENRES: "list_genres",
    GET_ALBUM_ART: "get_album_art",
    UPDATE_TRACK_METADATA: "update_track_metadata",
    CLEAR_ARTWORK_CACHE: "clear_artwork_cache",
    GET_LYRICS: "get_lyrics",
    SAVE_LYRICS_SIDECAR: "save_lyrics_sidecar",
    IMPORT_LYRICS_FILE: "import_lyrics_file",
    CREATE_PLAYLIST: "create_playlist",
    RENAME_PLAYLIST: "rename_playlist",
    DELETE_PLAYLIST: "delete_playlist",
    LIST_PLAYLISTS: "list_playlists",
    GET_PLAYLIST_TRACKS: "get_playlist_tracks",
    ADD_TRACK_TO_PLAYLIST: "add_track_to_playlist",
    REMOVE_PLAYLIST_ENTRY: "remove_playlist_entry",
    REORDER_PLAYLIST_TRACKS: "reorder_playlist_tracks",
    TOGGLE_FAVORITE: "toggle_favorite",
    LIST_FAVORITES: "list_favorites",
    GET_ANALYTICS_SUMMARY: "get_analytics_summary",
    CLEAR_LISTENING_HISTORY: "clear_listening_history",
    GET_SETTING: "get_setting",
    GET_ALL_SETTINGS: "get_all_settings",
    GET_CACHED_LYRICS: "get_cached_lyrics_db",
    SAVE_CACHED_LYRICS: "save_cached_lyrics_db",
    CLEAR_LYRICS_CACHE: "clear_lyrics_cache_db",
    COUNT_CACHED_LYRICS: "get_cached_lyrics_count_db",
    SET_LYRICS_OFFSET: "set_lyrics_offset_db",
    SET_SETTING: "set_setting",
    MIGRATE_LEGACY_DATA: "migrate_legacy_data",
    BACKUP_DATABASE: "backup_database",
    RESTORE_DATABASE: "restore_database",
    PLAY_AUDIO: "play_audio",
    QUEUE_NEXT_GAPLESS: "queue_next_gapless",
    CANCEL_GAPLESS: "cancel_gapless",
    CROSSFADE_TO_TRACK: "crossfade_to_track",
    PAUSE_AUDIO: "pause_audio",
    RESUME_AUDIO: "resume_audio",
    STOP_AUDIO: "stop_audio",
    SEEK_BY: "seek_by",
    SEEK_TO: "seek_to",
    GET_PLAYBACK_POSITION: "get_playback_position",
    GET_PLAYBACK_STATE: "get_playback_state",
    SET_VOLUME: "set_volume",
    REFRESH_AUDIO_DEVICE: "refresh_audio_device",
    LIST_AUDIO_DEVICES: "list_audio_devices",
    SELECT_AUDIO_DEVICE: "select_audio_device",
    HAS_NATIVE_MEDIA_CONTROLS: "has_native_media_controls",
    SHOW_IN_EXPLORER: "show_in_explorer",
    TOGGLE_FULLSCREEN: "toggle_fullscreen",
    SET_FULLSCREEN: "set_fullscreen",
    MINIMIZE_WINDOW: "minimize_window",
    MAXIMIZE_WINDOW: "maximize_window",
    CLOSE_WINDOW: "close_window",
    SEND_APP_TO_TRAY: "send_app_to_tray",
    GET_DEFAULT_MUSIC_DIRECTORY: "get_default_music_directory",
    SEND_DESKTOP_NOTIFICATION: "send_desktop_notification",
    GET_DSP_CONFIG: "get_dsp_config",
    UPDATE_DSP_CONFIG: "update_dsp_config",
    GET_EQ_PRESETS: "get_eq_presets",
    SAVE_CUSTOM_EQ_PRESET: "save_custom_eq_preset",
    RENAME_CUSTOM_EQ_PRESET: "rename_custom_eq_preset",
    DELETE_CUSTOM_EQ_PRESET: "delete_custom_eq_preset",
    GET_VISUALIZATION_FRAME: "get_visualization_frame",
    SET_VISUALIZER_ACTIVE: "set_visualizer_active",
    GET_TRACK_WAVEFORM: "get_track_waveform",
    GET_AUDIO_TECHNICAL_INFO: "get_audio_technical_info"
} as const;

export interface LocalLyricsPayload {
    lyrics: string;
    source: string;
}

export function formatIpcError(err: unknown): string {
    if (typeof err === "string") return err;
    if (
        err &&
        typeof err === "object" &&
        "message" in err &&
        typeof (err as { message: unknown }).message === "string"
    ) {
        return (err as { message: string }).message;
    }
    return String(err);
}

export const ipc = {
    // Library & Folders
    authorizeMusicDirectory: () =>
        invoke<string | null>(IPC_COMMANDS.AUTHORIZE_MUSIC_DIRECTORY),

    getAuthorizedDirectories: () =>
        invoke<string[]>(IPC_COMMANDS.GET_AUTHORIZED_DIRECTORIES),

    listMusicFolders: () =>
        invoke<MusicFolderRecord[]>(IPC_COMMANDS.LIST_MUSIC_FOLDERS),

    removeMusicFolder: (folderId: number) =>
        invoke<void>(IPC_COMMANDS.REMOVE_MUSIC_FOLDER, { folderId }),

    scanDirectory: (path: string) =>
        invoke<ScanProgressEvent>(IPC_COMMANDS.SCAN_DIRECTORY, { path }),

    scanAllFolders: () =>
        invoke<ScanProgressEvent[]>(IPC_COMMANDS.SCAN_ALL_FOLDERS),

    cancelScan: () =>
        invoke<void>(IPC_COMMANDS.CANCEL_SCAN),

    setAutoWatch: (enabled: boolean) =>
        invoke<void>(IPC_COMMANDS.SET_AUTO_WATCH, { enabled }),

    getAutoWatch: () =>
        invoke<boolean>(IPC_COMMANDS.GET_AUTO_WATCH),

    queryTracks: (query: LibraryQuery) =>
        invoke<PaginatedTracks>(IPC_COMMANDS.QUERY_TRACKS, { query }),

    listGenres: () =>
        invoke<GenreSummary[]>(IPC_COMMANDS.LIST_GENRES),

    getAlbumArt: (trackId: string | null, path: string | null, variant: "thumb" | "full" = "thumb") =>
        invoke<string | null>(IPC_COMMANDS.GET_ALBUM_ART, { trackId, path, variant }),

    updateTrackMetadata: (trackId: string, expectedFileSize: number, expectedModifiedAt: number, edit: TrackMetadataEdit) =>
        invoke<Track>(IPC_COMMANDS.UPDATE_TRACK_METADATA, { request: { track_id: trackId, expected_file_size: expectedFileSize, expected_modified_at: expectedModifiedAt, edit } }),

    clearArtworkCache: () =>
        invoke<number>(IPC_COMMANDS.CLEAR_ARTWORK_CACHE),

    // Lyrics
    getLyrics: (trackId: string | null, path: string) =>
        invoke<LocalLyricsPayload | null>(IPC_COMMANDS.GET_LYRICS, { trackId, path }),

    saveLyricsSidecar: (trackId: string | null, path: string, lyrics: string, overwrite: boolean) =>
        invoke<void>(IPC_COMMANDS.SAVE_LYRICS_SIDECAR, { trackId, path, lyrics, overwrite }),

    importLyricsFile: () =>
        invoke<string | null>(IPC_COMMANDS.IMPORT_LYRICS_FILE),

    // Playlists & Favorites
    createPlaylist: (name: string) =>
        invoke<PlaylistSummary>(IPC_COMMANDS.CREATE_PLAYLIST, { name }),

    renamePlaylist: (playlistId: number, newName: string) =>
        invoke<void>(IPC_COMMANDS.RENAME_PLAYLIST, { playlistId, newName }),

    deletePlaylist: (playlistId: number) =>
        invoke<void>(IPC_COMMANDS.DELETE_PLAYLIST, { playlistId }),

    listPlaylists: () =>
        invoke<PlaylistSummary[]>(IPC_COMMANDS.LIST_PLAYLISTS),

    getPlaylistTracks: (playlistId: number) =>
        invoke<PlaylistEntry[]>(IPC_COMMANDS.GET_PLAYLIST_TRACKS, { playlistId }),

    addTrackToPlaylist: (playlistId: number, trackId: string) =>
        invoke<number>(IPC_COMMANDS.ADD_TRACK_TO_PLAYLIST, { playlistId, trackId }),

    removePlaylistEntry: (playlistId: number, entryId: number) =>
        invoke<void>(IPC_COMMANDS.REMOVE_PLAYLIST_ENTRY, { playlistId, entryId }),

    reorderPlaylistTracks: (playlistId: number, orderedEntryIds: number[]) =>
        invoke<void>(IPC_COMMANDS.REORDER_PLAYLIST_TRACKS, { playlistId, orderedEntryIds }),

    toggleFavorite: (trackId: string) =>
        invoke<boolean>(IPC_COMMANDS.TOGGLE_FAVORITE, { trackId }),

    listFavorites: () =>
        invoke<Track[]>(IPC_COMMANDS.LIST_FAVORITES),

    // Analytics & History
    getAnalyticsSummary: (rangeDays: number | null = null) =>
        invoke<AnalyticsSummary>(IPC_COMMANDS.GET_ANALYTICS_SUMMARY, { rangeDays }),

    clearListeningHistory: () =>
        invoke<void>(IPC_COMMANDS.CLEAR_LISTENING_HISTORY),

    // Settings, Migration & Backup
    getAllSettings: () => invoke<Record<string, string>>(IPC_COMMANDS.GET_ALL_SETTINGS),
    getCachedLyrics: (trackId: string) => invoke<{ track_id: string; source: string; is_synced: boolean; raw_lrc: string | null; plain_lyrics: string | null; offset_ms: number } | null>(IPC_COMMANDS.GET_CACHED_LYRICS, { trackId }),
    saveCachedLyrics: (trackId: string, source: string, isSynced: boolean, rawLrc: string | null, plainLyrics: string | null) =>
        invoke<void>(IPC_COMMANDS.SAVE_CACHED_LYRICS, { trackId, source, isSynced, rawLrc, plainLyrics }),
    clearLyricsCache: () => invoke<number>(IPC_COMMANDS.CLEAR_LYRICS_CACHE),
    countCachedLyrics: () => invoke<number>(IPC_COMMANDS.COUNT_CACHED_LYRICS),
    setLyricsOffset: (trackId: string, offsetMs: number) => invoke<void>(IPC_COMMANDS.SET_LYRICS_OFFSET, { trackId, offsetMs }),
    getSetting: (key: string) =>
        invoke<string | null>(IPC_COMMANDS.GET_SETTING, { key }),

    setSetting: (key: string, value: string) =>
        invoke<void>(IPC_COMMANDS.SET_SETTING, { key, value }),

    migrateLegacyData: (payload: LegacyMigrationPayload) =>
        invoke<MigrationReport>(IPC_COMMANDS.MIGRATE_LEGACY_DATA, { payload }),

    backupDatabase: () => invoke<boolean>(IPC_COMMANDS.BACKUP_DATABASE),

    restoreDatabase: () => invoke<boolean>(IPC_COMMANDS.RESTORE_DATABASE),

    // Audio Engine
    playAudio: (trackId: string | null, path: string) =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.PLAY_AUDIO, { trackId, path }),

    queueNextGapless: (trackId: string | null, path: string, expectedSession: number, revision: number) =>
        invoke<boolean>(IPC_COMMANDS.QUEUE_NEXT_GAPLESS, { trackId, path, expectedSession, revision }),

    cancelGapless: (expectedSession: number, revision: number) =>
        invoke<void>(IPC_COMMANDS.CANCEL_GAPLESS, { expectedSession, revision }),

    crossfadeToTrack: (trackId: string | null, path: string, crossfadeSecs: number, expectedSession: number, revision: number) =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.CROSSFADE_TO_TRACK, {
            trackId,
            path,
            crossfadeSecs, expectedSession, revision
        }),

    pauseAudio: () =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.PAUSE_AUDIO),

    resumeAudio: () =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.RESUME_AUDIO),

    stopAudio: () =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.STOP_AUDIO),

    seekTo: (position: number) =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.SEEK_TO, { position }),

    seekBy: (offset: number) =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.SEEK_BY, { offset }),

    getPlaybackState: () =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.GET_PLAYBACK_STATE),

    setVolume: (volume: number) =>
        invoke<void>(IPC_COMMANDS.SET_VOLUME, { volume }),

    refreshAudioDevice: () =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.REFRESH_AUDIO_DEVICE),

    listAudioDevices: () =>
        invoke<AudioDeviceInfo[]>(IPC_COMMANDS.LIST_AUDIO_DEVICES),

    selectAudioDevice: (deviceId: string | null) =>
        invoke<PlaybackStateSnapshot>(IPC_COMMANDS.SELECT_AUDIO_DEVICE, { deviceId }),

    hasNativeMediaControls: () =>
        invoke<boolean>(IPC_COMMANDS.HAS_NATIVE_MEDIA_CONTROLS),

    // DSP, Equalizer, Visualization & Audio Info
    getDspConfig: () =>
        invoke<DspConfig>(IPC_COMMANDS.GET_DSP_CONFIG),

    updateDspConfig: (config: DspConfig) =>
        invoke<DspConfig>(IPC_COMMANDS.UPDATE_DSP_CONFIG, { config }),

    getEqPresets: () =>
        invoke<EqPreset[]>(IPC_COMMANDS.GET_EQ_PRESETS),

    saveCustomEqPreset: (name: string, gainsDb: number[], preampDb: number) =>
        invoke<EqPreset[]>(IPC_COMMANDS.SAVE_CUSTOM_EQ_PRESET, { name, gainsDb, preampDb }),

    renameCustomEqPreset: (oldName: string, newName: string) =>
        invoke<EqPreset[]>(IPC_COMMANDS.RENAME_CUSTOM_EQ_PRESET, { oldName, newName }),

    deleteCustomEqPreset: (name: string) =>
        invoke<EqPreset[]>(IPC_COMMANDS.DELETE_CUSTOM_EQ_PRESET, { name }),

    getVisualizationFrame: () =>
        invoke<VisualizationFrame>(IPC_COMMANDS.GET_VISUALIZATION_FRAME),

    setVisualizerActive: (active: boolean) =>
        invoke<void>(IPC_COMMANDS.SET_VISUALIZER_ACTIVE, { active }),

    getTrackWaveform: (trackId: string | null, path: string, bins: number = 160) =>
        invoke<number[]>(IPC_COMMANDS.GET_TRACK_WAVEFORM, { trackId, path, bins }),

    getAudioTechnicalInfo: () =>
        invoke<AudioTechnicalInfo>(IPC_COMMANDS.GET_AUDIO_TECHNICAL_INFO),

    // Window & OS
    showInExplorer: (trackId: string | null, path: string) =>
        invoke<void>(IPC_COMMANDS.SHOW_IN_EXPLORER, { trackId, path }),

    toggleFullscreen: () =>
        invoke<boolean>(IPC_COMMANDS.TOGGLE_FULLSCREEN),

    setFullscreen: (fullscreen: boolean) =>
        invoke<void>(IPC_COMMANDS.SET_FULLSCREEN, { fullscreen }),

    minimizeWindow: () =>
        invoke<void>(IPC_COMMANDS.MINIMIZE_WINDOW),

    maximizeWindow: () =>
        invoke<void>(IPC_COMMANDS.MAXIMIZE_WINDOW),

    closeWindow: () =>
        invoke<void>(IPC_COMMANDS.CLOSE_WINDOW),

    getDefaultMusicDirectory: () =>
        invoke<string | null>(IPC_COMMANDS.GET_DEFAULT_MUSIC_DIRECTORY),

    sendDesktopNotification: (title: string, body: string) =>
        invoke<void>(IPC_COMMANDS.SEND_DESKTOP_NOTIFICATION, { title, body })
};
