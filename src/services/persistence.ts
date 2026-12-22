import { ipc } from "./ipc";
import { ACCENT_COLORS, AccentColor, AccentMode, BaseTheme, Track, UserProfile } from "../types";

export const STORAGE_KEYS = {
    SCHEMA_VERSION: "aura_storage_version",
    ACTIVE_TAB: "vibe_active_tab",
    BASE_THEME: "aura_base_theme",
    LEGACY_DARK_MODE: "vibe_dark_mode",
    ACCENT_COLOR: "aura_accent_color",
    ACCENT_MODE: "aura_accent_mode",
    FADE_DURATION: "aura_fade_duration",
    USER_PROFILE: "aura_user_profile",
    FAVORITES: "vibe_favorites",
    LIBRARY_TRACKS: "vibe_library",
    SCAN_PATH: "vibe_scan_path",
    OFFLINE_MODE: "aura_offline_mode",
    ONLINE_LYRICS: "aura_lyrics_fallback",
    FULLSCREEN_LAYOUT: "aura_fullscreen_layout",
    VISUALIZER_MODE: "aura_visualizer_mode",
    LYRIC_OFFSET_PREFIX: "aura_lyric_offset_"
} as const;

export const CURRENT_STORAGE_VERSION = 1;

function safeGet(key: string): string | null {
    try {
        return localStorage.getItem(key);
    } catch {
        return null;
    }
}

function safeSet(key: string, value: string): void {
    try {
        localStorage.setItem(key, value);
    } catch {
        // Ignore quota/storage errors
    }
}

function safeParseJson<T>(raw: string | null, fallback: T): T {
    if (!raw) return fallback;
    try {
        return JSON.parse(raw) as T;
    } catch {
        return fallback;
    }
}

function isValidTrack(item: unknown): item is Track {
    if (!item || typeof item !== "object") return false;
    const t = item as Record<string, unknown>;
    return (
        typeof t.title === "string" &&
        typeof t.artist === "string" &&
        typeof t.album === "string" &&
        typeof t.path === "string" &&
        typeof t.duration === "number" &&
        Number.isFinite(t.duration)
    );
}

const persistedKeys = [
    STORAGE_KEYS.ACTIVE_TAB, STORAGE_KEYS.BASE_THEME, STORAGE_KEYS.ACCENT_COLOR, STORAGE_KEYS.ACCENT_MODE,
    STORAGE_KEYS.FADE_DURATION, STORAGE_KEYS.USER_PROFILE, STORAGE_KEYS.OFFLINE_MODE,
    STORAGE_KEYS.ONLINE_LYRICS, STORAGE_KEYS.FULLSCREEN_LAYOUT, STORAGE_KEYS.VISUALIZER_MODE
] as const;

const PREFERENCES_MIGRATED_KEY = "aura_preferences_migrated_v2";

let hydrated = false;
let writeTail: Promise<unknown> = Promise.resolve();
let hydration: Promise<void> | null = null;
function setPreference(key: string, value: string): void {
    safeSet(key, value);
    if (hydrated) {
        writeTail = writeTail.catch(() => undefined).then(() => ipc.setSetting(key, value))
            .catch(err => console.warn("Could not persist SQLite preference:", key, err));
    }
}

export const preferencesStorage = {
    setPreference,
    /** SQLite is authoritative once migration is complete; localStorage is a startup mirror. */
    hydrate(): Promise<void> {
        if (hydration) return hydration;
        hydration = (async () => {
            const settings = await ipc.getAllSettings();
            const migrated = settings[PREFERENCES_MIGRATED_KEY] === "true";
            for (const key of persistedKeys) {
                const stored = settings[key];
                const legacy = safeGet(key);
                // Older Aura releases continued writing preferences to localStorage
                // after the initial database migration. Preserve those newer values.
                if (!migrated && legacy !== null) await ipc.setSetting(key, legacy);
                else if (typeof stored === "string") safeSet(key, stored);
                else if (legacy !== null) await ipc.setSetting(key, legacy);
            }
            if (!migrated) await ipc.setSetting(PREFERENCES_MIGRATED_KEY, "true");
            hydrated = true;
            window.dispatchEvent(new Event("aura-preferences-ready"));
        })().catch(err => {
            hydration = null;
            throw err;
        });
        return hydration;
    },
    initializeVersion(): void {
        if (!safeGet(STORAGE_KEYS.SCHEMA_VERSION)) {
            safeSet(STORAGE_KEYS.SCHEMA_VERSION, String(CURRENT_STORAGE_VERSION));
        }
    },

    getActiveTab(): string {
        return safeGet(STORAGE_KEYS.ACTIVE_TAB) || "home";
    },
    setActiveTab(tab: string): void {
        setPreference(STORAGE_KEYS.ACTIVE_TAB, tab);
    },

    getBaseTheme(): BaseTheme {
        const saved = safeGet(STORAGE_KEYS.BASE_THEME);
        if (saved === "dark" || saved === "amoled" || saved === "light") {
            return saved;
        }
        const legacyDark = safeGet(STORAGE_KEYS.LEGACY_DARK_MODE);
        return legacyDark === "false" ? "light" : "dark";
    },
    setBaseTheme(theme: BaseTheme): void {
        setPreference(STORAGE_KEYS.BASE_THEME, theme);
    },

    getAccentColor(): AccentColor {
        const savedId = safeGet(STORAGE_KEYS.ACCENT_COLOR) || "cyan";
        return ACCENT_COLORS.find((c) => c.id === savedId) || ACCENT_COLORS[0];
    },
    setAccentColor(id: string): void {
        setPreference(STORAGE_KEYS.ACCENT_COLOR, id);
    },
    getAccentMode(): AccentMode {
        // A legacy saved cyan/preset is retained, but artwork is the new default.
        return safeGet(STORAGE_KEYS.ACCENT_MODE) === "fixed" ? "fixed" : "artwork";
    },
    setAccentMode(mode: AccentMode): void {
        setPreference(STORAGE_KEYS.ACCENT_MODE, mode);
    },

    getFadeDuration(): number {
        const saved = safeGet(STORAGE_KEYS.FADE_DURATION);
        if (!saved) return 320;
        const parsed = parseInt(saved, 10);
        return Number.isFinite(parsed) && parsed >= 0 && parsed <= 5000 ? parsed : 320;
    },
    setFadeDuration(ms: number): void {
        setPreference(STORAGE_KEYS.FADE_DURATION, String(ms));
    },

    getScanPath(): string {
        return safeGet(STORAGE_KEYS.SCAN_PATH) || "";
    },
    setScanPath(path: string): void {
        safeSet(STORAGE_KEYS.SCAN_PATH, path);
    },

    getUserProfile(): UserProfile {
        const fallback: UserProfile = {
            name: "Music Lover",
            bio: "Local Hi-Fi Enthusiast",
            avatarColor: "#00e5cc",
            joinedDate: new Date().toLocaleDateString("en-US", {
                month: "short",
                year: "numeric"
            })
        };
        const parsed = safeParseJson<Partial<UserProfile> | null>(
            safeGet(STORAGE_KEYS.USER_PROFILE),
            null
        );
        if (!parsed || typeof parsed.name !== "string") return fallback;
        return {
            name: parsed.name,
            bio: typeof parsed.bio === "string" ? parsed.bio : fallback.bio,
            avatarColor:
                typeof parsed.avatarColor === "string" ? parsed.avatarColor : fallback.avatarColor,
            joinedDate:
                typeof parsed.joinedDate === "string" ? parsed.joinedDate : fallback.joinedDate
        };
    },
    setUserProfile(profile: UserProfile): void {
        setPreference(STORAGE_KEYS.USER_PROFILE, JSON.stringify(profile));
    },

    getLyricOffset(trackPath: string): number {
        const raw = safeGet(`${STORAGE_KEYS.LYRIC_OFFSET_PREFIX}${trackPath}`);
        if (!raw) return 0;
        const parsed = parseInt(raw, 10);
        return Number.isFinite(parsed) ? parsed : 0;
    },
    setLyricOffset(trackPath: string, offsetMs: number): void {
        safeSet(`${STORAGE_KEYS.LYRIC_OFFSET_PREFIX}${trackPath}`, String(offsetMs));
    }
};

export const libraryStorage = {
    getTracks(): Track[] {
        const parsed = safeParseJson<unknown[]>(safeGet(STORAGE_KEYS.LIBRARY_TRACKS), []);
        if (!Array.isArray(parsed)) return [];
        return parsed.filter(isValidTrack);
    },
    setTracks(tracks: Track[]): void {
        safeSet(STORAGE_KEYS.LIBRARY_TRACKS, JSON.stringify(tracks));
    },

    getFavorites(): string[] {
        const parsed = safeParseJson<unknown[]>(safeGet(STORAGE_KEYS.FAVORITES), []);
        if (!Array.isArray(parsed)) return [];
        return parsed.filter((item): item is string => typeof item === "string");
    },
    setFavorites(favorites: string[]): void {
        safeSet(STORAGE_KEYS.FAVORITES, JSON.stringify(favorites));
    }
};
