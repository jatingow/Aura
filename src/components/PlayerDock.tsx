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
    onOpenPlaybackSettings?: () => void;
}

type DockPopover = "queue" | "sleep" | "volume" | "more" | null;

export default function PlayerDock({
    currentTrack, albumArt, isPlaying, progress, togglePause, playNext, playPrev, handleSeek,
    volume, handleVolumeChange, toggleMute, shuffle, setShuffle, repeat, setRepeat,
    isFavorite, toggleFavorite, handleShowInExplorer, sleepTimerRemaining, sleepTimerTracksRemaining,
    setSleepTimer, setSleepTimerTracks, showLyrics = false, toggleLyrics,
    isFullScreen = false, toggleFullScreen, onOpenPlaybackSettings,
    queue, removeFromQueue, moveInQueue, clearQueue, playQueuedTrack
}: PlayerDockProps) {
    const [popover, setPopover] = useState<DockPopover>(null);
    const [timerTab, setTimerTab] = useState<"time" | "tracks">("time");
    const [customTimer, setCustomTimer] = useState("");
    const [scrubDisplay, setScrubDisplay] = useState({ isScrubbing: false, value: 0, holdUntil: 0 });
    const dockRef = useRef<HTMLElement>(null);
    const duration = currentTrack?.duration || 0;
    const currentProgress = (scrubDisplay.isScrubbing || Date.now() < scrubDisplay.holdUntil) ? scrubDisplay.value : progress;
    const timerActive = sleepTimerRemaining !== null || sleepTimerTracksRemaining !== null;
    const timerLabel = sleepTimerTracksRemaining !== null
        ? `${sleepTimerTracksRemaining} ${sleepTimerTracksRemaining === 1 ? "track" : "tracks"}`
        : sleepTimerRemaining !== null ? formatTime(sleepTimerRemaining) : null;

    useEffect(() => {
        if (!popover) return;
        const outside = (event: MouseEvent) => {
            if (!dockRef.current?.contains(event.target as Node)) setPopover(null);
        };
        const escape = (event: KeyboardEvent) => { if (event.key === "Escape") setPopover(null); };
        document.addEventListener("mousedown", outside);
        document.addEventListener("keydown", escape);
        return () => {
            document.removeEventListener("mousedown", outside);
            document.removeEventListener("keydown", escape);
        };
    }, [popover]);
    useEffect(() => { if (isFullScreen) setPopover(null); }, [isFullScreen]);
    useEffect(() => { setScrubDisplay({ isScrubbing: false, value: 0, holdUntil: 0 }); }, [currentTrack?.path]);

    const toggle = (name: DockPopover) => setPopover(previous => previous === name ? null : name);
    const applyTimer = (value: number) => {
        if (!Number.isInteger(value) || value < 1 || value > (timerTab === "time" ? 1440 : 99)) return;
        if (timerTab === "time") setSleepTimer(value);
        else setSleepTimerTracks(value);
        setCustomTimer("");
        setPopover(null);
    };

    return (
        <footer ref={dockRef} className="player-dock player-dock--floating" aria-label="Music player">
            <div className="dock-main">
                <PlaybackControls isPlaying={isPlaying} shuffle={shuffle} setShuffle={setShuffle} repeat={repeat} setRepeat={setRepeat} togglePause={togglePause} playNext={playNext} playPrev={playPrev} variant="dock" />
                <div className="dock-track">
                    <button type="button" className="dock-cover-button" onClick={toggleFullScreen} disabled={!toggleFullScreen} title="Open full screen player" aria-label="Open full screen player">
                        <Artwork src={albumArt} alt={currentTrack?.title || "No track playing"} width={38} height={38} borderRadius={7} iconSize={20} />
                        {!!toggleFullScreen && <span className="dock-cover-overlay"><svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round"><path d="M14 4h6v6M10 20H4v-6M20 4l-6 6M4 20l6-6"/></svg></span>}
                    </button>
                    <div className="dock-track-details">
                        <strong title={currentTrack?.title}>{currentTrack?.title || "No track selected"}</strong>
                        <span title={currentTrack ? `${currentTrack.artist} — ${currentTrack.album}` : undefined}>{currentTrack ? `${currentTrack.artist} · ${currentTrack.album}` : "Choose a song to start"}</span>
                        <div className="dock-progress">
                            <span aria-label="Elapsed time">{formatTime(currentProgress)}</span>
                            <Seekbar progress={progress} duration={duration} onSeek={handleSeek} disabled={!currentTrack || duration <= 0} trackHeight={2} thumbSize={6} activeThumbSize={10} hitAreaHeight={12} fillColor="var(--player-ink)" thumbColor="var(--player-ink)" onScrubChange={(isScrubbing, value) => setScrubDisplay({ isScrubbing, value, holdUntil: isScrubbing ? Date.now() + 10000 : Date.now() + 1200 })} />
                            <span aria-label="Track duration">{formatTime(duration)}</span>
                        </div>
                    </div>
                </div>
                <div className="dock-tools">
                    <button type="button" className={`dock-icon ${isFavorite ? "dock-active" : ""}`} title={isFavorite ? "Remove from favorites" : "Add to favorites"} aria-label="Favorite" aria-pressed={isFavorite} disabled={!currentTrack} onClick={toggleFavorite}>
                        <svg aria-hidden="true" viewBox="0 0 24 24" width="18" height="18" fill={isFavorite ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M20.8 4.7a5.6 5.6 0 0 0-7.9 0l-.9 1-.9-1a5.6 5.6 0 0 0-7.9 7.9l8.8 8.5 8.8-8.5a5.6 5.6 0 0 0 0-7.9Z"/></svg>
                    </button>
                    <div className="dock-queue-anchor">
                        <button className="dock-icon dock-queue-toggle" title={`Queue (${queue.length})`} aria-label={`Queue, ${queue.length} tracks`} aria-expanded={popover === "queue"} aria-controls={popover === "queue" ? "dock-queue" : undefined} onClick={() => toggle("queue")}>
                            <QueueIcon />{queue.length > 0 && <span className="queue-count" aria-hidden="true">{queue.length > 99 ? "99+" : queue.length}</span>}
                        </button>
                        {popover === "queue" && <QueuePanel id="dock-queue" queue={queue} removeFromQueue={removeFromQueue} moveInQueue={moveInQueue} clearQueue={clearQueue} playQueuedTrack={playQueuedTrack} onClose={() => setPopover(null)} />}
                    </div>
                    {toggleLyrics && <button type="button" className={`dock-icon ${showLyrics ? "dock-active" : ""}`} title={showLyrics ? "Hide lyrics" : "Show lyrics"} aria-label="Lyrics" aria-pressed={showLyrics} onClick={() => { setPopover(null); toggleLyrics(); }}>
                        <svg aria-hidden="true" viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M4 4h16a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-7l-5 4v-4H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z"/><path d="M7 9h10M7 13h6"/></svg>
                    </button>}
                    <div className="dock-popover-anchor">
                        <button type="button" className={`dock-icon ${timerActive ? "dock-active" : ""}`} title={timerLabel ? `Sleep timer: ${timerLabel} remaining` : "Sleep timer"} aria-label="Sleep timer" aria-expanded={popover === "sleep"} onClick={() => toggle("sleep")}>
                            <svg aria-hidden="true" viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round"><circle cx="12" cy="12" r="9"/><path d="M12 6v6l4 2"/></svg>
                            {timerActive && <span className="dock-status-dot" />}
                        </button>
                        {popover === "sleep" && <section className="dock-popover dock-timer-panel" aria-label="Sleep timer settings">
                            <h3>Sleep timer</h3>
                            {timerLabel && <p className="dock-muted">{timerLabel} remaining</p>}
                            <div className="dock-tab-switch">
                                <button className={timerTab === "time" ? "active" : ""} onClick={() => { setTimerTab("time"); setCustomTimer(""); }}>Minutes</button>
                                <button className={timerTab === "tracks" ? "active" : ""} onClick={() => { setTimerTab("tracks"); setCustomTimer(""); }}>Tracks</button>
                            </div>
                            <div className="dock-timer-presets">{(timerTab === "time" ? [15, 30, 45, 60] : [1, 2, 3, 5]).map(value =>
                                <button key={value} onClick={() => applyTimer(value)}>{value} {timerTab === "time" ? "min" : value === 1 ? "track" : "tracks"}</button>
                            )}</div>
                            <form className="dock-timer-custom" onSubmit={event => { event.preventDefault(); applyTimer(Number(customTimer)); }}>
                                <input aria-label={timerTab === "time" ? "Custom minutes" : "Custom track count"} type="number" min={1} max={timerTab === "time" ? 1440 : 99} step={1} required value={customTimer} onChange={event => setCustomTimer(event.target.value)} placeholder="Custom" />
                                <button type="submit">Set</button>
                            </form>
                            {timerTab === "tracks" && <p className="dock-muted">The current track counts as one.</p>}
                            {timerActive && <button className="dock-menu-action" onClick={() => { setSleepTimer(null); setSleepTimerTracks(null); setPopover(null); }}>Cancel sleep timer</button>}
                        </section>}
                    </div>
                    <div className="dock-popover-anchor">
                        <button type="button" className="dock-icon" title={`Volume ${volume}%`} aria-label="Volume" aria-expanded={popover === "volume"} onClick={() => toggle("volume")}>
                            <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M3 9h4l5-4v14l-5-4H3z"/>{volume === 0 ? <path d="m16 9 5 6m0-6-5 6"/> : <><path d="M16 9a4 4 0 0 1 0 6"/><path d="M19 6a8 8 0 0 1 0 12"/></>}</svg>
                        </button>
                        {popover === "volume" && <section className="dock-popover dock-volume-panel" aria-label="Volume settings">
                            <div className="dock-volume-title"><h3>Volume</h3><span>{volume}%</span></div>
                            <VolumeControl volume={volume} handleVolumeChange={handleVolumeChange} toggleMute={toggleMute} variant="dock" />
                        </section>}
                    </div>
                    <div className="dock-popover-anchor">
                        <button type="button" className="dock-icon" title="More player actions" aria-label="More player actions" aria-expanded={popover === "more"} onClick={() => toggle("more")}>
                            <svg aria-hidden="true" width="20" height="20" viewBox="0 0 24 24" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>
                        </button>
                        {popover === "more" && <section className="dock-popover dock-more-panel" aria-label="Player actions">
                            {toggleFullScreen && <button className="dock-menu-action" onClick={() => { setPopover(null); toggleFullScreen(); }}>Full screen player</button>}
                            {handleShowInExplorer && <button className="dock-menu-action" disabled={!currentTrack} onClick={() => { setPopover(null); handleShowInExplorer(); }}>Show file in folder</button>}
                            {onOpenPlaybackSettings && <button className="dock-menu-action" onClick={() => { setPopover(null); onOpenPlaybackSettings(); }}>Playback settings</button>}
                        </section>}
                    </div>
                </div>
            </div>
        </footer>
    );
}
