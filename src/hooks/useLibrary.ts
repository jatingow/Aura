import { useState, useEffect, useRef, useCallback } from "react";
import { listen } from "@tauri-apps/api/event";
import {
    LegacyMigrationPayload,
    MusicFolderRecord,
    PlaylistSummary,
    ScanProgressEvent,
    Track
} from "../types";
import { ipc, formatIpcError } from "../services/ipc";
import { libraryStorage, preferencesStorage, STORAGE_KEYS } from "../services/persistence";
import { normalizeTrackPath } from "../playbackController";
import { clearArtworkCache } from "../utils";
import { loadTrackPages } from "../services/libraryQueries";

function buildLegacyMigrationPayload(): LegacyMigrationPayload {
    const tracks = libraryStorage.getTracks().map((t) => ({
        title: t.title,
        artist: t.artist,
        album: t.album,
        path: t.path,
        duration: t.duration,
        playCount: t.playCount,
        lastPlayed: t.lastPlayed
    }));
    const favorites = libraryStorage.getFavorites();

    const lyrics_cache: LegacyMigrationPayload["lyrics_cache"] = [];
    const lyric_offsets: Record<string, number> = {};
    const preferences: Record<string, string> = {};

    try {
        const index: string[] = JSON.parse(
            localStorage.getItem("aura_lyrics_index") || "[]"
        );
        for (const p of index) {
            const raw = localStorage.getItem(`aura_lyrics_v1_${p}`);
            if (raw) {
                const parsed = JSON.parse(raw);
                if (parsed && typeof parsed.trackPath === "string") {
                    lyrics_cache.push(parsed);
                }
            }
        }
        for (let i = 0; i < localStorage.length; i++) {
            const key = localStorage.key(i);
            if (key && key.startsWith(STORAGE_KEYS.LYRIC_OFFSET_PREFIX)) {
                const trackPath = key.slice(STORAGE_KEYS.LYRIC_OFFSET_PREFIX.length);
                const val = parseInt(localStorage.getItem(key) || "0", 10);
                if (Number.isFinite(val) && val !== 0) {
                    lyric_offsets[trackPath] = val;
                }
            }
        }
        for (const prefKey of [
            STORAGE_KEYS.BASE_THEME,
            STORAGE_KEYS.ACCENT_COLOR,
            STORAGE_KEYS.FADE_DURATION,
            STORAGE_KEYS.OFFLINE_MODE,
            STORAGE_KEYS.ONLINE_LYRICS
        ]) {
            const val = localStorage.getItem(prefKey);
            if (val !== null) preferences[prefKey] = val;
        }
    } catch {
        // Ignore malformed legacy localStorage entries
    }

    return { tracks, favorites, lyrics_cache, lyric_offsets, preferences };
}

function normalizeDbTrack(t: Track): Track {
    return {
        ...t,
        playCount: t.play_count ?? t.playCount ?? 0,
        lastPlayed: t.last_played ?? t.lastPlayed ?? undefined
    };
}

export function useLibrary(notify: (msg: string) => void) {
    const [tracks, setTracks] = useState<Track[]>([]);
    const [favorites, setFavorites] = useState<string[]>([]);
    const [musicFolders, setMusicFolders] = useState<MusicFolderRecord[]>([]);
    const [playlists, setPlaylists] = useState<PlaylistSummary[]>([]);
    const [scanPath, setScanPath] = useState<string>(() => preferencesStorage.getScanPath());
    const [isScanning, setIsScanning] = useState(false);
    const [scanProgress, setScanProgress] = useState<ScanProgressEvent | null>(null);

    const tracksRef = useRef(tracks);
    tracksRef.current = tracks;

    useEffect(() => {
        preferencesStorage.setScanPath(scanPath);
    }, [scanPath]);

    const refreshGeneration = useRef(0);
    const refreshFromDb = useCallback(async () => {
        const generation = ++refreshGeneration.current;
        const isCurrent = () => generation === refreshGeneration.current;
        try {
            const [allTracks, favs, folders, pls] = await Promise.all([
                loadTrackPages(ipc.queryTracks, { available_only: true }, isCurrent),
                ipc.listFavorites(),
                ipc.listMusicFolders(),
                ipc.listPlaylists()
            ]);
            if (!isCurrent()) return;
            setTracks(allTracks.map(normalizeDbTrack));
            setFavorites(favs.map((t) => t.path));
            setMusicFolders(folders);
            setPlaylists(pls);
            if (folders.length > 0 && !folders.some((f) => f.path === scanPath)) {
                setScanPath(folders[0].path);
            }
        } catch (err) {
            console.warn("Failed to load library from SQLite:", err);
        }
    }, [scanPath]);

    useEffect(() => {
        let cancelled = false;
        async function bootstrap() {
            try {
                const payload = buildLegacyMigrationPayload();
                await ipc.migrateLegacyData(payload);
                await preferencesStorage.hydrate();
            } catch (err) {
                console.warn("Legacy migration notice:", err);
            }
            if (!cancelled) {
                if (!scanPath) {
                    const defaultDir = await ipc.getDefaultMusicDirectory().catch(() => null);
                    if (defaultDir && !cancelled) {
                        setScanPath(defaultDir);
                    }
                }
                await refreshFromDb();
            }
        }
        void bootstrap();
        return () => {
            cancelled = true;
            ++refreshGeneration.current;
        };
    }, []);

    useEffect(() => {
        const unlistenHistory = listen<Track>("track-history-updated", ({ payload }) => {
            const updated = normalizeDbTrack(payload);
            setTracks(prev => prev.map(t => t.id === updated.id ? updated : t));
        });
        const unlistenUpdated = listen("library-updated", () => {
            clearArtworkCache();
            void refreshFromDb();
        });
        const unlistenProgress = listen<ScanProgressEvent>("scan-progress", (event) => {
            setScanProgress(event.payload);
            if (event.payload.finished) {
                void refreshFromDb();
            }
        });
        return () => {
            void unlistenHistory.then((fn) => fn());
            void unlistenUpdated.then((fn) => fn());
            void unlistenProgress.then((fn) => fn());
        };
    }, [refreshFromDb]);

    const applyEditedTrack = useCallback((track: Track) => {
        // Supersede any library query started before the edit completed.
        ++refreshGeneration.current;
        const updated = normalizeDbTrack(track);
        const replace = (previous: Track[]) => previous.map(t => t.id === updated.id ? updated : t);
        tracksRef.current = replace(tracksRef.current);
        setTracks(replace);
    }, []);

    const toggleFavorite = useCallback(
        async (path: string) => {
            const norm = normalizeTrackPath(path);
            const match = tracksRef.current.find((t) => normalizeTrackPath(t.path) === norm);
            if (!match?.id) {
                notify("Track must be scanned into the library before favoriting.");
                return;
            }
            try {
                const isFav = await ipc.toggleFavorite(match.id);
                setFavorites((prev) =>
                    isFav ? (prev.includes(match.path) ? prev : [match.path, ...prev]) : prev.filter((p) => normalizeTrackPath(p) !== norm)
                );
                notify(isFav ? "Added to Liked Songs ♥" : "Removed from Liked Songs");
            } catch (err) {
                notify(`Could not update favorite: ${formatIpcError(err)}`);
            }
        },
        [notify]
    );

    const recordTrackPlay = useCallback((path: string, resolvedDuration: number) => {
        const norm = normalizeTrackPath(path);
        setTracks((prev) =>
            prev.map((t) =>
                normalizeTrackPath(t.path) === norm
                    ? {
                          ...t,
                          duration: resolvedDuration
                      }
                    : t
            )
        );
    }, []);

    const clearHistory = useCallback(async () => {
        try {
            await ipc.clearListeningHistory();
            setTracks((prev) =>
                prev.map(({ playCount: _pc, play_count: _p2, legacy_play_count: _lp, lastPlayed: _l, last_played: _l2, ...rest }) => rest)
            );
        } catch (err) {
            notify(`Could not clear history: ${formatIpcError(err)}`);
        }
    }, [notify]);

    const addMusicFolder = useCallback(
        async () => {
            const authorized = await ipc.authorizeMusicDirectory();
            if (!authorized) return null;
            setScanPath(authorized);
            await refreshFromDb();
            return authorized;
        },
        [refreshFromDb]
    );

    const removeMusicFolder = useCallback(
        async (folderId: number) => {
            try {
                await ipc.removeMusicFolder(folderId);
                await refreshFromDb();
                notify("Music folder removed from library (files on disk were not deleted).");
            } catch (err) {
                notify(`Could not remove folder: ${formatIpcError(err)}`);
            }
        },
        [notify, refreshFromDb]
    );

    const handleScan = useCallback(async () => {
        if (!scanPath.trim() && musicFolders.length === 0) {
            notify("Select a valid music folder first.");
            return;
        }
        setIsScanning(true);
        setScanProgress(null);
        try {
            if (musicFolders.length > 0) {
                const results = await ipc.scanAllFolders();
                await refreshFromDb();
                const totals = results.reduce(
                    (acc, r) => ({
                        added: acc.added + r.added,
                        updated: acc.updated + r.updated,
                        unchanged: acc.unchanged + r.unchanged
                    }),
                    { added: 0, updated: 0, unchanged: 0 }
                );
                notify(
                    `Sync complete: ${totals.added} added, ${totals.updated} updated, ${totals.unchanged} unchanged.`
                );
            } else {
                const result = await ipc.scanDirectory(scanPath);
                await refreshFromDb();
                notify(`Scanned ${result.scanned} tracks: ${result.added} added, ${result.updated} updated, ${result.unchanged} unchanged.`);
            }
        } catch (error) {
            const msg = formatIpcError(error);
            if (msg.includes("UNAUTHORIZED_DIRECTORY")) {
                notify(
                    "Music folder needs authorization. Open Settings and add/re-authorize your music folder."
                );
            } else {
                notify(`Library scan error: ${msg}`);
            }
        } finally {
            setIsScanning(false);
        }
    }, [musicFolders.length, notify, refreshFromDb, scanPath]);

    const cancelScan = useCallback(async () => {
        try {
            await ipc.cancelScan();
            notify("Scan cancellation requested.");
        } catch (err) {
            console.warn("Cancel scan failed:", err);
        }
    }, [notify]);

    return {
        tracks,
        tracksRef,
        favorites,
        musicFolders,
        playlists,
        scanPath,
        setScanPath,
        isScanning,
        scanProgress,
        handleScan,
        cancelScan,
        addMusicFolder,
        removeMusicFolder,
        refreshFromDb,
        applyEditedTrack,
        toggleFavorite,
        recordTrackPlay,
        clearHistory
    };
}
