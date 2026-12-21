import { useEffect, useRef, useState } from "react";
import { Track } from "../types";
import { AdvanceReason } from "../playbackController";
import { formatTime } from "../utils";
import Seekbar from "./Seekbar";
import Artwork from "./Artwork";
import PlaybackControls from "./shared/PlaybackControls";
import VolumeControl from "./shared/VolumeControl";
import QueuePanel, { QueueActions, QueueIcon } from "./shared/QueuePanel";

interface PlayerDockProps extends QueueActions {
    currentTrack: Track | null;
    albumArt: string | null;
    isPlaying: boolean;
    progress: number;
    togglePause: () => void;
    playNext: (reason?: AdvanceReason) => void;
    playPrev: () => void;
    handleSeek: (position: number) => void;
    volume: number;
    handleVolumeChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
    toggleMute: () => void;
    shuffle: boolean;
    setShuffle: (value: boolean) => void;
    repeat: "off" | "one" | "all";
    setRepeat: (value: "off" | "one" | "all") => void;
    isFavorite: boolean;
    toggleFavorite: () => void;
    handleShowInExplorer?: () => void;
    sleepTimerRemaining: number | null;
    sleepTimerTracksRemaining: number | null;
    setSleepTimer: (minutes: number | null) => void;
    setSleepTimerTracks: (tracks: number | null) => void;
    showLyrics?: boolean;
    toggleLyrics?: () => void;
    isFullScreen?: boolean;
    toggleFullScreen?: () => void;
}

export default function PlayerDock({
    currentTrack,
    albumArt,
    isPlaying,
    progress,
    togglePause,
    playNext,
    playPrev,
    handleSeek,
    volume,
    handleVolumeChange,
    toggleMute,
    shuffle,
    setShuffle,
    repeat,
    setRepeat,
    isFavorite,
    toggleFavorite,
    handleShowInExplorer,
    sleepTimerRemaining,
    sleepTimerTracksRemaining,
    setSleepTimer,
    setSleepTimerTracks,
    showLyrics = false,
    toggleLyrics,
    isFullScreen = false,
    toggleFullScreen,
    queue, removeFromQueue, moveInQueue, clearQueue, playQueuedTrack
}: PlayerDockProps) {
    const [scrubDisplay, setScrubDisplay] = useState<{ isScrubbing: boolean; value: number; holdUntil: number }>({
        isScrubbing: false,
        value: 0,
        holdUntil: 0
    });
    const [showSleepMenu, setShowSleepMenu] = useState(false);
    const [showQueue, setShowQueue] = useState(false);
    const queueAnchor = useRef<HTMLDivElement>(null);
    useEffect(() => {
        if (!showQueue) return;
        const closeOutside = (event: MouseEvent) => {
            if (!queueAnchor.current?.contains(event.target as Node)) setShowQueue(false);
        };
        const closeOnEscape = (event: KeyboardEvent) => {
            if (event.key === "Escape") setShowQueue(false);
        };
        document.addEventListener("mousedown", closeOutside);
        document.addEventListener("keydown", closeOnEscape);
        return () => {
            document.removeEventListener("mousedown", closeOutside);
            document.removeEventListener("keydown", closeOnEscape);
        };
    }, [showQueue]);
    useEffect(() => {
        if (isFullScreen) setShowQueue(false);
    }, [isFullScreen]);
    const [sleepTimerTab, setSleepTimerTab] = useState<"time" | "tracks">("time");
    const [customMinutes, setCustomMinutes] = useState("");
    const [customTracks, setCustomTracks] = useState("");

    const duration = currentTrack?.duration || 0;
    const currentProgress = (scrubDisplay.isScrubbing || Date.now() < scrubDisplay.holdUntil)
        ? scrubDisplay.value
        : progress;

    const formatTimer = (secs: number) => {
        const m = Math.floor(secs / 60);
        const s = secs % 60;
        return `${m}:${s < 10 ? "0" : ""}${s}`;
    };

    return (
        <footer className="player-dock" style={{
            height: "90px",
            backgroundColor: "var(--now-playing-bg)",
            backdropFilter: "blur(24px)",
            borderTop: "1px solid var(--border)",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            padding: "0 20px",
            gap: "12px",
            flexShrink: 0,
            zIndex: 100,
            position: "relative"
        }}>
            {/* --- LEFT: TRACK INFO & COVER ART --- */}
            <div style={{ display: "flex", alignItems: "center", gap: "12px", flex: "1 1 240px", maxWidth: "280px", minWidth: 0 }}>
                <Artwork
                    src={albumArt}
                    alt={currentTrack?.title || "Album Art"}
                    width={52}
                    height={52}
                    borderRadius={12}
                    style={{ boxShadow: "0 6px 16px rgba(0,0,0,0.22)" }}
                    iconSize={22}
                />

                <div style={{ overflow: "hidden", flex: 1 }}>
                    <div style={{
                        fontSize: "0.92rem",
                        fontWeight: "700",
                        color: "var(--text-dark)",
                        whiteSpace: "nowrap",
                        overflow: "hidden",
                        textOverflow: "ellipsis"
                    }}>
                        {currentTrack?.title || "No Track Selected"}
                    </div>
                    <div style={{
                        fontSize: "0.78rem",
                        color: "var(--text-muted)",
                        whiteSpace: "nowrap",
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        marginTop: "2px"
                    }}>
                        {currentTrack?.artist || "Choose a song to start"}
                    </div>
                </div>

                {/* Favorite Heart Button */}
                <button
                    onClick={toggleFavorite}
                    title={isFavorite ? "Remove from Liked" : "Add to Liked"}
                    className="icon-btn"
                    style={{
                        padding: "6px",
                        color: isFavorite ? "var(--primary)" : "var(--text-muted)",
                        transform: isFavorite ? "scale(1.15)" : "scale(1)"
                    }}
                >
                    <svg viewBox="0 0 24 24" fill={isFavorite ? "currentColor" : "none"} stroke="currentColor" strokeWidth="2" width="20" height="20">
                        <path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"></path>
                    </svg>
                </button>
            </div>

            {/* --- CENTER: CONTROLS & WIDE PROPER SEEKBAR --- */}
            <div style={{
                display: "flex",
                flexDirection: "column",
                alignItems: "center",
                flex: "2 1 360px",
                minWidth: "330px",
                maxWidth: "640px",
                gap: "6px"
            }}>
                {/* Media Buttons */}
                <div className="dock-transport">
                    <PlaybackControls
                        isPlaying={isPlaying}
                        shuffle={shuffle}
                        setShuffle={setShuffle}
                        repeat={repeat}
                        setRepeat={setRepeat}
                        togglePause={togglePause}
                        playNext={playNext}
                        playPrev={playPrev}
                        variant="dock"
                    />
                    <div ref={queueAnchor} className="dock-queue-anchor">
                        <button
                            className="playback-mode-button"
                            title={`Queue (${queue.length})`}
                            aria-label={`Queue, ${queue.length} tracks`}
                            aria-expanded={showQueue}
                            aria-controls={showQueue ? "dock-queue" : undefined}
                            onClick={() => { setShowSleepMenu(false); setShowQueue(previous => !previous); }}
                        >
                            <QueueIcon />
                            <span>Queue</span>
                            {queue.length > 0 && <span className="queue-count">{queue.length}</span>}
                        </button>
                        {showQueue && <QueuePanel
                            id="dock-queue"
                            queue={queue}
                            removeFromQueue={removeFromQueue}
                            moveInQueue={moveInQueue}
                            clearQueue={clearQueue}
                            playQueuedTrack={playQueuedTrack}
                            onClose={() => setShowQueue(false)}
                        />}
                    </div>
                </div>

                {/* SEEKBAR ROW (PROPER POSITION) */}
                <div style={{ display: "flex", alignItems: "center", width: "100%", gap: "12px" }}>
                    <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", fontVariantNumeric: "tabular-nums", width: "36px", textAlign: "right" }}>
                        {formatTime(currentProgress)}
                    </span>
                    <Seekbar
                        progress={progress}
                        duration={duration}
                        onSeek={handleSeek}
                        disabled={!currentTrack || duration <= 0}
                        onScrubChange={(isScrubbing, value) => setScrubDisplay({
                            isScrubbing,
                            value,
                            holdUntil: isScrubbing ? Date.now() + 10000 : Date.now() + 1200
                        })}
                    />
                    <span style={{ fontSize: "0.72rem", color: "var(--text-muted)", fontVariantNumeric: "tabular-nums", width: "36px" }}>
                        {formatTime(duration)}
                    </span>
                </div>
            </div>

            {/* --- RIGHT: SLEEP TIMER, VOLUME & EXPLORER --- */}
            <div style={{ display: "flex", alignItems: "center", justifyContent: "flex-end", gap: "10px", flex: "0 0 auto" }}>
                {/* Sleep Timer Button with Popover */}
                <div style={{ position: "relative" }}>
                    <button
                        onClick={() => { setShowQueue(false); setShowSleepMenu(!showSleepMenu); }}
                        title={
                            sleepTimerTracksRemaining !== null
                                ? `Sleep Timer: ${sleepTimerTracksRemaining} ${sleepTimerTracksRemaining === 1 ? "track" : "tracks"} remaining`
                                : sleepTimerRemaining !== null
                                    ? `Sleep Timer: ${formatTimer(sleepTimerRemaining)} remaining`
                                    : "Set Sleep Timer"
                        }
                        className="icon-btn"
                        style={{
                            padding: "6px 10px",
                            borderRadius: "16px",
                            backgroundColor: (sleepTimerRemaining !== null || sleepTimerTracksRemaining !== null) ? "var(--primary-soft)" : "transparent",
                            color: (sleepTimerRemaining !== null || sleepTimerTracksRemaining !== null) ? "var(--primary)" : "var(--text-muted)",
                            border: (sleepTimerRemaining !== null || sleepTimerTracksRemaining !== null) ? "1px solid var(--border)" : "1px solid transparent",
                            fontSize: "0.75rem",
                            display: "flex",
                            alignItems: "center",
                            gap: "6px"
                        }}
                    >
                        {/* Crisp Clock / Sleep Timer SVG */}
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" width="15" height="15">
                            <circle cx="12" cy="12" r="10"></circle>
                            <polyline points="12 6 12 12 16 14"></polyline>
                        </svg>
                        {sleepTimerTracksRemaining !== null ? (
                            <span>{sleepTimerTracksRemaining} {sleepTimerTracksRemaining === 1 ? "track" : "tracks"}</span>
                        ) : sleepTimerRemaining !== null ? (
                            <span>{formatTimer(sleepTimerRemaining)}</span>
                        ) : null}
                    </button>

                    {/* Sleep Timer Dropdown Popover */}
                    {showSleepMenu && (
                        <div
                            className="glass-card"
                            style={{
                                position: "absolute",
                                bottom: "46px",
                                right: 0,
                                width: "220px",
                                padding: "12px",
                                borderRadius: "16px",
                                backgroundColor: "var(--surface-solid)",
                                boxShadow: "0 10px 30px rgba(0,0,0,0.35)",
                                display: "flex",
                                flexDirection: "column",
                                gap: "8px",
                                zIndex: 1000,
                                border: "1px solid var(--border)"
                            }}
                        >
                            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                                <span style={{ fontSize: "0.78rem", fontWeight: "700", color: "var(--text-dark)", padding: "0 2px" }}>
                                    Sleep Timer
                                </span>
                                {(sleepTimerRemaining !== null || sleepTimerTracksRemaining !== null) && (
                                    <span style={{ fontSize: "0.68rem", color: "var(--primary)", fontWeight: "600" }}>
                                        Active
                                    </span>
                                )}
                            </div>

                            {/* Mode Toggle Tabs (Time vs Tracks) */}
                            <div style={{
                                display: "flex",
                                backgroundColor: "var(--surface)",
                                borderRadius: "8px",
                                padding: "2px",
                                border: "1px solid var(--border)"
                            }}>
                                <button
                                    onClick={() => setSleepTimerTab("time")}
                                    style={{
                                        flex: 1,
                                        padding: "4px 8px",
                                        fontSize: "0.72rem",
                                        fontWeight: "700",
                                        borderRadius: "6px",
                                        backgroundColor: sleepTimerTab === "time" ? "var(--primary)" : "transparent",
                                        color: sleepTimerTab === "time" ? "#0c0f14" : "var(--text-muted)",
                                        border: "none",
                                        cursor: "pointer",
                                        transition: "all 0.15s ease"
                                    }}
                                >
                                    ⏱ Minutes
                                </button>
                                <button
                                    onClick={() => setSleepTimerTab("tracks")}
                                    style={{
                                        flex: 1,
                                        padding: "4px 8px",
                                        fontSize: "0.72rem",
                                        fontWeight: "700",
                                        borderRadius: "6px",
                                        backgroundColor: sleepTimerTab === "tracks" ? "var(--primary)" : "transparent",
                                        color: sleepTimerTab === "tracks" ? "#0c0f14" : "var(--text-muted)",
                                        border: "none",
                                        cursor: "pointer",
                                        transition: "all 0.15s ease"
                                    }}
                                >
                                    🎵 Tracks
                                </button>
                            </div>

                            {/* TAB 1: Minute Presets */}
                            {sleepTimerTab === "time" ? (
                                <>
                                    <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "6px" }}>
                                        {[15, 30, 45, 60].map(mins => (
                                            <button
                                                key={mins}
                                                onClick={() => {
                                                    setSleepTimer(mins);
                                                    setShowSleepMenu(false);
                                                }}
                                                style={{
                                                    padding: "6px 8px",
                                                    borderRadius: "8px",
                                                    textAlign: "center",
                                                    fontSize: "0.8rem",
                                                    color: "var(--text-dark)",
                                                    backgroundColor: "var(--surface)",
                                                    border: "1px solid var(--border)",
                                                    cursor: "pointer"
                                                }}
                                                onMouseOver={e => e.currentTarget.style.backgroundColor = "var(--surface-hover)"}
                                                onMouseOut={e => e.currentTarget.style.backgroundColor = "var(--surface)"}
                                            >
                                                {mins}m
                                            </button>
                                        ))}
                                    </div>

                                    {/* Custom Minutes Input */}
                                    <div style={{ display: "flex", gap: "6px", marginTop: "2px" }}>
                                        <input
                                            type="number"
                                            min="1"
                                            max="720"
                                            placeholder="Custom mins"
                                            value={customMinutes}
                                            onChange={e => setCustomMinutes(e.target.value)}
                                            style={{
                                                flex: 1,
                                                padding: "6px 8px",
                                                borderRadius: "8px",
                                                backgroundColor: "var(--surface)",
                                                color: "var(--text-dark)",
                                                border: "1px solid var(--border)",
                                                fontSize: "0.78rem",
                                                outline: "none"
                                            }}
                                        />
                                        <button
                                            onClick={() => {
                                                const mins = parseInt(customMinutes);
                                                if (mins > 0) {
                                                    setSleepTimer(mins);
                                                    setCustomMinutes("");
                                                    setShowSleepMenu(false);
                                                }
                                            }}
                                            style={{
                                                padding: "6px 10px",
                                                borderRadius: "8px",
                                                backgroundColor: "var(--primary)",
                                                color: "#0c0f14",
                                                fontWeight: "700",
                                                fontSize: "0.78rem",
                                                cursor: "pointer",
                                                border: "none"
                                            }}
                                        >
                                            Set
                                        </button>
                                    </div>
                                </>
                            ) : (
                                /* TAB 2: Stop After N Tracks Presets */
                                <>
                                    <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "6px" }}>
                                        {[
                                            { count: 1, label: "1 (This song)" },
                                            { count: 2, label: "2 Tracks" },
                                            { count: 3, label: "3 Tracks" },
                                            { count: 5, label: "5 Tracks" }
                                        ].map(item => (
                                            <button
                                                key={item.count}
                                                onClick={() => {
                                                    setSleepTimerTracks(item.count);
                                                    setShowSleepMenu(false);
                                                }}
                                                style={{
                                                    padding: "6px 6px",
                                                    borderRadius: "8px",
                                                    textAlign: "center",
                                                    fontSize: "0.75rem",
                                                    fontWeight: "600",
                                                    color: "var(--text-dark)",
                                                    backgroundColor: "var(--surface)",
                                                    border: "1px solid var(--border)",
                                                    cursor: "pointer",
                                                    whiteSpace: "nowrap",
                                                    overflow: "hidden",
                                                    textOverflow: "ellipsis"
                                                }}
                                                onMouseOver={e => e.currentTarget.style.backgroundColor = "var(--surface-hover)"}
                                                onMouseOut={e => e.currentTarget.style.backgroundColor = "var(--surface)"}
                                            >
                                                {item.label}
                                            </button>
                                        ))}
                                    </div>

                                    {/* Custom Tracks Input */}
                                    <div style={{ display: "flex", gap: "6px", marginTop: "2px" }}>
                                        <input
                                            type="number"
                                            min="1"
                                            max="99"
                                            placeholder="Custom tracks"
                                            value={customTracks}
                                            onChange={e => setCustomTracks(e.target.value)}
                                            style={{
                                                flex: 1,
                                                padding: "6px 8px",
                                                borderRadius: "8px",
                                                backgroundColor: "var(--surface)",
                                                color: "var(--text-dark)",
                                                border: "1px solid var(--border)",
                                                fontSize: "0.78rem",
                                                outline: "none"
                                            }}
                                        />
                                        <button
                                            onClick={() => {
                                                const count = parseInt(customTracks);
                                                if (count > 0) {
                                                    setSleepTimerTracks(count);
                                                    setCustomTracks("");
                                                    setShowSleepMenu(false);
                                                }
                                            }}
                                            style={{
                                                padding: "6px 10px",
                                                borderRadius: "8px",
                                                backgroundColor: "var(--primary)",
                                                color: "#0c0f14",
                                                fontWeight: "700",
                                                fontSize: "0.78rem",
                                                cursor: "pointer",
                                                border: "none"
                                            }}
                                        >
                                            Set
                                        </button>
                                    </div>
                                    <span style={{ fontSize: "0.68rem", color: "var(--text-muted)", opacity: 0.8, lineHeight: 1.3 }}>
                                        Current song counts as 1. Stops when songs end naturally.
                                    </span>
                                </>
                            )}

                            {/* Cancel / Reset Button */}
                            {(sleepTimerRemaining !== null || sleepTimerTracksRemaining !== null) && (
                                <button
                                    onClick={() => {
                                        setSleepTimer(null);
                                        setSleepTimerTracks(null);
                                        setShowSleepMenu(false);
                                    }}
                                    style={{
                                        padding: "6px 8px",
                                        borderRadius: "8px",
                                        textAlign: "center",
                                        fontSize: "0.78rem",
                                        fontWeight: "600",
                                        color: "#ef4444",
                                        cursor: "pointer",
                                        borderTop: "1px solid var(--border)",
                                        backgroundColor: "transparent",
                                        border: "none",
                                        marginTop: "4px"
                                    }}
                                >
                                    Cancel sleep timer
                                </button>
                            )}
                        </div>
                    )}
                </div>

                {/* Explorer */}
                {handleShowInExplorer && (
                    <button onClick={handleShowInExplorer} title="Show file in explorer" className="icon-btn">
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" width="16" height="16">
                            <path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path>
                            <polyline points="15 3 21 3 21 9"></polyline>
                            <line x1="10" y1="14" x2="21" y2="3"></line>
                        </svg>
                    </button>
                )}

                {/* Lyrics Button */}
                {toggleLyrics && (
                    <button
                        onClick={toggleLyrics}
                        title={showLyrics ? "Hide lyrics" : "Show lyrics"}
                        className="icon-btn"
                        style={{
                            color: showLyrics ? "var(--primary)" : "var(--text-muted)",
                            backgroundColor: showLyrics ? "var(--primary-soft)" : "transparent",
                            borderRadius: "8px",
                            padding: "6px",
                            transition: "all 0.18s ease"
                        }}
                    >
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" width="16" height="16">
                            <path d="M9 18V5l12-2v13"></path>
                            <circle cx="6" cy="18" r="3"></circle>
                            <circle cx="18" cy="16" r="3"></circle>
                            <line x1="3" y1="9" x2="9" y2="9"></line>
                            <line x1="3" y1="13" x2="7" y2="13"></line>
                        </svg>
                    </button>
                )}

                {/* Full Screen Player Button */}
                {toggleFullScreen && (
                    <button
                        onClick={toggleFullScreen}
                        title={isFullScreen ? "Exit full screen (Esc)" : "Full screen player (F11)"}
                        className="icon-btn"
                        style={{
                            color: isFullScreen ? "var(--primary)" : "var(--text-muted)",
                            backgroundColor: isFullScreen ? "var(--primary-soft)" : "transparent",
                            borderRadius: "8px",
                            padding: "6px",
                            transition: "all 0.18s ease"
                        }}
                    >
                        {isFullScreen ? (
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" width="16" height="16">
                                <path d="M8 3v3a2 2 0 0 1-2 2H3m18 0h-3a2 2 0 0 1-2-2V3m0 18v-3a2 2 0 0 1 2-2h3M3 16h3a2 2 0 0 1 2 2v3"></path>
                            </svg>
                        ) : (
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" width="16" height="16">
                                <path d="M15 3h6v6m0 6v6h-6M9 21H3v-6M3 9V3h6"></path>
                            </svg>
                        )}
                    </button>
                )}

                {/* Volume Slider Group */}
                <VolumeControl
                    volume={volume}
                    handleVolumeChange={handleVolumeChange}
                    toggleMute={toggleMute}
                    variant="dock"
                />
            </div>
        </footer>
    );
}
