import { ipc } from "./services/ipc";
import { preferencesStorage, STORAGE_KEYS } from "./services/persistence";
import { Track, SongLyrics, LyricLine, LyricsSource } from "./types";

const LYRICS_CACHE_PREFIX = "aura_lyrics_v1_";

interface LrclibResponse {
    id: number;
    trackName: string;
    artistName: string;
    albumName?: string;
    duration?: number;
    instrumental?: boolean;
    plainLyrics?: string;
    syncedLyrics?: string;
}

/**
 * Parses LRC text into timed LyricLine objects.
 * Supports [mm:ss.xx], [mm:ss.xxx], [mm:ss], [offset:+-ms],
 * multiple timestamps per line, and plain text fallback.
 */
export function parseLrc(text: string, durationSeconds = 0): {
    lines: LyricLine[];
    isSynced: boolean;
    plainLyrics: string;
} {
    if (!text || !text.trim()) {
        return { lines: [], isSynced: false, plainLyrics: "" };
    }

    const durationMs = durationSeconds > 0 ? durationSeconds * 1000 : 0;

    // Check for [offset: +/-ms]
    let offsetMs = 0;
    const offsetMatch = text.match(/\[offset:\s*([+-]?\d{1,7})\s*\]/i);
    if (offsetMatch) {
        offsetMs = parseInt(offsetMatch[1], 10) || 0;
    }

    const stampRegex = /\[(\d{1,3}):([0-5]\d)(?:\.(\d{1,3}))?\]/g;
    const rawLines = text.split(/\r?\n/);
    const parsedEntries: { start: number; text: string }[] = [];

    for (const rawLine of rawLines) {
        // Skip metadata header tags like [ar: ...], [ti: ...], [al: ...]
        if (/^\[(ti|ar|al|by|offset|length|re|ve):/i.test(rawLine.trim())) {
            continue;
        }

        stampRegex.lastIndex = 0;
        let match: RegExpExecArray | null;
        const starts: number[] = [];
        let lastIndex = 0;

        while ((match = stampRegex.exec(rawLine)) !== null) {
            const minutes = parseInt(match[1], 10);
            const seconds = parseInt(match[2], 10);
            const fraction = match[3] || "0";
            // Normalise milliseconds (e.g. .5 -> 500, .50 -> 500, .500 -> 500)
            const ms = parseInt(fraction.padEnd(3, "0").slice(0, 3), 10);

            const timestamp = (minutes * 60 + seconds) * 1000 + ms - offsetMs;
            starts.push(Math.max(0, timestamp));
            lastIndex = stampRegex.lastIndex;
        }

        const words = rawLine.slice(lastIndex).trim();

        if (starts.length > 0) {
            for (const start of starts) {
                parsedEntries.push({ start, text: words });
            }
        }
    }

    // If timed entries were found, assemble synced lyric lines
    if (parsedEntries.length > 0) {
        // Sort by start timestamp ascending
        parsedEntries.sort((a, b) => a.start - b.start);

        // Merge identical timestamps (e.g., dual language / translation lines)
        const merged: { start: number; text: string }[] = [];
        for (const entry of parsedEntries) {
            if (merged.length > 0 && merged[merged.length - 1].start === entry.start) {
                merged[merged.length - 1].text += "\n" + entry.text;
            } else {
                merged.push({ ...entry });
            }
        }

        // Calculate end times: next line's start or start + 5s (capped by song duration)
        const lines: LyricLine[] = merged.map((entry, i) => {
            let end = 0;
            if (i + 1 < merged.length) {
                end = merged[i + 1].start;
            } else if (durationMs > entry.start) {
                end = durationMs;
            } else {
                end = entry.start + 5000;
            }
            return {
                start: entry.start,
                end,
                text: entry.text
            };
        });

        const hasNonEmptyWords = lines.some(l => l.text.trim().length > 0);
        if (hasNonEmptyWords) {
            const plain = lines.map(l => l.text).filter(Boolean).join("\n");
            return { lines, isSynced: true, plainLyrics: plain };
        }
    }

    // Plain text fallback (no timestamps found)
    const plainLines: LyricLine[] = rawLines
        .map(line => line.trim())
        .filter(line => !/^\[(ti|ar|al|by|offset|length):/i.test(line))
        .map(line => ({
            start: -1,
            end: -1,
            text: line
        }));

    const plainText = plainLines.map(l => l.text).join("\n").trim();
    return {
        lines: plainLines,
        isSynced: false,
        plainLyrics: plainText
    };
}

/**
 * Removes noisy metadata tags like (feat. ...), [Remastered], etc.
 * to improve search hit rates on external lyrics databases.
 */
export function cleanQuery(title: string, artist: string): { cleanTitle: string; cleanArtist: string } {
    const cleanTitle = title
        .replace(/\s*[\(\[](?:feat|ft|featuring)[^\)\]]*[\)\]]/gi, "")
        .replace(/\s*[\(\[](?:official|audio|video|lyrics|hd|4k|music video|lyric video|remaster|remastered|\d{4} remaster)[^\)\]]*[\)\]]/gi, "")
        .replace(/\s*-\s*(?:remastered|live|mono|stereo|bonus track)/gi, "")
        .trim();

    const cleanArtist = artist
        .replace(/\s*[\(\[](?:feat|ft|featuring)[^\)\]]*[\)\]]/gi, "")
        .replace(/\s*(?:feat\.|ft\.|featuring).*$/gi, "")
        .trim();

    return {
        cleanTitle: cleanTitle || title,
        cleanArtist: cleanArtist || artist
    };
}

const LRCLIB_TIMEOUT_MS = 8000;
const MAX_LRCLIB_LYRICS_LENGTH = 512 * 1024;
let activeLrclibController: AbortController | null = null;

export function cancelInFlightLyricsRequests(): void {
    if (activeLrclibController) {
        activeLrclibController.abort();
        activeLrclibController = null;
    }
}

function validateLrclibItem(item: unknown): LrclibResponse | null {
    if (!item || typeof item !== "object") return null;
    const obj = item as Record<string, unknown>;
    const syncedLyrics =
        typeof obj.syncedLyrics === "string" && obj.syncedLyrics.length <= MAX_LRCLIB_LYRICS_LENGTH
            ? obj.syncedLyrics
            : undefined;
    const plainLyrics =
        typeof obj.plainLyrics === "string" && obj.plainLyrics.length <= MAX_LRCLIB_LYRICS_LENGTH
            ? obj.plainLyrics
            : undefined;
    const duration =
        typeof obj.duration === "number" && Number.isFinite(obj.duration) && obj.duration >= 0
            ? obj.duration
            : undefined;
    const instrumental = typeof obj.instrumental === "boolean" ? obj.instrumental : undefined;

    if (!syncedLyrics && !plainLyrics && !instrumental) {
        return null;
    }
    const id = typeof obj.id === "number" && Number.isFinite(obj.id) ? obj.id : 0;
    const trackName = typeof obj.trackName === "string" ? obj.trackName : "";
    const artistName = typeof obj.artistName === "string" ? obj.artistName : "";
    return { id, trackName, artistName, syncedLyrics, plainLyrics, duration, instrumental };
}

function createLrclibRequestSignal(externalSignal?: AbortSignal): {
    signal: AbortSignal;
    cleanup: () => void;
} {
    cancelInFlightLyricsRequests();
    const controller = new AbortController();
    activeLrclibController = controller;

    const timeoutId = setTimeout(() => controller.abort(), LRCLIB_TIMEOUT_MS);
    const onExternalAbort = () => controller.abort();

    if (externalSignal) {
        if (externalSignal.aborted) {
            controller.abort();
        } else {
            externalSignal.addEventListener("abort", onExternalAbort, { once: true });
        }
    }

    return {
        signal: controller.signal,
        cleanup: () => {
            clearTimeout(timeoutId);
            if (externalSignal) {
                externalSignal.removeEventListener("abort", onExternalAbort);
            }
            if (activeLrclibController === controller) {
                activeLrclibController = null;
            }
        }
    };
}

/**
 * Fetches lyrics from LRCLIB with exact match lookup and search fallback.
 * Respects offline mode and explicit online-lyrics opt-in.
 */
export async function fetchLrclib(
    title: string,
    artist: string,
    album?: string,
    duration?: number,
    externalSignal?: AbortSignal
): Promise<{ rawLrc?: string; plainLyrics?: string; isSynced: boolean } | null> {
    if (!canUseOnlineLyrics()) {
        return null;
    }

    const dur = Math.round(duration || 0);
    const { signal, cleanup } = createLrclibRequestSignal(externalSignal);

    try {
        // 1. Try exact match lookup (only metadata: title, artist, album, duration — never paths or audio)
        try {
            const params = new URLSearchParams({
                track_name: title,
                artist_name: artist
            });
            if (dur > 0) params.set("duration", dur.toString());
            if (album && album.trim()) params.set("album_name", album.trim());

            const res = await fetch(`https://lrclib.net/api/get?${params.toString()}`, {
                headers: {
                    "User-Agent": "Aura/0.1.0 (music player)",
                    Accept: "application/json"
                },
                signal
            });

            if (res.ok) {
                const rawJson: unknown = await res.json();
                const data = validateLrclibItem(rawJson);
                if (data?.syncedLyrics && data.syncedLyrics.trim()) {
                    return {
                        rawLrc: data.syncedLyrics,
                        plainLyrics: data.plainLyrics || "",
                        isSynced: true
                    };
                }
                if (data?.plainLyrics && data.plainLyrics.trim()) {
                    return {
                        plainLyrics: data.plainLyrics,
                        isSynced: false
                    };
                }
            }
        } catch (err: any) {
            if (err?.name === "AbortError") throw err;
            console.warn("LRCLIB exact lookup error:", err);
        }

        // 2. Try cleaned query lookup on /api/get
        const { cleanTitle, cleanArtist } = cleanQuery(title, artist);
        if (cleanTitle !== title || cleanArtist !== artist) {
            try {
                const params = new URLSearchParams({
                    track_name: cleanTitle,
                    artist_name: cleanArtist
                });
                if (dur > 0) params.set("duration", dur.toString());

                const res = await fetch(`https://lrclib.net/api/get?${params.toString()}`, {
                    headers: {
                        "User-Agent": "Aura/0.1.0 (music player)",
                        Accept: "application/json"
                    },
                    signal
                });

                if (res.ok) {
                    const rawJson: unknown = await res.json();
                    const data = validateLrclibItem(rawJson);
                    if (data?.syncedLyrics && data.syncedLyrics.trim()) {
                        return {
                            rawLrc: data.syncedLyrics,
                            plainLyrics: data.plainLyrics || "",
                            isSynced: true
                        };
                    }
                    if (data?.plainLyrics && data.plainLyrics.trim()) {
                        return {
                            plainLyrics: data.plainLyrics,
                            isSynced: false
                        };
                    }
                }
            } catch (err: any) {
                if (err?.name === "AbortError") throw err;
                console.warn("LRCLIB cleaned lookup error:", err);
            }
        }

        // 3. Fallback to /api/search
        try {
            const searchParams = new URLSearchParams({
                track_name: cleanTitle,
                artist_name: cleanArtist
            });

            const res = await fetch(`https://lrclib.net/api/search?${searchParams.toString()}`, {
                headers: {
                    "User-Agent": "Aura/0.1.0 (music player)",
                    Accept: "application/json"
                },
                signal
            });

            if (res.ok) {
                const rawJson: unknown = await res.json();
                if (Array.isArray(rawJson)) {
                    const validResults = rawJson
                        .map(validateLrclibItem)
                        .filter((item): item is LrclibResponse => item !== null);
                    if (validResults.length > 0) {
                        const sorted = validResults.sort((a, b) => {
                            const aSynced = a.syncedLyrics ? 1 : 0;
                            const bSynced = b.syncedLyrics ? 1 : 0;
                            if (aSynced !== bSynced) return bSynced - aSynced;

                            if (dur > 0) {
                                const aDiff = Math.abs((a.duration || 0) - dur);
                                const bDiff = Math.abs((b.duration || 0) - dur);
                                return aDiff - bDiff;
                            }
                            return 0;
                        });

                        const best = sorted[0];
                        if (best.syncedLyrics && best.syncedLyrics.trim()) {
                            return {
                                rawLrc: best.syncedLyrics,
                                plainLyrics: best.plainLyrics || "",
                                isSynced: true
                            };
                        }
                        if (best.plainLyrics && best.plainLyrics.trim()) {
                            return {
                                plainLyrics: best.plainLyrics,
                                isSynced: false
                            };
                        }
                    }
                }
            }
        } catch (err: any) {
            if (err?.name === "AbortError") throw err;
            console.warn("LRCLIB search fallback error:", err);
        }

        return null;
    } finally {
        cleanup();
    }
}

/**
 * Cache management in localStorage
 */
function getFromCache(trackPath: string): SongLyrics | null {
    try {
        const key = LYRICS_CACHE_PREFIX + trackPath;
        const raw = localStorage.getItem(key);
        if (raw) {
            return JSON.parse(raw);
        }
    } catch (e) {
        // Ignore JSON/storage errors
    }
    return null;
}

async function saveToCache(track: Track, lyrics: SongLyrics): Promise<void> {
    if (!track.id) return;
    try {
        await ipc.saveCachedLyrics(track.id, lyrics.source, lyrics.isSynced, lyrics.rawLrc ?? null, lyrics.plainLyrics ?? null);
        // Retain legacy data until SQLite confirms the write.
        localStorage.removeItem(LYRICS_CACHE_PREFIX + track.path);
        const index: string[] = JSON.parse(localStorage.getItem("aura_lyrics_index") || "[]");
        localStorage.setItem("aura_lyrics_index", JSON.stringify(index.filter(p => p !== track.path)));
    } catch (err) {
        console.warn("Could not cache lyrics in SQLite:", err);
    }
}

export async function getLyricsOffset(track: Track): Promise<number> {
    const legacy = preferencesStorage.getLyricOffset(track.path);
    if (!track.id) return legacy;
    const cached = await ipc.getCachedLyrics(track.id);
    if (legacy !== 0 && (!cached || cached.offset_ms === 0)) {
        await ipc.setLyricsOffset(track.id, Math.max(-60_000, Math.min(60_000, legacy)));
        localStorage.removeItem(STORAGE_KEYS.LYRIC_OFFSET_PREFIX + track.path);
        return legacy;
    }
    return cached?.offset_ms ?? 0;
}

export async function setLyricsOffset(track: Track, offset: number): Promise<void> {
    if (!track.id) return;
    await ipc.setLyricsOffset(track.id, offset);
    localStorage.removeItem(STORAGE_KEYS.LYRIC_OFFSET_PREFIX + track.path);
}

/**
 * Privacy setting: Offline-only mode.
 * Defaults to true for new installations to prioritize offline operation.
 */
export function isOfflineModeEnabled(): boolean {
    const val = localStorage.getItem("aura_offline_mode");
    return val !== "false";
}

export function setOfflineModeEnabled(enabled: boolean): void {
    preferencesStorage.setPreference(STORAGE_KEYS.OFFLINE_MODE, enabled ? "true" : "false");
    if (enabled) {
        cancelInFlightLyricsRequests();
    }
}

/**
 * User setting: Explicit opt-in for looking up missing lyrics on LRCLIB.
 * Defaults to false for new installations.
 */
export function isLrclibFallbackEnabled(): boolean {
    const val = localStorage.getItem("aura_lyrics_fallback");
    return val === "true";
}

export function setLrclibFallbackEnabled(enabled: boolean): void {
    preferencesStorage.setPreference(STORAGE_KEYS.ONLINE_LYRICS, enabled ? "true" : "false");
    if (!enabled) {
        cancelInFlightLyricsRequests();
    }
}

export function canUseOnlineLyrics(): boolean {
    return !isOfflineModeEnabled() && isLrclibFallbackEnabled();
}

/**
 * Clears cached lyrics from localStorage.
 */
export async function clearLyricsCache(): Promise<number> {
    cancelInFlightLyricsRequests();
    const removed = await ipc.clearLyricsCache();
    try {
        const index: string[] = JSON.parse(localStorage.getItem("aura_lyrics_index") || "[]");
        for (const path of index) localStorage.removeItem(LYRICS_CACHE_PREFIX + path);
        localStorage.removeItem("aura_lyrics_index");
    } catch { /* malformed legacy index */ }
    return removed;
}

export function getCachedLyricsCount(): Promise<number> {
    return ipc.countCachedLyrics();
}

/**
 * Main offline-first lyrics resolver:
 * 1. Checks SQLite cache (and migrates legacy entries on demand)
 * 2. Checks local file: sidecar .lrc or embedded audio tags (ID3/Vorbis/MP4) via Rust
 * 3. Falls back to online provider (LRCLIB) if offline data is absent and fallback is enabled
 * 4. Automatically caches any fetched lyrics for subsequent offline play
 */
export async function getTrackLyrics(
    track: Track,
    forceRefresh = false,
    signal?: AbortSignal
): Promise<SongLyrics | null> {
    if (!track || !track.path) return null;

    // 1. Check local cache (unless force-refreshing)
    if (!forceRefresh) {
        if (track.id) {
            try {
                const cached = await ipc.getCachedLyrics(track.id);
                const raw = cached?.raw_lrc ?? cached?.plain_lyrics;
                if (cached && raw) {
                    const parsed = parseLrc(raw, track.duration);
                    return { trackPath: track.path, source: cached.source as LyricsSource,
                        isSynced: parsed.isSynced, rawLrc: cached.raw_lrc ?? undefined,
                        plainLyrics: parsed.plainLyrics, lines: parsed.lines };
                }
            } catch (err) { console.warn("SQLite lyrics lookup failed:", err); }
        }
        const legacy = getFromCache(track.path);
        if (legacy && (legacy.lines?.length > 0 || legacy.plainLyrics)) {
            await saveToCache(track, legacy);
            return legacy;
        }
    }

    // 2. Check local audio file metadata or sidecar .lrc file via Rust backend
    try {
        const localResult = await ipc.getLyrics(track.id ?? null, track.path);

        if (localResult && localResult.lyrics && localResult.lyrics.trim()) {
            const parsed = parseLrc(localResult.lyrics, track.duration);
            const lyricsObj: SongLyrics = {
                trackPath: track.path,
                source: (localResult.source === "sidecar" ? "sidecar" : "embedded") as LyricsSource,
                isSynced: parsed.isSynced,
                rawLrc: parsed.isSynced ? localResult.lyrics : undefined,
                plainLyrics: parsed.plainLyrics,
                lines: parsed.lines
            };
            await saveToCache(track, lyricsObj);
            return lyricsObj;
        }
    } catch (err) {
        console.warn("Local lyrics read error:", err);
    }

    // 3. Third-party online fallback (LRCLIB), only if offline mode is off and user opted in
    if (canUseOnlineLyrics()) {
        try {
            const onlineResult = await fetchLrclib(
                track.title,
                track.artist,
                track.album,
                track.duration,
                signal
            );

            if (onlineResult) {
                const parsed = onlineResult.rawLrc
                    ? parseLrc(onlineResult.rawLrc, track.duration)
                    : parseLrc(onlineResult.plainLyrics || "", track.duration);

                const lyricsObj: SongLyrics = {
                    trackPath: track.path,
                    source: "lrclib",
                    isSynced: parsed.isSynced,
                    rawLrc: onlineResult.rawLrc,
                    plainLyrics: parsed.plainLyrics || onlineResult.plainLyrics,
                    lines: parsed.lines
                };
                await saveToCache(track, lyricsObj);
                return lyricsObj;
            }
        } catch (err: any) {
            if (err?.name === "AbortError") throw err;
            console.warn("Online lyrics fetch error:", err);
        }
    }

    return null;
}

/**
 * Manually import an LRC file for a track (persisted to cache + sidecar .lrc file).
 */
export async function importLyricsForTrack(
    track: Track,
    lrcText: string,
    overwrite = false
): Promise<SongLyrics> {
    const parsed = parseLrc(lrcText, track.duration);
    const lyricsObj: SongLyrics = {
        trackPath: track.path,
        source: "imported",
        isSynced: parsed.isSynced,
        rawLrc: parsed.isSynced ? lrcText : undefined,
        plainLyrics: parsed.plainLyrics,
        lines: parsed.lines
    };

    // Save as sidecar .lrc file next to the track on disk
    await ipc.saveLyricsSidecar(track.id ?? null, track.path, lrcText, overwrite);

    // Save to cache only after sidecar write succeeds
    await saveToCache(track, lyricsObj);

    return lyricsObj;
}

