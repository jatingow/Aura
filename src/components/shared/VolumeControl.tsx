interface VolumeControlProps {
    volume: number;
    handleVolumeChange: (e: React.ChangeEvent<HTMLInputElement>) => void;
    toggleMute: () => void;
    variant?: "dock" | "fullscreen";
}

export default function VolumeControl({
    volume,
    handleVolumeChange,
    toggleMute,
    variant = "dock"
}: VolumeControlProps) {
    const isFull = variant === "fullscreen";
    const trackBg = isFull
        ? `linear-gradient(to right, var(--primary) ${volume}%, rgba(255,255,255,0.2) ${volume}%)`
        : `linear-gradient(to right, var(--primary) ${volume}%, var(--slider-track) ${volume}%)`;

    return (
        <div
            style={{
                display: "flex",
                alignItems: "center",
                gap: "8px",
                ...(isFull ? { width: "200px", justifyContent: "flex-end" } : {})
            }}
        >
            <button
                onClick={toggleMute}
                className={isFull ? undefined : "icon-btn"}
                style={
                    isFull
                        ? { color: "rgba(255,255,255,0.75)", padding: "6px", cursor: "pointer" }
                        : undefined
                }
                title={volume === 0 ? "Unmute" : "Mute"}
            >
                {volume === 0 ? (
                    <svg
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="2"
                        width={isFull ? "18" : "16"}
                        height={isFull ? "18" : "16"}
                    >
                        <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
                        <line x1="23" y1="9" x2="17" y2="15"></line>
                        <line x1="17" y1="9" x2="23" y2="15"></line>
                    </svg>
                ) : (
                    <svg
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="2"
                        width={isFull ? "18" : "16"}
                        height={isFull ? "18" : "16"}
                    >
                        <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"></polygon>
                        <path d="M15.54 8.46a5 5 0 0 1 0 7.07"></path>
                    </svg>
                )}
            </button>
            <input
                type="range"
                aria-label="Playback volume"
                min="0"
                max="100"
                value={volume}
                onChange={handleVolumeChange}
                className="scrubber-slider"
                style={{
                    width: isFull ? "90px" : "80px",
                    ...(isFull ? { height: "4px" } : {}),
                    background: trackBg
                }}
            />
        </div>
    );
}
