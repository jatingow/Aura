import { ipc } from "./services/ipc";

export type ArtworkVariant = "thumb" | "full";

export function formatTime(seconds: number): string {
    if (!seconds || isNaN(seconds) || seconds < 0) return "0:00";
    const m = Math.floor(seconds / 60);
    const s = Math.floor(seconds % 60).toString().padStart(2, "0");
    return `${m}:${s}`;
}

export function formatCount(count: number): string {
    if (!count) return "0";
    if (count >= 1000000) return (count / 1000000).toFixed(1).replace(/\.0$/, "") + "M";
    if (count >= 1000) return (count / 1000).toFixed(1).replace(/\.0$/, "") + "K";
    return count.toString();
}

export function normalizePathKey(path: string): string {
    return path.trim().replace(/\\/g, "/").toLowerCase();
}

interface CacheEntry {
    value: string | null;
    bytes: number;
    expiresAt: number | null; // null for positive hits, timestamp for negative hits
}

export class ArtworkLruCache {
    private cache = new Map<string, CacheEntry>();
    private currentBytes = 0;
    private readonly maxEntries: number;
    private readonly maxBytes: number;
    private readonly negativeTtlMs: number;

    constructor(
        maxEntries = 200,
        maxBytes = 24 * 1024 * 1024,
        negativeTtlMs = 60_000
    ) {
        this.maxEntries = maxEntries;
        this.maxBytes = maxBytes;
        this.negativeTtlMs = negativeTtlMs;
    }

    public get(key: string, nowMs = Date.now()): string | null | undefined {
        const entry = this.cache.get(key);
        if (!entry) return undefined;

        if (entry.expiresAt !== null && nowMs >= entry.expiresAt) {
            this.delete(key);
            return undefined;
        }

        // Genuine LRU: refresh access order on hit
        this.cache.delete(key);
        this.cache.set(key, entry);
        return entry.value;
    }

    public set(key: string, value: string | null, nowMs = Date.now()): void {
        if (this.cache.has(key)) {
            this.delete(key);
        }

        const bytes = value ? value.length * 2 : 64; // approximate UTF-16 memory footprint
        if (bytes > this.maxBytes) {
            return;
        }

        const entry: CacheEntry = {
            value,
            bytes,
            expiresAt: value === null ? nowMs + this.negativeTtlMs : null
        };

        this.cache.set(key, entry);
        this.currentBytes += bytes;

        while (
            (this.cache.size > this.maxEntries || this.currentBytes > this.maxBytes) &&
            this.cache.size > 0
        ) {
            const oldestKey = this.cache.keys().next().value;
            if (!oldestKey) break;
            this.delete(oldestKey);
        }
    }

    public delete(key: string): void {
        const existing = this.cache.get(key);
        if (existing) {
            this.currentBytes = Math.max(0, this.currentBytes - existing.bytes);
            this.cache.delete(key);
        }
    }

    public invalidateByPrefix(prefix: string): void {
        for (const key of Array.from(this.cache.keys())) {
            if (key.startsWith(prefix)) {
                this.delete(key);
            }
        }
    }

    public clear(): void {
        this.cache.clear();
        this.currentBytes = 0;
    }

    public stats(): { entries: number; bytes: number } {
        return { entries: this.cache.size, bytes: this.currentBytes };
    }
}

export const globalArtworkCache = new ArtworkLruCache();
const inFlightRequests = new Map<string, Promise<string | null>>();

function makeCacheKey(path: string, trackId?: string, variant: ArtworkVariant = "thumb"): string {
    const base = trackId ? `id:${trackId}` : normalizePathKey(path);
    return `${variant}:${base}`;
}

export function getAlbumArtSynchronous(
    path: string,
    trackId?: string,
    variant: ArtworkVariant = "thumb"
): string | null | undefined {
    if (!path && !trackId) return null;
    return globalArtworkCache.get(makeCacheKey(path, trackId, variant));
}

export async function getAlbumArtCached(
    path: string,
    trackId?: string,
    variant: ArtworkVariant = "thumb"
): Promise<string | null> {
    if (!path && !trackId) return null;
    const key = makeCacheKey(path, trackId, variant);

    const hit = globalArtworkCache.get(key);
    if (hit !== undefined) {
        return hit;
    }

    const existingFlight = inFlightRequests.get(key);
    if (existingFlight) {
        return existingFlight;
    }

    const fetchPromise = ipc
        .getAlbumArt(trackId ?? null, path || null, variant)
        .then((art) => {
            if (inFlightRequests.get(key) === fetchPromise) {
                globalArtworkCache.set(key, art ?? null);
                inFlightRequests.delete(key);
            }
            return art ?? null;
        })
        .catch((err) => {
            console.warn("Album art load error:", err);
            // Short negative cache on error to avoid hammering disk; does not grow unbounded
            if (inFlightRequests.get(key) === fetchPromise) {
                globalArtworkCache.set(key, null);
                inFlightRequests.delete(key);
            }
            return null;
        });

    inFlightRequests.set(key, fetchPromise);
    return fetchPromise;
}

export function invalidateArtworkCacheForTrack(path: string, trackId?: string): void {
    for (const variant of ["thumb", "full"] as ArtworkVariant[]) {
        for (const key of [makeCacheKey(path, trackId, variant), makeCacheKey(path, undefined, variant)]) {
            globalArtworkCache.delete(key);
            inFlightRequests.delete(key);
        }
    }
}

export function clearArtworkCache(): void {
    globalArtworkCache.clear();
    inFlightRequests.clear();
}
