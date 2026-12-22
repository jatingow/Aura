import { AdvanceReason, RepeatMode } from "../../playbackController";

interface PlaybackControlsProps {
    isPlaying: boolean;
    shuffle: boolean;
    setShuffle: (value: boolean) => void;
    repeat: RepeatMode;
    setRepeat: (value: RepeatMode) => void;
    togglePause: () => void;
    playNext: (reason?: AdvanceReason) => void;
    playPrev: () => void;
    variant?: "dock" | "fullscreen";
}

export default function PlaybackControls({
    isPlaying,
    shuffle,
    setShuffle,
    repeat,
    setRepeat,
    togglePause,
    playNext,
    playPrev,
    variant = "dock"
}: PlaybackControlsProps) {
    const isFull = variant === "fullscreen";
    const mutedColor = isFull ? "rgba(255,255,255,0.5)" : "var(--text-muted)";
    const activeColor = "var(--primary)";
    const navColor = isFull ? "rgba(255,255,255,0.85)" : undefined;

    const cycleRepeat = () => {
        setRepeat(repeat === "off" ? "all" : repeat === "all" ? "one" : "off");
    };

    return (
        <div className={`playback-controls ${isFull ? "playback-controls--fullscreen" : "playback-controls--dock"}`}>
            {/* Shuffle */}
            <button
                onClick={() => setShuffle(!shuffle)}
                title={shuffle ? "Shuffle: On" : "Shuffle: Off"}
                aria-label="Shuffle"
                aria-pressed={shuffle}
                className="playback-mode-button"
                style={shuffle ? undefined : { color: mutedColor }}
            >
                <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                    width={isFull ? "18" : "16"}
                    height={isFull ? "18" : "16"}
                >
                    <polyline points="16 3 21 3 21 8"></polyline>
                    <line x1="4" y1="20" x2="21" y2="3"></line>
                    <polyline points="21 16 21 21 16 21"></polyline>
                    <line x1="15" y1="15" x2="21" y2="21"></line>
                    <line x1="4" y1="4" x2="9" y2="9"></line>
                </svg>
                {isFull && <span>Shuffle</span>}
            </button>

            {/* Previous */}
            <button
                onClick={playPrev}
                title="Previous Track"
                aria-label="Previous track"
                className={isFull ? undefined : "icon-btn"}
                style={isFull ? { color: navColor, padding: "8px", cursor: "pointer" } : undefined}
            >
                <svg
                    viewBox="0 0 24 24"
                    fill={isFull ? "none" : "currentColor"}
                    stroke="currentColor"
                    strokeWidth="2.2"
                    width={isFull ? "22" : "20"}
                    height={isFull ? "22" : "20"}
                >
                    <polygon points="19 20 9 12 19 4 19 20"></polygon>
                    <line x1="5" y1="19" x2="5" y2="5"></line>
                </svg>
            </button>

            {/* Play / Pause */}
            <button
                onClick={togglePause}
                title={isPlaying ? "Pause" : "Play"}
                aria-label={isPlaying ? "Pause" : "Play"}
                className="transport-play-button"
                style={{
                    width: isFull ? "56px" : "30px",
                    height: isFull ? "56px" : "30px",
                    borderRadius: isFull ? "50%" : "10px",
                    backgroundColor: isFull ? "var(--player-play-bg)" : "var(--primary-soft)",
                    color: isFull ? "var(--player-play-ink)" : "var(--primary)",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    boxShadow: "none",
                    cursor: "pointer",
                    transition: "transform 0.15s ease"
                }}
                onMouseOver={(e) => {
                    e.currentTarget.style.transform = isFull ? "scale(1.06)" : "scale(1.08)";
                }}
                onMouseOut={(e) => {
                    e.currentTarget.style.transform = "scale(1)";
                }}
            >
                {isPlaying ? (
                    <svg
                        viewBox="0 0 24 24"
                        fill="currentColor"
                        width={isFull ? "22" : "18"}
                        height={isFull ? "22" : "18"}
                    >
                        <rect x="6" y="4" width="4" height="16" rx="1"></rect>
                        <rect x="14" y="4" width="4" height="16" rx="1"></rect>
                    </svg>
                ) : (
                    <svg
                        viewBox="0 0 24 24"
                        fill="currentColor"
                        width={isFull ? "24" : "20"}
                        height={isFull ? "24" : "20"}
                        style={{ marginLeft: isFull ? "3px" : "2px" }}
                    >
                        <polygon points="6 4 20 12 6 20 6 4"></polygon>
                    </svg>
                )}
            </button>

            {/* Next */}
            <button
                onClick={() => playNext("manual")}
                title="Next Track"
                aria-label="Next track"
                className={isFull ? undefined : "icon-btn"}
                style={isFull ? { color: navColor, padding: "8px", cursor: "pointer" } : undefined}
            >
                <svg
                    viewBox="0 0 24 24"
                    fill={isFull ? "none" : "currentColor"}
                    stroke="currentColor"
                    strokeWidth="2.2"
                    width={isFull ? "22" : "20"}
                    height={isFull ? "22" : "20"}
                >
                    <polygon points="5 4 15 12 5 20 5 4"></polygon>
                    <line x1="19" y1="5" x2="19" y2="19"></line>
                </svg>
            </button>

            {/* Repeat */}
            <button
                onClick={cycleRepeat}
                title={`Repeat: ${repeat}`}
                aria-label={`Repeat: ${repeat}`}
                aria-pressed={repeat !== "off"}
                className={isFull ? undefined : "icon-btn"}
                style={{
                    color: repeat !== "off" ? activeColor : mutedColor,
                    position: "relative",
                    padding: isFull ? "8px" : undefined,
                    cursor: "pointer"
                }}
            >
                <svg
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    strokeWidth="2"
                    width={isFull ? "18" : "16"}
                    height={isFull ? "18" : "16"}
                >
                    <polyline points="17 1 21 5 17 9"></polyline>
                    <path d="M3 11V9a4 4 0 0 1 4-4h14"></path>
                    <polyline points="7 23 3 19 7 15"></polyline>
                    <path d="M21 13v2a4 4 0 0 1-4 4H3"></path>
                </svg>
                {repeat === "one" && (
                    <span
                        style={{
                            position: "absolute",
                            fontSize: "0.55rem",
                            fontWeight: "900",
                            top: "50%",
                            left: "50%",
                            transform: "translate(-50%, -50%)"
                        }}
                    >
                        1
                    </span>
                )}
            </button>
        </div>
    );
}
