import { useState, useEffect } from "react";
import { ipc, formatIpcError } from "../services/ipc";
import { AudioDeviceInfo, BaseTheme, AccentColor, ACCENT_COLORS, DspConfig, MusicFolderRecord, ReplayGainMode, ScanProgressEvent, Track } from "../types";
import EqualizerPanel from "./EqualizerPanel";
import { clearArtworkCache } from "../utils";
import {
    isOfflineModeEnabled,
    setOfflineModeEnabled,
    isLrclibFallbackEnabled,
    setLrclibFallbackEnabled,
    clearLyricsCache,
    getCachedLyricsCount
} from "../lyricsService";

interface SettingsProps {
    scanPath: string;
    setScanPath: (val: string) => void;
    musicFolders: MusicFolderRecord[];
    onAddFolder: () => Promise<string | null>;
    onRemoveFolder: (folderId: number) => Promise<void>;
    onCancelScan: () => Promise<void>;
    scanProgress: ScanProgressEvent | null;
    onRefreshLibrary: () => Promise<void>;
    isScanning: boolean;
    handleScan: () => void;
    baseTheme: BaseTheme;
    setBaseTheme: (theme: BaseTheme) => void;
    accentColor: AccentColor;
    setAccentColor: (accent: AccentColor) => void;
    fadeDuration: number;
    setFadeDuration: (ms: number) => void;
    tracks: Track[];
    onClearHistory: () => void;
    onRefreshDspConfig?: () => void;
    notify: (msg: string) => void;
}

export default function Settings({
    scanPath: _scanPath,
    setScanPath: _setScanPath,
    musicFolders,
    onAddFolder,
    onRemoveFolder,
    onCancelScan,
    scanProgress,
    onRefreshLibrary: _onRefreshLibrary,
    isScanning,
    handleScan,
    baseTheme,
    setBaseTheme,
    accentColor,
    setAccentColor,
    fadeDuration,
    setFadeDuration,
    tracks,
    onClearHistory,
    onRefreshDspConfig,
    notify
}: SettingsProps) {
    const [autoWatch, setAutoWatch] = useState(true);
    const [audioDevices, setAudioDevices] = useState<AudioDeviceInfo[]>([]);
    const [selectedDeviceId, setSelectedDeviceId] = useState<string>("default");
    const [dspConfig, setDspConfig] = useState<DspConfig>({
        eq: {
            enabled: false,
            preamp_db: 0,
            gains_db: new Array(10).fill(0),
            active_preset: "Flat"
        },
        replay_gain_mode: "disabled",
        gapless_enabled: true,
        crossfade_secs: 0,
        visualizer_active: false,
        visualizer_smoothing: 0.65,
        visualizer_sensitivity: 1.0
    });

    useEffect(() => {
        void ipc
            .getDspConfig()
            .then(setDspConfig)
            .catch(() => {});
    }, []);

    const handleUpdateDspConfig = (next: DspConfig) => {
        setDspConfig(next);
        void ipc
            .updateDspConfig(next)
            .then((updated) => {
                setDspConfig(updated);
                onRefreshDspConfig?.();
            })
            .catch((err) => notify(`DSP update error: ${formatIpcError(err)}`));
    };

    const handleResetDspDefaults = () => {
        const defaults: DspConfig = {
            eq: {
                enabled: false,
                preamp_db: 0,
                gains_db: new Array(10).fill(0),
                active_preset: "Flat"
            },
            replay_gain_mode: "disabled",
            gapless_enabled: true,
            crossfade_secs: 0,
            visualizer_active: false,
            visualizer_smoothing: 0.65,
            visualizer_sensitivity: 1.0
        };
        handleUpdateDspConfig(defaults);
        notify("Audio DSP settings reset to defaults.");
    };
    const [closeToTray, setCloseToTray] = useState(false);
    const [notifyTrackChange, setNotifyTrackChange] = useState(false);
    const [notifyTrackDetails, setNotifyTrackDetails] = useState(true);

    const loadAudioDevices = async () => {
        try {
            const list = await ipc.listAudioDevices();
            setAudioDevices(list);
        } catch (err) {
            console.warn("Could not list audio devices:", err);
        }
    };

    useEffect(() => {
        void ipc.getAutoWatch().then(setAutoWatch).catch(() => {});
        void loadAudioDevices();
        void ipc.getSetting("preferred_audio_device").then((v) => {
            if (v) setSelectedDeviceId(v);
        }).catch(() => {});
        void ipc.getSetting("close_to_tray").then((v) => {
            setCloseToTray(v === "true");
        }).catch(() => {});
        void ipc.getSetting("notify_track_change").then((v) => {
            setNotifyTrackChange(v === "true");
        }).catch(() => {});
        void ipc.getSetting("notify_track_details").then((v) => {
            setNotifyTrackDetails(v !== "false");
        }).catch(() => {});
    }, []);

    async function handleBrowse() {
        try {
            if (await onAddFolder()) {
                notify("Music folder authorized and added.");
            }
        } catch (error) {
            console.error("Failed to select/authorize music folder:", error);
            notify(`Could not authorize music folder: ${formatIpcError(error)}`);
        }
    }

    async function handleBackupDb() {
        try {
            if (await ipc.backupDatabase()) notify("Library database backed up successfully.");
        } catch (error) {
            notify(`Backup failed: ${formatIpcError(error)}`);
        }
    }

    async function handleRestoreDb() {
        try {
            if (await ipc.restoreDatabase()) notify("Database restored. Restarting Aura.");
        } catch (error) {
            notify(`Restore failed: ${formatIpcError(error)}`);
        }
    }

    const handleRefreshAudio = async () => {
        try {
            await ipc.refreshAudioDevice();
            notify("Audio output device refreshed successfully.");
        } catch (err) {
            notify(`Audio refresh error: ${formatIpcError(err)}`);
        }
    };

    const totalSeconds = tracks.reduce((acc, t) => acc + (t.duration || 0), 0);
    const totalHours = (totalSeconds / 3600).toFixed(1);
    const uniqueArtists = new Set(tracks.map(t => t.artist)).size;
    const uniqueAlbums = new Set(tracks.map(t => t.album)).size;

    const [offlineMode, setOfflineMode] = useState(() => isOfflineModeEnabled());
    const [lrclibEnabled, setLrclibEnabled] = useState(() => isLrclibFallbackEnabled());
    useEffect(() => {
        const syncPrivacy = () => { setOfflineMode(isOfflineModeEnabled()); setLrclibEnabled(isLrclibFallbackEnabled()); };
        window.addEventListener("aura-preferences-ready", syncPrivacy);
        return () => window.removeEventListener("aura-preferences-ready", syncPrivacy);
    }, []);
    const [cachedCount, setCachedCount] = useState(0);
    useEffect(() => { void getCachedLyricsCount().then(setCachedCount).catch(() => {}); }, []);
    const historyCount = tracks.filter(t => (t.playCount || 0) > 0 || t.lastPlayed).length;

    return (
        <main className="glass-panel" style={{
            flex: 1,
            display: "flex",
            flexDirection: "column",
            height: "100%",
            overflowY: "auto",
            padding: "28px 34px",
            borderRadius: "24px",
            gap: "24px"
        }}>
            <div>
                <h2 style={{ fontSize: "1.8rem", fontWeight: "800", color: "var(--text-dark)", margin: "0 0 4px 0" }}>
                    Preferences & Engine
                </h2>
                <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.85rem" }}>
                    Customize interface styling, audio transitions, and your music library.
                </p>
            </div>

            {/* 1. APPEARANCE & ACCENT COLOR CARD */}
            <div className="glass-card" style={{ padding: "22px", borderRadius: "18px", display: "flex", flexDirection: "column", gap: "18px" }}>
                <div>
                    <h3 style={{ margin: "0 0 4px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                        Theme & Color Accent
                    </h3>
                    <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.82rem" }}>
                        Select your base backdrop and your personalized accent color.
                    </p>
                </div>

                {/* Base Themes: Dark, AMOLED, Light */}
                <div>
                    <span style={{ fontSize: "0.78rem", fontWeight: "700", color: "var(--text-muted)", display: "block", marginBottom: "8px" }}>
                        Base Theme
                    </span>
                    <div style={{ display: "flex", gap: "12px" }}>
                        {[
                            {
                                id: "dark",
                                label: "Dark Slate",
                                icon: (
                                    <svg aria-hidden="true" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                                        <path d="M21 12.8A9 9 0 1 1 11.2 3 7 7 0 0 0 21 12.8Z" />
                                    </svg>
                                )
                            },
                            {
                                id: "amoled",
                                label: "AMOLED Black",
                                icon: (
                                    <svg aria-hidden="true" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
                                        <circle cx="12" cy="12" r="7" />
                                        <circle cx="12" cy="12" r="3" fill="currentColor" stroke="none" />
                                    </svg>
                                )
                            },
                            {
                                id: "light",
                                label: "Alabaster Light",
                                icon: (
                                    <svg aria-hidden="true" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
                                        <circle cx="12" cy="12" r="4" />
                                        <path d="M12 2v2.5M12 19.5V22M4.9 4.9l1.8 1.8M17.3 17.3l1.8 1.8M2 12h2.5M19.5 12H22M4.9 19.1l1.8-1.8M17.3 6.7l1.8-1.8" />
                                    </svg>
                                )
                            },
                        ].map(t => {
                            const isSelected = baseTheme === t.id;
                            return (
                                <button
                                    key={t.id}
                                    onClick={() => setBaseTheme(t.id as BaseTheme)}
                                    style={{
                                        padding: "10px 18px",
                                        borderRadius: "14px",
                                        backgroundColor: isSelected ? "var(--surface)" : "var(--surface-solid)",
                                        color: isSelected ? "var(--primary)" : "var(--text-dark)",
                                        border: isSelected ? "2px solid var(--primary)" : "1px solid var(--border)",
                                        fontWeight: isSelected ? "700" : "500",
                                        fontSize: "0.85rem",
                                        display: "flex",
                                        alignItems: "center",
                                        gap: "8px",
                                        cursor: "pointer",
                                        transition: "all 0.18s ease"
                                    }}
                                >
                                    <span style={{ display: "inline-flex", alignItems: "center", justifyContent: "center", width: "16px", height: "16px" }}>
                                        {t.icon}
                                    </span>
                                    <span>{t.label}</span>
                                </button>
                            );
                        })}
                    </div>
                </div>

                {/* Accent Color Chooser */}
                <div>
                    <span style={{ fontSize: "0.78rem", fontWeight: "700", color: "var(--text-muted)", display: "block", marginBottom: "8px" }}>
                        Accent Color (Changes Highlights & Buttons)
                    </span>
                    <div style={{ display: "flex", flexWrap: "wrap", gap: "12px", alignItems: "center" }}>
                        {ACCENT_COLORS.map(acc => {
                            const isSelected = accentColor.id === acc.id;
                            return (
                                <button
                                    key={acc.id}
                                    onClick={() => setAccentColor(acc)}
                                    style={{
                                        display: "flex",
                                        alignItems: "center",
                                        gap: "8px",
                                        padding: "8px 14px",
                                        borderRadius: "20px",
                                        backgroundColor: "var(--surface-solid)",
                                        border: isSelected ? `2px solid ${acc.primary}` : "1px solid var(--border)",
                                        color: "var(--text-dark)",
                                        fontSize: "0.82rem",
                                        fontWeight: isSelected ? "700" : "500",
                                        cursor: "pointer",
                                        transition: "all 0.15s ease"
                                    }}
                                >
                                    <div style={{
                                        width: "14px",
                                        height: "14px",
                                        borderRadius: "50%",
                                        backgroundColor: acc.primary
                                    }} />
                                    <span>{acc.name}</span>
                                </button>
                            );
                        })}
                    </div>
                </div>
            </div>

            {/* 2. AUDIO ENGINE & FADE DURATION */}
            <div className="glass-card" style={{ padding: "22px", borderRadius: "18px", display: "flex", flexDirection: "column", gap: "18px" }}>
                <div>
                    <h3 style={{ margin: "0 0 4px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                        Audio Engine & Transitions
                    </h3>
                    <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.82rem" }}>
                        Configure crossfades, volume fading, and device connections.
                    </p>
                </div>

                {/* Crossfade Selector */}
                <div>
                    <span style={{ fontSize: "0.78rem", fontWeight: "700", color: "var(--text-muted)", display: "block", marginBottom: "8px" }}>
                        Music Change Fade Duration
                    </span>
                    <div style={{ display: "flex", gap: "10px" }}>
                        {[
                            { label: "Instant (0ms)", value: 0 },
                            { label: "Fast (200ms)", value: 200 },
                            { label: "Smooth (350ms)", value: 350 },
                            { label: "Studio (600ms)", value: 600 },
                        ].map(f => {
                            const isSelected = fadeDuration === f.value;
                            return (
                                <button
                                    key={f.value}
                                    onClick={() => setFadeDuration(f.value)}
                                    style={{
                                        padding: "8px 16px",
                                        borderRadius: "12px",
                                        backgroundColor: isSelected ? "var(--primary)" : "var(--surface-solid)",
                                        color: isSelected ? "#0c0f14" : "var(--text-dark)",
                                        border: isSelected ? "none" : "1px solid var(--border)",
                                        fontWeight: isSelected ? "700" : "500",
                                        fontSize: "0.82rem",
                                        cursor: "pointer"
                                    }}
                                >
                                    {f.label}
                                </button>
                            );
                        })}
                    </div>
                </div>

                {/* Audio Output Device Selector */}
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingTop: "8px", borderTop: "1px solid var(--border)", gap: "12px" }}>
                    <div>
                        <span style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)", display: "block" }}>
                            Audio Output Device
                        </span>
                        <span style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                            Choose a specific output device or follow the system default.
                        </span>
                    </div>
                    <div style={{ display: "flex", gap: "8px", alignItems: "center" }}>
                        <select
                            value={selectedDeviceId}
                            onChange={async (e) => {
                                const val = e.target.value;
                                setSelectedDeviceId(val);
                                try {
                                    await ipc.selectAudioDevice(val === "default" ? null : val);
                                    await loadAudioDevices();
                                    notify("Audio output device updated.");
                                } catch (err) {
                                    notify(`Device switch failed: ${formatIpcError(err)}`);
                                }
                            }}
                            style={{
                                maxWidth: "240px",
                                padding: "8px 12px",
                                borderRadius: "12px",
                                backgroundColor: "var(--surface-solid)",
                                color: "var(--text-dark)",
                                border: "1px solid var(--border)",
                                fontSize: "0.82rem",
                                outline: "none",
                                cursor: "pointer"
                            }}
                        >
                            <option value="default">System Default</option>
                            {audioDevices.map((dev) => (
                                <option key={dev.id} value={dev.id}>
                                    {dev.name}{dev.is_default ? " (Default)" : ""}
                                </option>
                            ))}
                        </select>
                        <button
                            onClick={() => void handleRefreshAudio().then(loadAudioDevices)}
                            style={{
                                padding: "8px 14px",
                                borderRadius: "12px",
                                backgroundColor: "var(--surface-solid)",
                                color: "var(--text-dark)",
                                border: "1px solid var(--border)",
                                fontSize: "0.82rem",
                                fontWeight: "600",
                                cursor: "pointer"
                            }}
                        >
                            Refresh
                        </button>
                    </div>
                </div>

                {/* Desktop Integration: Close to Tray & Notifications */}
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingTop: "8px", borderTop: "1px solid var(--border)" }}>
                    <div>
                        <span style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)", display: "block" }}>
                            Close to System Tray
                        </span>
                        <span style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                            Keep Aura playing in the background when closing the main window.
                        </span>
                    </div>
                    <button
                        onClick={async () => {
                            const next = !closeToTray;
                            setCloseToTray(next);
                            await ipc.setSetting("close_to_tray", next ? "true" : "false").catch(() => {});
                            notify(next ? "Close to tray enabled." : "Close to tray disabled.");
                        }}
                        style={{
                            padding: "8px 16px",
                            borderRadius: "10px",
                            border: "none",
                            backgroundColor: closeToTray ? "var(--primary)" : "var(--surface-solid)",
                            color: closeToTray ? "#0c0f14" : "var(--text-muted)",
                            fontWeight: "700",
                            fontSize: "0.82rem",
                            cursor: "pointer"
                        }}
                    >
                        {closeToTray ? "Enabled" : "Disabled"}
                    </button>
                </div>

                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", paddingTop: "8px", borderTop: "1px solid var(--border)" }}>
                    <div>
                        <span style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)", display: "block" }}>
                            Track Change Notifications
                        </span>
                        <span style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                            Show a native desktop notification when a new track starts playing.
                        </span>
                    </div>
                    <div style={{ display: "flex", gap: "8px" }}>
                        {notifyTrackChange && (
                            <button
                                onClick={async () => {
                                    const next = !notifyTrackDetails;
                                    setNotifyTrackDetails(next);
                                    await ipc.setSetting("notify_track_details", next ? "true" : "false").catch(() => {});
                                }}
                                style={{
                                    padding: "8px 12px",
                                    borderRadius: "10px",
                                    border: "1px solid var(--border)",
                                    backgroundColor: "var(--surface-solid)",
                                    color: "var(--text-dark)",
                                    fontWeight: "600",
                                    fontSize: "0.78rem",
                                    cursor: "pointer"
                                }}
                            >
                                {notifyTrackDetails ? "Details: On" : "Details: Hidden"}
                            </button>
                        )}
                        <button
                            onClick={async () => {
                                const next = !notifyTrackChange;
                                setNotifyTrackChange(next);
                                await ipc.setSetting("notify_track_change", next ? "true" : "false").catch(() => {});
                                notify(next ? "Track change notifications enabled." : "Track change notifications disabled.");
                            }}
                            style={{
                                padding: "8px 16px",
                                borderRadius: "10px",
                                border: "none",
                                backgroundColor: notifyTrackChange ? "var(--primary)" : "var(--surface-solid)",
                                color: notifyTrackChange ? "#0c0f14" : "var(--text-muted)",
                                fontWeight: "700",
                                fontSize: "0.82rem",
                                cursor: "pointer"
                            }}
                        >
                            {notifyTrackChange ? "Enabled" : "Disabled"}
                        </button>
                    </div>
                </div>
            </div>

            {/* 3. LIBRARY MANAGEMENT & STATS */}
            <div className="glass-card" style={{ padding: "22px", borderRadius: "18px", display: "flex", flexDirection: "column", gap: "16px" }}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                        <h3 style={{ margin: "0 0 4px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                            Local Music Library
                        </h3>
                        <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.82rem" }}>
                            Manage authorized music folders. Removing a folder removes it from Aura without deleting files on disk.
                        </p>
                    </div>
                    <div style={{ display: "flex", gap: "8px" }}>
                        <button
                            onClick={handleBrowse}
                            style={{
                                padding: "9px 16px",
                                backgroundColor: "var(--surface-solid)",
                                color: "var(--text-dark)",
                                border: "1px solid var(--border)",
                                borderRadius: "12px",
                                fontSize: "0.84rem",
                                fontWeight: "600",
                                cursor: "pointer"
                            }}
                        >
                            + Add Folder
                        </button>
                        {isScanning ? (
                            <button
                                onClick={() => void onCancelScan()}
                                style={{
                                    padding: "9px 18px",
                                    backgroundColor: "#ef4444",
                                    color: "#ffffff",
                                    border: "none",
                                    borderRadius: "12px",
                                    fontSize: "0.84rem",
                                    fontWeight: "700",
                                    cursor: "pointer"
                                }}
                            >
                                Cancel Scan
                            </button>
                        ) : (
                            <button
                                onClick={handleScan}
                                style={{
                                    padding: "9px 20px",
                                    backgroundColor: "var(--primary)",
                                    color: "#0c0f14",
                                    border: "none",
                                    borderRadius: "12px",
                                    fontSize: "0.84rem",
                                    fontWeight: "700",
                                    cursor: "pointer"
                                }}
                            >
                                Sync Library
                            </button>
                        )}
                    </div>
                </div>

                {/* Authorized Folders List */}
                <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                    {musicFolders.length === 0 ? (
                        <div style={{ padding: "10px 14px", borderRadius: "12px", backgroundColor: "var(--surface)", fontSize: "0.82rem", color: "var(--text-muted)" }}>
                            No authorized folders yet. Click <strong>+ Add Folder</strong> to authorize a music directory.
                        </div>
                    ) : (
                        musicFolders.map((folder) => (
                            <div
                                key={folder.id}
                                style={{
                                    display: "flex",
                                    alignItems: "center",
                                    justifyContent: "space-between",
                                    padding: "10px 14px",
                                    borderRadius: "12px",
                                    backgroundColor: "var(--surface)"
                                }}
                            >
                                <div style={{ minWidth: 0 }}>
                                    <div style={{ fontSize: "0.84rem", fontWeight: "600", color: "var(--text-dark)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                                        {folder.path}
                                    </div>
                                    <div style={{ fontSize: "0.74rem", color: "var(--text-muted)" }}>
                                        {folder.track_count} available tracks
                                    </div>
                                </div>
                                <button
                                    onClick={() => {
                                        if (window.confirm(`Remove "${folder.path}" from Aura's library? Audio files on disk will NOT be deleted.`)) {
                                            void onRemoveFolder(folder.id);
                                        }
                                    }}
                                    style={{
                                        padding: "6px 12px",
                                        borderRadius: "8px",
                                        border: "1px solid var(--border)",
                                        backgroundColor: "var(--surface-solid)",
                                        color: "#f87171",
                                        fontSize: "0.78rem",
                                        fontWeight: "600",
                                        cursor: "pointer"
                                    }}
                                >
                                    Remove
                                </button>
                            </div>
                        ))
                    )}
                </div>

                {isScanning && scanProgress && (
                    <div style={{ fontSize: "0.78rem", color: "var(--primary)", fontWeight: "600" }}>
                        Scanned {scanProgress.scanned} files ({scanProgress.added} added, {scanProgress.updated} updated, {scanProgress.unchanged} unchanged)...
                    </div>
                )}

                {/* Auto-watch + Backup/Restore */}
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "12px", borderRadius: "12px", backgroundColor: "var(--surface)" }}>
                    <div>
                        <div style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)" }}>
                            Automatic Folder Monitoring
                        </div>
                        <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: "2px" }}>
                            Watch authorized music folders for added, modified, or removed audio files.
                        </div>
                    </div>
                    <button
                        onClick={async () => {
                            const next = !autoWatch;
                            try {
                                await ipc.setAutoWatch(next);
                                setAutoWatch(next);
                                notify(next ? "Automatic library watching enabled." : "Automatic library watching disabled.");
                            } catch (err) {
                                notify(`Could not update watcher: ${formatIpcError(err)}`);
                            }
                        }}
                        style={{
                            padding: "8px 18px",
                            borderRadius: "10px",
                            border: "none",
                            backgroundColor: autoWatch ? "var(--primary)" : "var(--surface-solid)",
                            color: autoWatch ? "#0c0f14" : "var(--text-muted)",
                            fontWeight: "700",
                            fontSize: "0.82rem",
                            cursor: "pointer"
                        }}
                    >
                        {autoWatch ? "Enabled" : "Disabled"}
                    </button>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "12px", borderRadius: "12px", backgroundColor: "var(--surface)" }}>
                    <div>
                        <div style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)" }}>
                            Database Backup & Recovery
                        </div>
                        <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: "2px" }}>
                            Back up or restore playlists, favorites, listening history, and settings (audio files excluded).
                        </div>
                    </div>
                    <div style={{ display: "flex", gap: "8px" }}>
                        <button
                            onClick={async () => {
                                try {
                                    const removed = await ipc.clearArtworkCache();
                                    clearArtworkCache();
                                    notify(`Cleared ${removed} cached artwork thumbnails.`);
                                } catch (err) {
                                    notify(`Could not clear artwork cache: ${formatIpcError(err)}`);
                                }
                            }}
                            style={{
                                padding: "8px 14px",
                                borderRadius: "10px",
                                border: "1px solid var(--border)",
                                backgroundColor: "var(--surface-solid)",
                                color: "var(--text-dark)",
                                fontWeight: "600",
                                fontSize: "0.8rem",
                                cursor: "pointer"
                            }}
                        >
                            Clear Art Cache
                        </button>
                        <button
                            onClick={() => void handleBackupDb()}
                            style={{
                                padding: "8px 14px",
                                borderRadius: "10px",
                                border: "1px solid var(--border)",
                                backgroundColor: "var(--surface-solid)",
                                color: "var(--text-dark)",
                                fontWeight: "600",
                                fontSize: "0.8rem",
                                cursor: "pointer"
                            }}
                        >
                            Backup DB
                        </button>
                        <button
                            onClick={() => void handleRestoreDb()}
                            style={{
                                padding: "8px 14px",
                                borderRadius: "10px",
                                border: "1px solid var(--border)",
                                backgroundColor: "var(--surface-solid)",
                                color: "var(--text-dark)",
                                fontWeight: "600",
                                fontSize: "0.8rem",
                                cursor: "pointer"
                            }}
                        >
                            Restore DB
                        </button>
                    </div>
                </div>

                {/* Library Stats Grid */}
                <div style={{
                    display: "grid",
                    gridTemplateColumns: "repeat(4, 1fr)",
                    gap: "10px",
                    paddingTop: "12px",
                    borderTop: "1px solid var(--border)"
                }}>
                    <div style={{ padding: "8px", borderRadius: "10px", backgroundColor: "var(--surface)", textAlign: "center" }}>
                        <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", display: "block" }}>Tracks</span>
                        <strong style={{ fontSize: "1.1rem", color: "var(--text-dark)" }}>{tracks.length}</strong>
                    </div>
                    <div style={{ padding: "8px", borderRadius: "10px", backgroundColor: "var(--surface)", textAlign: "center" }}>
                        <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", display: "block" }}>Artists</span>
                        <strong style={{ fontSize: "1.1rem", color: "var(--text-dark)" }}>{uniqueArtists}</strong>
                    </div>
                    <div style={{ padding: "8px", borderRadius: "10px", backgroundColor: "var(--surface)", textAlign: "center" }}>
                        <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", display: "block" }}>Albums</span>
                        <strong style={{ fontSize: "1.1rem", color: "var(--text-dark)" }}>{uniqueAlbums}</strong>
                    </div>
                    <div style={{ padding: "8px", borderRadius: "10px", backgroundColor: "var(--surface)", textAlign: "center" }}>
                        <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", display: "block" }}>Total Hours</span>
                        <strong style={{ fontSize: "1.1rem", color: "var(--text-dark)" }}>{totalHours} hrs</strong>
                    </div>
                </div>
            </div>

            {/* 4. PRIVACY & NETWORK CARD */}
            <div className="glass-card" style={{ padding: "22px", borderRadius: "18px", display: "flex", flexDirection: "column", gap: "16px" }}>
                <div>
                    <h3 style={{ margin: "0 0 4px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                        Privacy & Network
                    </h3>
                    <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.82rem" }}>
                        Aura prioritizes offline playback and stores all library and listening data locally. No telemetry or analytics are collected.
                    </p>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "12px", borderRadius: "12px", backgroundColor: "var(--surface)" }}>
                    <div>
                        <div style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)" }}>
                            Offline-Only Mode
                        </div>
                        <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: "2px" }}>
                            Disable outbound lyrics lookup requests. Local playback, artwork, embedded tags, and sidecar .lrc files continue working offline.
                        </div>
                    </div>
                    <button
                        onClick={() => {
                            const next = !offlineMode;
                            setOfflineMode(next);
                            setOfflineModeEnabled(next);
                            notify(next ? "Offline-only mode enabled. Online lyrics lookup blocked." : "Offline-only mode disabled.");
                        }}
                        style={{
                            padding: "8px 18px",
                            borderRadius: "10px",
                            border: "none",
                            backgroundColor: offlineMode ? "var(--primary)" : "var(--surface-solid)",
                            color: offlineMode ? "#0c0f14" : "var(--text-muted)",
                            fontWeight: "700",
                            fontSize: "0.82rem",
                            cursor: "pointer",
                            transition: "all 0.2s ease"
                        }}
                    >
                        {offlineMode ? "Enabled" : "Disabled"}
                    </button>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "12px", borderRadius: "12px", backgroundColor: "var(--surface)", opacity: offlineMode ? 0.65 : 1 }}>
                    <div style={{ paddingRight: "14px" }}>
                        <div style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)" }}>
                            Online Lyrics Lookup (LRCLIB)
                        </div>
                        <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: "2px" }}>
                            Opt-in: when local lyrics are missing, query <code style={{ fontSize: "0.75rem" }}>lrclib.net</code> using only track title, artist, album, and duration. Local file paths and audio files are never transmitted.
                        </div>
                    </div>
                    <button
                        disabled={offlineMode}
                        onClick={() => {
                            const next = !lrclibEnabled;
                            setLrclibEnabled(next);
                            setLrclibFallbackEnabled(next);
                            notify(next ? "Online LRCLIB lyrics lookup enabled." : "Online LRCLIB lyrics lookup disabled.");
                        }}
                        style={{
                            padding: "8px 18px",
                            borderRadius: "10px",
                            border: "none",
                            backgroundColor: !offlineMode && lrclibEnabled ? "var(--primary)" : "var(--surface-solid)",
                            color: !offlineMode && lrclibEnabled ? "#0c0f14" : "var(--text-muted)",
                            fontWeight: "700",
                            fontSize: "0.82rem",
                            cursor: offlineMode ? "not-allowed" : "pointer",
                            transition: "all 0.2s ease",
                            flexShrink: 0
                        }}
                    >
                        {offlineMode ? "Blocked" : lrclibEnabled ? "Enabled" : "Disabled"}
                    </button>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "12px", borderRadius: "12px", backgroundColor: "var(--surface)" }}>
                    <div>
                        <div style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)" }}>
                            Lyrics Cache
                        </div>
                        <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: "2px" }}>
                            Currently cached offline: <strong style={{ color: "var(--text-dark)" }}>{cachedCount}</strong> songs
                        </div>
                    </div>
                    <button
                        onClick={async () => {
                            try { const cleared = await clearLyricsCache(); setCachedCount(0); notify(`Cleared ${cleared} cached lyrics entries.`); }
                            catch (err) { notify(`Could not clear lyrics cache: ${formatIpcError(err)}`); }
                        }}
                        disabled={cachedCount === 0}
                        style={{
                            padding: "8px 16px",
                            borderRadius: "10px",
                            border: "1px solid var(--border)",
                            backgroundColor: "var(--surface-solid)",
                            color: cachedCount === 0 ? "var(--text-muted)" : "#f87171",
                            fontWeight: "600",
                            fontSize: "0.82rem",
                            cursor: cachedCount === 0 ? "default" : "pointer",
                            opacity: cachedCount === 0 ? 0.5 : 1
                        }}
                    >
                        Clear Cache
                    </button>
                </div>

                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", padding: "12px", borderRadius: "12px", backgroundColor: "var(--surface)" }}>
                    <div>
                        <div style={{ fontSize: "0.88rem", fontWeight: "600", color: "var(--text-dark)" }}>
                            Listening History
                        </div>
                        <div style={{ fontSize: "0.78rem", color: "var(--text-muted)", marginTop: "2px" }}>
                            Tracks with play counts or timestamps: <strong style={{ color: "var(--text-dark)" }}>{historyCount}</strong>
                        </div>
                    </div>
                    <button
                        onClick={() => {
                            if (window.confirm("Clear all listening history (play counts and last-played timestamps)?")) {
                                onClearHistory();
                                notify("Listening history cleared.");
                            }
                        }}
                        disabled={historyCount === 0}
                        style={{
                            padding: "8px 16px",
                            borderRadius: "10px",
                            border: "1px solid var(--border)",
                            backgroundColor: "var(--surface-solid)",
                            color: historyCount === 0 ? "var(--text-muted)" : "#f87171",
                            fontWeight: "600",
                            fontSize: "0.82rem",
                            cursor: historyCount === 0 ? "default" : "pointer",
                            opacity: historyCount === 0 ? 0.5 : 1
                        }}
                    >
                        Clear History
                    </button>
                </div>
            </div>

            {/* 4B. EQUALIZER & ADVANCED AUDIO DSP */}
            <EqualizerPanel
                dspConfig={dspConfig}
                onUpdateConfig={handleUpdateDspConfig}
                notify={notify}
            />

            <div className="glass-card" style={{ padding: "22px", borderRadius: "18px", display: "flex", flexDirection: "column", gap: "16px" }}>
                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                        <h3 style={{ margin: "0 0 4px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                            Loudness, Transitions & Visualization
                        </h3>
                        <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.82rem" }}>
                            Configure ReplayGain normalization, gapless playback, true crossfading, and spectrum sensitivity.
                        </p>
                    </div>
                    <button
                        onClick={handleResetDspDefaults}
                        style={{
                            padding: "7px 12px",
                            borderRadius: "10px",
                            border: "1px solid var(--border)",
                            backgroundColor: "var(--surface)",
                            color: "var(--text-dark)",
                            fontSize: "0.78rem",
                            fontWeight: "600",
                            cursor: "pointer"
                        }}
                    >
                        Reset DSP Defaults
                    </button>
                </div>

                <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fit, minmax(220px, 1fr))", gap: "14px" }}>
                    <label style={{ display: "flex", flexDirection: "column", gap: "6px", fontSize: "0.82rem", color: "var(--text-dark)" }}>
                        <span style={{ fontWeight: 600 }}>ReplayGain Normalization</span>
                        <select
                            value={dspConfig.replay_gain_mode}
                            onChange={(e) =>
                                handleUpdateDspConfig({
                                    ...dspConfig,
                                    replay_gain_mode: e.target.value as ReplayGainMode
                                })
                            }
                            style={{
                                padding: "8px 10px",
                                borderRadius: "10px",
                                border: "1px solid var(--border)",
                                backgroundColor: "var(--surface)",
                                color: "var(--text-dark)"
                            }}
                        >
                            <option value="disabled">Disabled</option>
                            <option value="track">Track Gain (Uniform Loudness)</option>
                            <option value="album">Album Gain (Preserve Dynamics)</option>
                        </select>
                    </label>

                    <label style={{ display: "flex", flexDirection: "column", gap: "6px", fontSize: "0.82rem", color: "var(--text-dark)" }}>
                        <span style={{ fontWeight: 600 }}>
                            True Crossfade ({dspConfig.crossfade_secs === 0 ? "Off" : `${dspConfig.crossfade_secs.toFixed(1)} s`})
                        </span>
                        <input
                            type="range"
                            min={0}
                            max={12}
                            step={0.5}
                            value={dspConfig.crossfade_secs}
                            onChange={(e) =>
                                handleUpdateDspConfig({
                                    ...dspConfig,
                                    crossfade_secs: Number(e.target.value)
                                })
                            }
                            style={{ accentColor: "var(--primary)" }}
                        />
                    </label>

                    <label style={{ display: "flex", alignItems: "center", gap: "10px", fontSize: "0.84rem", color: "var(--text-dark)", cursor: "pointer" }}>
                        <input
                            type="checkbox"
                            checked={dspConfig.gapless_enabled}
                            onChange={(e) =>
                                handleUpdateDspConfig({
                                    ...dspConfig,
                                    gapless_enabled: e.target.checked
                                })
                            }
                            style={{ accentColor: "var(--primary)", width: "16px", height: "16px" }}
                        />
                        <span>Gapless Playback (when crossfade is 0s)</span>
                    </label>

                    <label style={{ display: "flex", flexDirection: "column", gap: "6px", fontSize: "0.82rem", color: "var(--text-dark)" }}>
                        <span style={{ fontWeight: 600 }}>
                            Visualizer Sensitivity ({dspConfig.visualizer_sensitivity.toFixed(2)}x)
                        </span>
                        <input
                            type="range"
                            min={0.5}
                            max={2.5}
                            step={0.1}
                            value={dspConfig.visualizer_sensitivity}
                            onChange={(e) =>
                                handleUpdateDspConfig({
                                    ...dspConfig,
                                    visualizer_sensitivity: Number(e.target.value)
                                })
                            }
                            style={{ accentColor: "var(--primary)" }}
                        />
                    </label>
                </div>
            </div>

            {/* 5. KEYBOARD SHORTCUTS REFERENCE */}
            <div className="glass-card" style={{ padding: "22px", borderRadius: "18px" }}>
                <h3 style={{ margin: "0 0 10px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                    Keyboard Shortcuts
                </h3>
                <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "10px", fontSize: "0.82rem" }}>
                    <div style={{ display: "flex", justifyContent: "space-between", padding: "6px 0", borderBottom: "1px solid var(--border)" }}>
                        <span style={{ color: "var(--text-muted)" }}>Play / Pause</span>
                        <kbd style={{ padding: "2px 8px", borderRadius: "6px", backgroundColor: "var(--surface)", color: "var(--text-dark)" }}>Space</kbd>
                    </div>
                    <div style={{ display: "flex", justifyContent: "space-between", padding: "6px 0", borderBottom: "1px solid var(--border)" }}>
                        <span style={{ color: "var(--text-muted)" }}>Next Track</span>
                        <kbd style={{ padding: "2px 8px", borderRadius: "6px", backgroundColor: "var(--surface)", color: "var(--text-dark)" }}>Alt + Shift + →</kbd>
                    </div>
                    <div style={{ display: "flex", justifyContent: "space-between", padding: "6px 0", borderBottom: "1px solid var(--border)" }}>
                        <span style={{ color: "var(--text-muted)" }}>Previous Track</span>
                        <kbd style={{ padding: "2px 8px", borderRadius: "6px", backgroundColor: "var(--surface)", color: "var(--text-dark)" }}>Alt + Shift + ←</kbd>
                    </div>
                    <div style={{ display: "flex", justifyContent: "space-between", padding: "6px 0", borderBottom: "1px solid var(--border)" }}>
                        <span style={{ color: "var(--text-muted)" }}>Full Screen Player</span>
                        <kbd style={{ padding: "2px 8px", borderRadius: "6px", backgroundColor: "var(--surface)", color: "var(--text-dark)" }}>F11 / Esc</kbd>
                    </div>
                </div>
            </div>
        </main>
    );
}
