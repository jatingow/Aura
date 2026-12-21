import { Track } from "./types";

export type PlaybackStatus =
    | "idle"
    | "loading"
    | "playing"
    | "paused"
    | "stopped"
    | "finished"
    | "error";

export type AdvanceReason = "manual" | "finished";
export type RepeatMode = "off" | "one" | "all";

export interface PlaybackStateSnapshot {
    session_id: number;
    status: PlaybackStatus;
    position: number;
    duration: number | null;
    volume: number;
    track_id: string | null;
    error: string | null;
}

export function normalizeTrackPath(path: string): string {
    return path.trim().replace(/\\/g, "/").toLowerCase();
}

/**
 * Shuffle-bag ensuring all tracks in a library are played once per cycle
 * before any track repeats, while respecting repeat mode and track removals.
 */
export class ShuffleBag {
    private bag: string[] = [];
    private hasStartedCycle = false;

    /** Preview next-track resolution without consuming the live shuffle cycle. */
    public fork(): ShuffleBag {
        const copy = new ShuffleBag();
        copy.bag = [...this.bag];
        copy.hasStartedCycle = this.hasStartedCycle;
        return copy;
    }

    public reset(): void {
        this.bag = [];
        this.hasStartedCycle = false;
    }

    public remainingCount(): number {
        return this.bag.length;
    }

    public next(
        allTracks: Track[],
        currentTrack: Track | null,
        repeat: RepeatMode,
        rng: () => number = Math.random
    ): Track | null {
        if (allTracks.length === 0) {
            this.reset();
            return null;
        }

        const trackMap = new Map<string, Track>();
        for (const t of allTracks) {
            trackMap.set(normalizeTrackPath(t.path), t);
        }

        const currNorm = currentTrack ? normalizeTrackPath(currentTrack.path) : null;

        // Prune tracks that were removed from the library or equal to current track
        this.bag = this.bag.filter(
            (p) => trackMap.has(p) && (allTracks.length === 1 || p !== currNorm)
        );

        if (this.bag.length === 0) {
            if (this.hasStartedCycle && repeat === "off") {
                this.hasStartedCycle = false;
                return null;
            }
            // Refill bag for a new cycle
            const candidates = allTracks
                .map((t) => normalizeTrackPath(t.path))
                .filter((p) => allTracks.length === 1 || p !== currNorm);

            if (candidates.length === 0) {
                return null;
            }

            // Fisher-Yates shuffle
            for (let i = candidates.length - 1; i > 0; i--) {
                const j = Math.floor(rng() * (i + 1));
                [candidates[i], candidates[j]] = [candidates[j], candidates[i]];
            }
            this.bag = candidates;
            this.hasStartedCycle = true;
        }

        const nextNorm = this.bag.shift();
        if (!nextNorm) return null;
        return trackMap.get(nextNorm) ?? null;
    }
}

/** Move a single queue entry without mutating the current queue. */
export function moveQueueItem(queue: Track[], from: number, to: number): Track[] {
    if (!Number.isInteger(from) || !Number.isInteger(to) ||
        from < 0 || to < 0 || from >= queue.length || to >= queue.length || from === to) return queue;
    const next = [...queue];
    const [track] = next.splice(from, 1);
    next.splice(to, 0, track);
    return next;
}

export type NextResolution =
    | { action: "stop" }
    | {
          action: "play";
          track: Track;
          consumeQueue: boolean;
          addToHistory: boolean;
      };

export function resolveNextTrack(params: {
    reason: AdvanceReason;
    allTracks: Track[];
    currentTrack: Track | null;
    queue: Track[];
    shuffle: boolean;
    repeat: RepeatMode;
    shuffleBag: ShuffleBag;
    rng?: () => number;
}): NextResolution {
    const {
        reason,
        allTracks,
        currentTrack,
        queue,
        shuffle,
        repeat,
        shuffleBag,
        rng = Math.random
    } = params;

    // Repeat-one applies ONLY to natural track completion, never manual Next.
    if (currentTrack && reason === "finished" && repeat === "one") {
        return {
            action: "play",
            track: currentTrack,
            consumeQueue: false,
            addToHistory: false
        };
    }

    // An explicit queue also takes precedence when starting from idle.
    if (queue.length > 0) {
        return {
            action: "play",
            track: queue[0],
            consumeQueue: true,
            addToHistory: true
        };
    }

    if (allTracks.length === 0) {
        return { action: "stop" };
    }

    if (!currentTrack && !shuffle) {
        return {
            action: "play",
            track: allTracks[0],
            consumeQueue: false,
            addToHistory: true
        };
    }

    if (shuffle) {
        const nextTrack = shuffleBag.next(allTracks, currentTrack, repeat, rng);
        if (!nextTrack) {
            return { action: "stop" };
        }
        return {
            action: "play",
            track: nextTrack,
            consumeQueue: false,
            addToHistory: true
        };
    }

    const currNorm = currentTrack ? normalizeTrackPath(currentTrack.path) : null;
    const currentIndex = allTracks.findIndex(
        (t) => normalizeTrackPath(t.path) === currNorm
    );

    if (currentIndex >= 0 && currentIndex < allTracks.length - 1) {
        return {
            action: "play",
            track: allTracks[currentIndex + 1],
            consumeQueue: false,
            addToHistory: true
        };
    }

    if (repeat === "all") {
        return {
            action: "play",
            track: allTracks[0],
            consumeQueue: false,
            addToHistory: true
        };
    }

    return { action: "stop" };
}

export type PrevResolution =
    | { action: "stop" }
    | {
          action: "play";
          track: Track;
          popHistoryCount: number;
          addToHistory: boolean;
      };

export function resolvePrevTrack(params: {
    allTracks: Track[];
    currentTrack: Track | null;
    history: Track[];
    shuffle: boolean;
    repeat: RepeatMode;
}): PrevResolution {
    const { allTracks, currentTrack, history, shuffle, repeat } = params;

    if (allTracks.length === 0) {
        return { action: "stop" };
    }

    if (!currentTrack) {
        return {
            action: "play",
            track: allTracks[0],
            popHistoryCount: 0,
            addToHistory: false
        };
    }

    // Check playback history for the most recent still-available track
    if (history.length > 0) {
        const available = new Map<string, Track>();
        for (const t of allTracks) {
            available.set(normalizeTrackPath(t.path), t);
        }
        for (let i = history.length - 1; i >= 0; i--) {
            const candidate = available.get(normalizeTrackPath(history[i].path));
            if (candidate) {
                return {
                    action: "play",
                    track: candidate,
                    popHistoryCount: history.length - i,
                    addToHistory: false
                };
            }
        }
    }

    if (shuffle) {
        // No history available in shuffle mode: restart current track
        return {
            action: "play",
            track: currentTrack,
            popHistoryCount: history.length,
            addToHistory: false
        };
    }

    const currNorm = normalizeTrackPath(currentTrack.path);
    const currentIndex = allTracks.findIndex(
        (t) => normalizeTrackPath(t.path) === currNorm
    );

    if (currentIndex > 0) {
        return {
            action: "play",
            track: allTracks[currentIndex - 1],
            popHistoryCount: 0,
            addToHistory: false
        };
    }

    if (currentIndex === 0 && repeat === "all") {
        return {
            action: "play",
            track: allTracks[allTracks.length - 1],
            popHistoryCount: 0,
            addToHistory: false
        };
    }

    return {
        action: "play",
        track: allTracks[0],
        popHistoryCount: 0,
        addToHistory: false
    };
}

/**
 * Serializes playback-mutating commands in FIFO order and assigns each an
 * incrementing operation ID so obsolete operations can be discarded.
 */
export class PlaybackOperationQueue {
    private tail: Promise<unknown> = Promise.resolve();
    private latestOpId = 0;

    public nextOpId(): number {
        return ++this.latestOpId;
    }

    public getLatestOpId(): number {
        return this.latestOpId;
    }

    public isLatest(opId: number): boolean {
        return opId === this.latestOpId;
    }

    public enqueue<T>(fn: (opId: number) => Promise<T>): Promise<T> {
        const opId = this.nextOpId();
        const run = this.tail.then(() => fn(opId), () => fn(opId));
        this.tail = run.catch(() => undefined);
        return run;
    }
}

/**
 * Cancellable fade controller that ensures newer user actions (pause, skip,
 * volume change) immediately cancel in-flight fade steps.
 */
export class FadeController {
    private activeFadeId = 0;

    public cancel(): void {
        this.activeFadeId++;
    }

    public async fade(
        fromVol: number,
        toVol: number,
        durationMs: number,
        applyVolume: (vol01: number) => Promise<void>
    ): Promise<boolean> {
        const fadeId = ++this.activeFadeId;
        const clampedTarget = Math.max(0, Math.min(1, toVol / 100));

        if (durationMs <= 0) {
            await applyVolume(clampedTarget);
            return this.activeFadeId === fadeId;
        }

        const steps = 6;
        const stepTime = durationMs / steps;
        const delta = toVol - fromVol;

        for (let i = 1; i <= steps; i++) {
            if (this.activeFadeId !== fadeId) {
                return false;
            }
            const val = fromVol + delta * (i / steps);
            await applyVolume(Math.max(0, Math.min(1, val / 100)));
            await new Promise((res) => setTimeout(res, stepTime));
        }

        if (this.activeFadeId !== fadeId) {
            return false;
        }

        await applyVolume(clampedTarget);
        return this.activeFadeId === fadeId;
    }
}

/**
 * Session-aware track-count sleep timer.
 * Decrements only on confirmed natural completion ("finished") for distinct playback sessions.
 */
export class TrackSleepTimer {
    private remaining: number | null = null;
    private lastCountedSessionId: number | null = null;

    public set(count: number | null): void {
        this.remaining = count !== null && count > 0 ? Math.floor(count) : null;
        this.lastCountedSessionId = null;
    }

    public getRemaining(): number | null {
        return this.remaining;
    }

    public onTrackEvent(
        reason: AdvanceReason,
        sessionId: number,
        repeat: RepeatMode
    ): { action: "none" | "decrement" | "expired"; remaining: number | null } {
        if (this.remaining === null) {
            return { action: "none", remaining: null };
        }
        if (reason !== "finished") {
            return { action: "none", remaining: this.remaining };
        }
        // Repeat-one replays the same track; do not count as a newly completed track
        if (repeat === "one") {
            return { action: "none", remaining: this.remaining };
        }
        if (this.lastCountedSessionId === sessionId) {
            return { action: "none", remaining: this.remaining };
        }

        this.lastCountedSessionId = sessionId;
        const next = this.remaining - 1;
        if (next <= 0) {
            this.remaining = null;
            this.lastCountedSessionId = null;
            return { action: "expired", remaining: 0 };
        }
        this.remaining = next;
        return { action: "decrement", remaining: next };
    }
}

export function computeRemainingSeconds(
    deadlineMs: number | null,
    nowMs: number = Date.now()
): number | null {
    if (deadlineMs === null) return null;
    const diffMs = deadlineMs - nowMs;
    if (diffMs <= 0) return 0;
    return Math.ceil(diffMs / 1000);
}
