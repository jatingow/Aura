import { useState, useEffect, useRef, useCallback } from "react";
import { PlaybackContext, Track } from "../types";
import { ipc, formatIpcError } from "../services/ipc";
import { getAlbumArtCached, getAlbumArtSynchronous } from "../utils";
import { orderAlbumTracks } from "../services/albums";
import {
    PlaybackStatus,
    AdvanceReason,
    RepeatMode,
    PlaybackStateSnapshot,
    ShuffleBag,
    resolveNextTrack,
    resolvePrevTrack,
    PlaybackOperationQueue,
    FadeController,
    TrackSleepTimer,
    computeRemainingSeconds,
    normalizeTrackPath,
    moveQueueItem
} from "../playbackController";

interface UsePlaybackOptions {
    tracksRef: React.MutableRefObject<Track[]>;
    fadeDuration: number;
    recordTrackPlay: (path: string, duration: number) => void;
    notify: (msg: string) => void;
}

export function usePlayback({
    tracksRef,
    fadeDuration,
    recordTrackPlay,
    notify
}: UsePlaybackOptions) {
    const [currentTrack, setCurrentTrack] = useState<Track | null>(null);
    const [albumArt, setAlbumArt] = useState<string | null>(null);
    const [playbackStatus, setPlaybackStatus] = useState<PlaybackStatus>("idle");
    const [isPlaying, setIsPlaying] = useState(false);
    const [progress, setProgress] = useState(0);
    const [volume, setVolume] = useState(25);
    const [prevVolume, setPrevVolume] = useState(25);
    const [shuffle, setShuffleState] = useState(false);
    const [repeat, setRepeatState] = useState<RepeatMode>("off");
    const [queue, setQueue] = useState<Track[]>([]);
    const [sleepTimerRemaining, setSleepTimerRemaining] = useState<number | null>(null);
    const [sleepTimerTracksRemaining, setSleepTimerTracksRemaining] = useState<number | null>(null);
    const [activeContext, setActiveContext] = useState<PlaybackContext>({ kind: "library" });

    const contextTracksRef = useRef<Track[] | null>(null);
    const currentTrackRef = useRef(currentTrack);
    currentTrackRef.current = currentTrack;
    const queueRef = useRef(queue);
    const shuffleRef = useRef(shuffle);
    shuffleRef.current = shuffle;
    const repeatRef = useRef(repeat);
    repeatRef.current = repeat;
    const volumeRef = useRef(volume);
    volumeRef.current = volume;
    const isPlayingRef = useRef(isPlaying);
    isPlayingRef.current = isPlaying;
    const fadeDurationRef = useRef(fadeDuration);
    fadeDurationRef.current = fadeDuration;
    const progressRef = useRef(progress);
    progressRef.current = progress;

    const fadeControllerRef = useRef(new FadeController());
    const opQueueRef = useRef(new PlaybackOperationQueue());
    const shuffleBagRef = useRef(new ShuffleBag());
    const trackSleepTimerRef = useRef(new TrackSleepTimer());
    const minuteSleepDeadlineRef = useRef<number | null>(null);
    const minuteSleepFiredRef = useRef(false);

    const activeSessionIdRef = useRef<number>(0);
    const lastHandledFinishedSessionRef = useRef<number | null>(null);
    const revisionRef = useRef(0);
    const preparedRef = useRef<{
        session: number; revision: number; track: Track; bag: ShuffleBag; consumeQueue: boolean;
    } | null>(null);
    const invalidatePreparation = useCallback(() => {
        const revision = ++revisionRef.current;
        preparedRef.current = null;
        const session = activeSessionIdRef.current;
        if (session) void ipc.cancelGapless(session, revision).catch(() => {});
    }, []);

    const updateQueue = useCallback((update: (previous: Track[]) => Track[]) => {
        const previous = queueRef.current;
        const next = update(previous);
        if (next === previous) return;
        queueRef.current = next;
        setQueue(next);
        invalidatePreparation();
    }, [invalidatePreparation]);

    const consumeQueuedTrack = useCallback((track: Track) => {
        // Each queued occurrence has its own object identity, including duplicates.
        updateQueue(previous => {
            const index = previous.indexOf(track);
            return index < 0 ? previous : previous.filter((_, i) => i !== index);
        });
    }, [updateQueue]);

    const setShuffle = useCallback((next: boolean) => {
        invalidatePreparation();
        shuffleRef.current = next;
        shuffleBagRef.current.reset();
        setShuffleState(next);
    }, [invalidatePreparation]);
    const setRepeat = useCallback((next: RepeatMode) => {
        invalidatePreparation();
        repeatRef.current = next;
        setRepeatState(next);
    }, [invalidatePreparation]);

    const dspConfigRef = useRef<{ gapless_enabled: boolean; crossfade_secs: number }>({
        gapless_enabled: true,
        crossfade_secs: 0
    });
    const playbackHistoryRef = useRef<Track[]>([]);
    const artworkLoadIdRef = useRef<number>(0);
    const isSeekingUntilRef = useRef<number>(0);

    const refreshDspConfig = useCallback(() => {
        void ipc
            .getDspConfig()
            .then((cfg) => {
                if (cfg.gapless_enabled !== dspConfigRef.current.gapless_enabled ||
                    cfg.crossfade_secs !== dspConfigRef.current.crossfade_secs) invalidatePreparation();
                dspConfigRef.current = {
                    gapless_enabled: cfg.gapless_enabled,
                    crossfade_secs: cfg.crossfade_secs
                };
            })
            .catch(() => {});
    }, [invalidatePreparation]);

    useEffect(() => {
        refreshDspConfig();
    }, [refreshDspConfig]);

    const transitionHandlerRef = useRef<((snapshot: PlaybackStateSnapshot, track: Track) => void) | null>(null);
    const applySnapshotToUi = useCallback((snapshot: PlaybackStateSnapshot) => {
        if (snapshot.track_id && snapshot.session_id > activeSessionIdRef.current &&
            currentTrackRef.current && snapshot.track_id !== currentTrackRef.current.id &&
            transitionHandlerRef.current) {
            const next = [preparedRef.current?.track, ...queueRef.current, ...(contextTracksRef.current ?? []), ...tracksRef.current]
                .find(track => track?.id === snapshot.track_id);
            if (next) {
                transitionHandlerRef.current(snapshot, next);
                return;
            }
        }
        activeSessionIdRef.current = snapshot.session_id;
        setPlaybackStatus(snapshot.status);
        setIsPlaying(snapshot.status === "playing");
        setProgress(snapshot.position);
        progressRef.current = snapshot.position;
    }, [tracksRef]);

    const applyEngineVolume = useCallback(async (vol01: number): Promise<void> => {
        await ipc.setVolume(Math.max(0, Math.min(1, vol01)));
    }, []);

    const fadeAudio = useCallback(
        async (fromVol: number, toVol: number, durationMs: number = 280): Promise<boolean> => {
            try {
                return await fadeControllerRef.current.fade(
                    fromVol,
                    toVol,
                    durationMs,
                    applyEngineVolume
                );
            } catch (e) {
                console.warn("Audio fade volume update error:", e);
                return false;
            }
        },
        [applyEngineVolume]
    );

    const handlePlayTrack = useCallback(
        async (
            track: Track,
            addToHistory: boolean = true,
            nextContext?: PlaybackContext,
            nextContextTracks?: Track[],
            onStarted?: () => void,
            useManualFade = true
        ) => {
            invalidatePreparation();
            if (nextContext) {
                setActiveContext(nextContext);
                contextTracksRef.current = nextContextTracks ?? null;
            }
            fadeControllerRef.current.cancel();
            await opQueueRef.current.enqueue(async (opId) => {
                if (!opQueueRef.current.isLatest(opId)) return;

                try {
                    if (
                        addToHistory &&
                        currentTrackRef.current &&
                        normalizeTrackPath(currentTrackRef.current.path) !==
                            normalizeTrackPath(track.path)
                    ) {
                        playbackHistoryRef.current.push(currentTrackRef.current);
                        if (playbackHistoryRef.current.length > 50) {
                            playbackHistoryRef.current.shift();
                        }
                    }

                    const targetVol = volumeRef.current;
                    const fDuration = useManualFade ? fadeDurationRef.current : 0;

                    if (isPlayingRef.current && fDuration > 0) {
                        const completed = await fadeAudio(
                            targetVol,
                            0,
                            Math.round(fDuration * 0.75)
                        );
                        if (!completed || !opQueueRef.current.isLatest(opId)) return;
                    }

                    setPlaybackStatus("loading");
                    const snapshot = await ipc.playAudio(track.id ?? null, track.path);

                    if (!opQueueRef.current.isLatest(opId)) return;

                    lastHandledFinishedSessionRef.current = null;
                    const resolvedDuration =
                        snapshot.duration && snapshot.duration > 0
                            ? snapshot.duration
                            : track.duration;
                    const updatedTrack =
                        resolvedDuration !== track.duration
                            ? { ...track, duration: resolvedDuration }
                            : track;
                    currentTrackRef.current = updatedTrack;
                    setCurrentTrack(updatedTrack);
                    applySnapshotToUi(snapshot);
                    onStarted?.();

                    const loadId = ++artworkLoadIdRef.current;
                    const cachedArt = getAlbumArtSynchronous(track.path, track.id, "full");
                    if (cachedArt !== undefined) {
                        setAlbumArt(cachedArt);
                    } else {
                        setAlbumArt(null);
                        void getAlbumArtCached(track.path, track.id, "full").then((art) => {
                            if (artworkLoadIdRef.current === loadId) {
                                setAlbumArt(art);
                            }
                        });
                    }

                    if (fDuration > 0) {
                        void fadeAudio(0, volumeRef.current, fDuration);
                    } else {
                        try {
                            await applyEngineVolume(volumeRef.current / 100);
                        } catch (e) {
                            console.error("Set volume failed:", e);
                        }
                    }

                    recordTrackPlay(track.path, resolvedDuration);

                    // Optional native track-change notification (respecting privacy setting)
                    void ipc.getSetting("notify_track_change").then(async (enabled) => {
                        if (enabled === "true") {
                            const showDetails = (await ipc.getSetting("notify_track_details")) !== "false";
                            const title = showDetails ? track.title : "Aura";
                            const body = showDetails ? `${track.artist} — ${track.album}` : "Now playing next track";
                            await ipc.sendDesktopNotification(title, body);
                        }
                    }).catch(() => {});
                } catch (error) {
                    if (!opQueueRef.current.isLatest(opId)) return;
                    setPlaybackStatus("error");
                    setIsPlaying(false);
                    notify(`Playback error: ${formatIpcError(error)}`);
                }
            });
        },
        [applyEngineVolume, applySnapshotToUi, fadeAudio, notify, recordTrackPlay, invalidatePreparation]
    );

    const togglePause = useCallback(async () => {
        if (!currentTrackRef.current) {
            const queued = queueRef.current[0];
            if (queued) {
                await handlePlayTrack(queued, true, undefined, undefined, () => consumeQueuedTrack(queued));
            } else if (tracksRef.current.length > 0) {
                const first = shuffleRef.current
                    ? shuffleBagRef.current.next(tracksRef.current, null, repeatRef.current) ?? tracksRef.current[0]
                    : tracksRef.current.find((t) => t.lastPlayed) || tracksRef.current[0];
                await handlePlayTrack(first);
            } else {
                notify("No tracks found. Sync your music folder in Settings.");
            }
            return;
        }

        invalidatePreparation();
        fadeControllerRef.current.cancel();
        await opQueueRef.current.enqueue(async (opId) => {
            if (!opQueueRef.current.isLatest(opId)) return;
            const currentVol = volumeRef.current;
            const fDuration = fadeDurationRef.current;

            if (isPlayingRef.current) {
                if (fDuration > 0) {
                    const completed = await fadeAudio(
                        currentVol,
                        0,
                        Math.round(fDuration * 0.75)
                    );
                    if (!completed || !opQueueRef.current.isLatest(opId)) return;
                }
                try {
                    const snapshot = await ipc.pauseAudio();
                    if (opQueueRef.current.isLatest(opId)) {
                        applySnapshotToUi(snapshot);
                    }
                } catch (err) {
                    notify(`Pause failed: ${formatIpcError(err)}`);
                }
            } else {
                try {
                    if (fDuration > 0) {
                        await applyEngineVolume(0);
                        const snapshot = await ipc.resumeAudio();
                        if (!opQueueRef.current.isLatest(opId)) return;
                        applySnapshotToUi(snapshot);
                        void fadeAudio(0, volumeRef.current, fDuration);
                    } else {
                        await applyEngineVolume(currentVol / 100);
                        const snapshot = await ipc.resumeAudio();
                        if (opQueueRef.current.isLatest(opId)) {
                            applySnapshotToUi(snapshot);
                        }
                    }
                } catch (err) {
                    notify(`Resume failed: ${formatIpcError(err)}`);
                }
            }
        });
    }, [applyEngineVolume, applySnapshotToUi, fadeAudio, handlePlayTrack, notify, tracksRef, consumeQueuedTrack, invalidatePreparation]);

    const stopPlaybackCleanly = useCallback(
        (reasonMessage?: string) => {
            invalidatePreparation();
            fadeControllerRef.current.cancel();
            void opQueueRef.current.enqueue(async (opId) => {
                try {
                    const snapshot = await ipc.stopAudio();
                    if (opQueueRef.current.isLatest(opId)) {
                        applySnapshotToUi(snapshot);
                    }
                } catch (err) {
                    console.warn("Stop audio failed:", err);
                    if (opQueueRef.current.isLatest(opId)) {
                        setPlaybackStatus("stopped");
                        setIsPlaying(false);
                        setProgress(0);
                        progressRef.current = 0;
                    }
                }
                if (reasonMessage) notify(reasonMessage);
            });
        },
        [applySnapshotToUi, notify, invalidatePreparation]
    );

    const playNext = useCallback(
        (reason: AdvanceReason = "manual") => {
            invalidatePreparation();
            const contextList =
                contextTracksRef.current && contextTracksRef.current.length > 0
                    ? contextTracksRef.current
                    : tracksRef.current;
            const allTracks = contextList;
            if (allTracks.length === 0 && queueRef.current.length === 0) return;

            const curr = currentTrackRef.current;
            if (curr && reason === "finished") {
                const timerResult = trackSleepTimerRef.current.onTrackEvent(
                    reason,
                    activeSessionIdRef.current,
                    repeatRef.current
                );
                if (timerResult.action === "expired") {
                    setSleepTimerTracksRemaining(null);
                    fadeControllerRef.current.cancel();
                    void opQueueRef.current.enqueue(async (opId) => {
                        await fadeAudio(volumeRef.current, 0, 1600);
                        if (!opQueueRef.current.isLatest(opId)) return;
                        try {
                            const snapshot = await ipc.stopAudio();
                            applySnapshotToUi(snapshot);
                        } catch (e) {
                            console.warn("Sleep timer stop failed:", e);
                            setPlaybackStatus("stopped");
                            setIsPlaying(false);
                        }
                        notify("Sleep timer finished. Playback stopped 🌙");
                    });
                    return;
                } else if (timerResult.action === "decrement") {
                    setSleepTimerTracksRemaining(timerResult.remaining);
                }
            }

            const resolution = resolveNextTrack({
                reason,
                allTracks,
                currentTrack: curr,
                queue: queueRef.current,
                shuffle: shuffleRef.current,
                repeat: repeatRef.current,
                shuffleBag: shuffleBagRef.current
            });

            if (resolution.action === "stop") {
                trackSleepTimerRef.current.set(null);
                setSleepTimerTracksRemaining(null);
                stopPlaybackCleanly();
                return;
            }

            void handlePlayTrack(
                resolution.track, resolution.addToHistory, undefined, undefined,
                resolution.consumeQueue ? () => consumeQueuedTrack(resolution.track) : undefined,
                reason !== "finished"
            );
        },
        [applySnapshotToUi, fadeAudio, handlePlayTrack, notify, stopPlaybackCleanly, tracksRef, invalidatePreparation, consumeQueuedTrack]
    );

    const playPrev = useCallback(() => {
        const allTracks =
            contextTracksRef.current && contextTracksRef.current.length > 0
                ? contextTracksRef.current
                : tracksRef.current;
        if (allTracks.length === 0) return;

        const resolution = resolvePrevTrack({
            allTracks,
            currentTrack: currentTrackRef.current,
            history: playbackHistoryRef.current,
            shuffle: shuffleRef.current,
            repeat: repeatRef.current
        });

        if (resolution.action === "stop") {
            stopPlaybackCleanly();
            return;
        }

        if (resolution.popHistoryCount > 0) {
            playbackHistoryRef.current.splice(
                Math.max(0, playbackHistoryRef.current.length - resolution.popHistoryCount),
                resolution.popHistoryCount
            );
        }

        void handlePlayTrack(resolution.track, resolution.addToHistory);
    }, [handlePlayTrack, stopPlaybackCleanly, tracksRef]);

    const handleSeek = useCallback(
        async (targetTime: number) => {
            if (!currentTrackRef.current || !isFinite(targetTime) || targetTime < 0) return;
            const dur = currentTrackRef.current.duration || 0;
            const clampedTime =
                dur > 0 ? Math.min(dur, Math.max(0, targetTime)) : Math.max(0, targetTime);

            invalidatePreparation();
            setProgress(clampedTime);
            progressRef.current = clampedTime;
            isSeekingUntilRef.current = Date.now() + 800;

            await opQueueRef.current.enqueue(async (opId) => {
                try {
                    const snapshot = await ipc.seekTo(clampedTime);
                    if (opQueueRef.current.isLatest(opId)) {
                        lastHandledFinishedSessionRef.current = null;
                        applySnapshotToUi(snapshot);
                    }
                } catch (err) {
                    isSeekingUntilRef.current = 0;
                    notify(`Seek failed: ${formatIpcError(err)}`);
                    try {
                        const actual = await ipc.getPlaybackState();
                        if (opQueueRef.current.isLatest(opId)) {
                            applySnapshotToUi(actual);
                        }
                    } catch (syncErr) {
                        console.warn("State resync after failed seek error:", syncErr);
                    }
                }
            });
        },
        [applySnapshotToUi, notify, invalidatePreparation]
    );

    const handleVolumeChange = useCallback(
        async (e: React.ChangeEvent<HTMLInputElement>) => {
            const newVol = Math.max(0, Math.min(100, parseInt(e.target.value, 10) || 0));
            fadeControllerRef.current.cancel();
            setVolume(newVol);
            if (newVol > 0) setPrevVolume(newVol);
            try {
                await applyEngineVolume(newVol / 100);
            } catch (err) {
                notify(`Volume error: ${formatIpcError(err)}`);
            }
        },
        [applyEngineVolume, notify]
    );

    const toggleMute = useCallback(async () => {
        fadeControllerRef.current.cancel();
        if (volumeRef.current > 0) {
            setPrevVolume(volumeRef.current);
            setVolume(0);
            try {
                await applyEngineVolume(0);
            } catch (e) {
                console.error("Mute failed:", e);
            }
        } else {
            const restored = prevVolume === 0 ? 25 : prevVolume;
            setVolume(restored);
            try {
                await applyEngineVolume(restored / 100);
            } catch (e) {
                console.error("Unmute failed:", e);
            }
        }
    }, [applyEngineVolume, prevVolume]);

    const setSleepTimer = useCallback(
        (minutes: number | null) => {
            if (minutes === null) {
                minuteSleepDeadlineRef.current = null;
                minuteSleepFiredRef.current = false;
                setSleepTimerRemaining(null);
                notify("Sleep timer turned off.");
            } else {
                trackSleepTimerRef.current.set(null);
                setSleepTimerTracksRemaining(null);
                minuteSleepDeadlineRef.current = Date.now() + minutes * 60_000;
                minuteSleepFiredRef.current = false;
                setSleepTimerRemaining(minutes * 60);
                notify(`Sleep timer set: ${minutes} minutes 🌙`);
            }
        },
        [notify]
    );

    const setSleepTimerTracks = useCallback(
        (tracksCount: number | null) => {
            invalidatePreparation();
            if (tracksCount === null) {
                trackSleepTimerRef.current.set(null);
                setSleepTimerTracksRemaining(null);
                notify("Track sleep timer turned off.");
            } else {
                minuteSleepDeadlineRef.current = null;
                minuteSleepFiredRef.current = false;
                setSleepTimerRemaining(null);
                trackSleepTimerRef.current.set(tracksCount);
                setSleepTimerTracksRemaining(tracksCount);
                notify(
                    `Sleep timer set: Stop after ${tracksCount} ${tracksCount === 1 ? "track" : "tracks"} 🌙`
                );
            }
        },
        [notify, invalidatePreparation]
    );

    // Minute sleep timer loop
    useEffect(() => {
        if (sleepTimerRemaining === null) return;
        const interval = window.setInterval(() => {
            const rem = computeRemainingSeconds(minuteSleepDeadlineRef.current);
            if (rem === null) {
                setSleepTimerRemaining(null);
                return;
            }
            if (rem <= 0) {
                if (!minuteSleepFiredRef.current) {
                    minuteSleepFiredRef.current = true;
                    minuteSleepDeadlineRef.current = null;
                    setSleepTimerRemaining(null);
                    fadeControllerRef.current.cancel();
                    void opQueueRef.current.enqueue(async (opId) => {
                        await fadeAudio(volumeRef.current, 0, 1800);
                        if (!opQueueRef.current.isLatest(opId)) return;
                        try {
                            const snapshot = await ipc.pauseAudio();
                            applySnapshotToUi(snapshot);
                        } catch (e) {
                            console.warn("Minute sleep timer pause failed:", e);
                            setPlaybackStatus("paused");
                            setIsPlaying(false);
                        }
                        notify("Sleep timer finished. Sweet dreams! 🌙");
                    });
                }
                return;
            }
            setSleepTimerRemaining(rem);
        }, 500);

        return () => clearInterval(interval);
    }, [sleepTimerRemaining !== null, applySnapshotToUi, fadeAudio, notify]);

    // Both seamless paths commit the previous session exactly once, after the
    // engine confirms the next track. Previewing never consumes queue/shuffle state.
    const commitSeamlessTransition = useCallback((snapshot: PlaybackStateSnapshot, next: Track) => {
        const previousSession = activeSessionIdRef.current;
        const plan = preparedRef.current;
        if (plan?.session === previousSession && plan.track.id === next.id &&
            plan.revision === revisionRef.current) {
            shuffleBagRef.current = plan.bag;
        }
        preparedRef.current = null;
        const timer = trackSleepTimerRef.current.onTrackEvent("finished", previousSession, repeatRef.current);
        if (timer.action !== "none") setSleepTimerTracksRemaining(timer.action === "expired" ? null : timer.remaining);
        if (queueRef.current[0]?.id === next.id) {
            consumeQueuedTrack(queueRef.current[0]);
        }
        if (currentTrackRef.current) {
            playbackHistoryRef.current.push(currentTrackRef.current);
            if (playbackHistoryRef.current.length > 50) playbackHistoryRef.current.shift();
        }
        const updated = { ...next, duration: snapshot.duration ?? next.duration };
        currentTrackRef.current = updated;
        setCurrentTrack(updated);
        applySnapshotToUi(snapshot);
        const loadId = ++artworkLoadIdRef.current;
        const cached = getAlbumArtSynchronous(next.path, next.id, "full");
        setAlbumArt(cached ?? null);
        if (cached === undefined) void getAlbumArtCached(next.path, next.id, "full").then(art => {
            if (artworkLoadIdRef.current === loadId) setAlbumArt(art);
        });
        recordTrackPlay(next.path, updated.duration);
        if (timer.action === "expired") stopPlaybackCleanly("Sleep timer finished. Playback stopped.");
    }, [applySnapshotToUi, recordTrackPlay, stopPlaybackCleanly, consumeQueuedTrack]);
    transitionHandlerRef.current = commitSeamlessTransition;

    // Invalidate stale preparation when user changes the next-track policy.
    useEffect(() => {
        invalidatePreparation();
    }, [shuffle, repeat, queue, sleepTimerTracksRemaining, activeContext, invalidatePreparation]);

    // Backend-confirmed playback state & completion polling
    useEffect(() => {
        if (!isPlaying || !currentTrack) return;
        let pollInFlight = false;
        let disposed = false;
        const interval = window.setInterval(async () => {
            if (pollInFlight || Date.now() < isSeekingUntilRef.current) return;
            pollInFlight = true;
            const reqSessionId = activeSessionIdRef.current;
            const reqOp = opQueueRef.current.getLatestOpId();
            try {
                const snapshot = await ipc.getPlaybackState();
                if (disposed || Date.now() < isSeekingUntilRef.current ||
                    !opQueueRef.current.isLatest(reqOp) || activeSessionIdRef.current !== reqSessionId ||
                    snapshot.session_id < reqSessionId) return;

                if (snapshot.track_id && snapshot.session_id > reqSessionId) {
                    const next = [preparedRef.current?.track, ...queueRef.current,
                        ...(contextTracksRef.current ?? []), ...tracksRef.current]
                        .find(t => t?.id === snapshot.track_id);
                    if (next) commitSeamlessTransition(snapshot, next);
                    else {
                        stopPlaybackCleanly("Playback track is no longer available.");
                        return;
                    }
                } else {
                    applySnapshotToUi(snapshot);
                }

                if (snapshot.status === "finished") {
                    if (lastHandledFinishedSessionRef.current !== snapshot.session_id) {
                        lastHandledFinishedSessionRef.current = snapshot.session_id;
                        playNext("finished");
                    }
                    return;
                }
                if (snapshot.status === "error") {
                    if (snapshot.error) notify(snapshot.error);
                    return;
                }

                const dur = snapshot.duration ?? currentTrackRef.current?.duration ?? 0;
                const remaining = dur > 0 ? dur - snapshot.position : Infinity;
                const { gapless_enabled, crossfade_secs } = dspConfigRef.current;
                // Only resolve next-track options once in the actual preparation window.
                const crossfade = crossfade_secs > 0 && remaining <= crossfade_secs;
                const gapless = crossfade_secs === 0 && gapless_enabled && remaining <= 3;
                if (snapshot.status !== "playing" || (!crossfade && !gapless) || remaining <= 0.25 ||
                    trackSleepTimerRef.current.getRemaining() === 1 || repeatRef.current === "one" ||
                    preparedRef.current?.session === snapshot.session_id) return;

                const bag = shuffleBagRef.current.fork();
                const result = resolveNextTrack({
                    allTracks: contextTracksRef.current ?? tracksRef.current,
                    currentTrack: currentTrackRef.current, queue: queueRef.current,
                    repeat: repeatRef.current, shuffle: shuffleRef.current,
                    reason: "finished", shuffleBag: bag
                });
                if (result.action !== "play" || result.track.id === currentTrackRef.current?.id) return;
                const plan = { session: snapshot.session_id, revision: revisionRef.current, track: result.track,
                    bag, consumeQueue: result.consumeQueue };
                preparedRef.current = plan;
                if (crossfade) {
                    void opQueueRef.current.enqueue(async opId => {
                        if (!opQueueRef.current.isLatest(opId) || preparedRef.current !== plan) return;
                        try {
                            const next = await ipc.crossfadeToTrack(plan.track.id ?? null, plan.track.path,
                                Math.min(crossfade_secs, remaining), plan.session, plan.revision);
                            if (opQueueRef.current.isLatest(opId)) commitSeamlessTransition(next, plan.track);
                        } catch (err) {
                            if (preparedRef.current === plan) preparedRef.current = null;
                            console.warn("Crossfade failed; normal completion will recover:", err);
                        }
                    });
                } else {
                    void ipc.queueNextGapless(plan.track.id ?? null, plan.track.path, plan.session, plan.revision)
                        .then(ok => { if (!ok && preparedRef.current === plan) preparedRef.current = null; })
                        .catch(err => {
                            if (preparedRef.current === plan) preparedRef.current = null;
                            console.warn("Gapless preparation failed:", err);
                        });
                }
            } catch (err) {
                console.warn("Playback state poll error:", err);
            } finally {
                pollInFlight = false;
            }
        }, 250);
        return () => { disposed = true; clearInterval(interval); };
    }, [isPlaying, currentTrack?.path, playNext, notify, applySnapshotToUi, commitSeamlessTransition, stopPlaybackCleanly, tracksRef]);

    const addToQueue = useCallback((track: Track) => {
        updateQueue(previous => [...previous, { ...track }]);
        notify(`Added "${track.title}" to queue`);
    }, [notify, updateQueue]);

    const insertNext = useCallback((track: Track) => {
        updateQueue(previous => [{ ...track }, ...previous]);
        notify(`Playing "${track.title}" next`);
    }, [notify, updateQueue]);

    const removeFromQueue = useCallback((idx: number) => {
        updateQueue(previous => previous.filter((_, i) => i !== idx));
    }, [updateQueue]);

    const moveInQueue = useCallback((from: number, to: number) => {
        updateQueue(previous => moveQueueItem(previous, from, to));
    }, [updateQueue]);

    const clearQueue = useCallback(() => {
        updateQueue(previous => previous.length ? [] : previous);
    }, [updateQueue]);

    const playQueuedTrack = useCallback((idx: number) => {
        const track = queueRef.current[idx];
        if (!track) return;
        void handlePlayTrack(track, true, undefined, undefined, () => consumeQueuedTrack(track));
    }, [handlePlayTrack, consumeQueuedTrack]);

    const applyEditedTrack = useCallback((updated: Track) => {
        const matches = (track: Track) => track.id === updated.id || track.path === updated.path;
        invalidatePreparation();
        if (contextTracksRef.current) {
            const replaced = contextTracksRef.current.map(track => matches(track) ? { ...track, ...updated } : track);
            contextTracksRef.current = activeContext.kind === "album" ? orderAlbumTracks(replaced) : replaced;
        }
        playbackHistoryRef.current = playbackHistoryRef.current.map(track => matches(track) ? { ...track, ...updated } : track);
        updateQueue(previous => previous.some(matches) ? previous.map(track => matches(track) ? { ...track, ...updated } : track) : previous);
        const current = currentTrackRef.current;
        if (current && matches(current)) {
            const next = { ...current, ...updated };
            currentTrackRef.current = next;
            setCurrentTrack(next);
            const request = ++artworkLoadIdRef.current;
            setAlbumArt(null);
            void getAlbumArtCached(next.path, next.id, "full").then(art => {
                if (request === artworkLoadIdRef.current) setAlbumArt(art);
            });
        }
    }, [activeContext.kind, invalidatePreparation, updateQueue]);

    return {
        currentTrack,
        currentTrackRef,
        albumArt,
        playbackStatus,
        isPlaying,
        progress,
        progressRef,
        volume,
        shuffle,
        setShuffle,
        repeat,
        setRepeat,
        queue,
        sleepTimerRemaining,
        sleepTimerTracksRemaining,
        handlePlayTrack,
        activeContext,
        setActiveContext,
        togglePause,
        playNext,
        playPrev,
        handleSeek,
        handleVolumeChange,
        toggleMute,
        setSleepTimer,
        setSleepTimerTracks,
        addToQueue,
        insertNext,
        removeFromQueue,
        moveInQueue,
        clearQueue,
        playQueuedTrack,
        refreshDspConfig,
        applyEditedTrack
    };
}
