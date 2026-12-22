import type { MouseEvent, ReactNode } from "react";

interface MediaTileProps {
    title: string;
    subtitle: string;
    label: string;
    children: ReactNode;
    onClick: () => void;
    onContextMenu?: (event: MouseEvent<HTMLButtonElement>) => void;
    active?: boolean;
    playback?: "play" | "pause";
}

/** Shared artwork-first tile for browsing albums and songs without a card container. */
export default function MediaTile({ title, subtitle, label, children, onClick, onContextMenu, active = false, playback }: MediaTileProps) {
    return (
        <button type="button" className={`media-tile${active ? " media-tile-active" : ""}`} aria-label={label}
            aria-current={active ? "true" : undefined} onClick={onClick} onContextMenu={onContextMenu}>
            <span className="media-tile-art">
                {children}
                {playback && <span className="media-tile-play" aria-hidden="true">
                    <svg width="19" height="19" viewBox="0 0 24 24" fill="currentColor">
                        {playback === "pause" ? <><rect x="6" y="4" width="4" height="16" rx="1"/><rect x="14" y="4" width="4" height="16" rx="1"/></> : <path d="M7 4v16l13-8z"/>}
                    </svg>
                </span>}
            </span>
            <span className="media-tile-title" title={title}>{title}</span>
            <span className="media-tile-subtitle" title={subtitle}>{subtitle}</span>
        </button>
    );
}
