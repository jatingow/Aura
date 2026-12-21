import { Track } from "../../types";
import { formatTime } from "../../utils";

export interface QueueActions {
    queue: Track[];
    removeFromQueue: (index: number) => void;
    moveInQueue: (from: number, to: number) => void;
    clearQueue: () => void;
    playQueuedTrack: (index: number) => void;
}

export function QueueIcon() {
    return (
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" width="18" height="18">
            <path d="M4 6h16M4 12h16M4 18h9" />
            <path d="m17 15 4 3-4 3z" fill="currentColor" strokeWidth="1" />
        </svg>
    );
}

export default function QueuePanel({
    queue, removeFromQueue, moveInQueue, clearQueue, playQueuedTrack,
    onClose, id, variant = "dock"
}: QueueActions & { onClose: () => void; id: string; variant?: "dock" | "fullscreen" }) {
    return (
        <section id={id} aria-label="Playback queue" className={`playback-queue playback-queue--${variant}`}>
            <header className="playback-queue-header">
                <div>
                    <h3>Up Next</h3>
                    <p>{queue.length} {queue.length === 1 ? "track" : "tracks"} queued</p>
                </div>
                <div className="playback-queue-actions">
                    {queue.length > 0 && <button className="playback-queue-clear" onClick={clearQueue}>Clear</button>}
                    <button className="queue-row-action" aria-label="Close queue" title="Close queue" onClick={onClose}>×</button>
                </div>
            </header>
            {queue.length === 0 ? (
                <div className="playback-queue-empty">
                    <QueueIcon />
                    <strong>Your queue is empty</strong>
                    <p>Right-click a track and choose <b>Add to Queue</b> or <b>Play Next</b>.</p>
                </div>
            ) : (
                <ol className="playback-queue-list">
                    {queue.map((track, index) => (
                        <li className="playback-queue-row" key={`${track.path}-${index}`}>
                            <span className="queue-position">{index + 1}</span>
                            <button className="queue-track" title={`Play ${track.title} now`} onClick={() => playQueuedTrack(index)}>
                                <span>{track.title}</span>
                                <small>{track.artist || "Unknown artist"} · {formatTime(track.duration)}</small>
                            </button>
                            <div className="playback-queue-actions">
                                <button className="queue-row-action" title="Move up" aria-label={`Move ${track.title} up`} disabled={index === 0} onClick={() => moveInQueue(index, index - 1)}>↑</button>
                                <button className="queue-row-action" title="Move down" aria-label={`Move ${track.title} down`} disabled={index === queue.length - 1} onClick={() => moveInQueue(index, index + 1)}>↓</button>
                                <button className="queue-row-action" title="Remove from queue" aria-label={`Remove ${track.title} from queue`} onClick={() => removeFromQueue(index)}>×</button>
                            </div>
                        </li>
                    ))}
                </ol>
            )}
            <p className="playback-queue-footer">Queued tracks play before normal library or shuffle playback, unless repeat-one is active.</p>
        </section>
    );
}
