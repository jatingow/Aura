import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import {
    ShuffleBag,
    resolveNextTrack,
    resolvePrevTrack,
    PlaybackOperationQueue,
    FadeController,
    TrackSleepTimer,
    computeRemainingSeconds,
    moveQueueItem
} from "../src/playbackController.ts";
import { ArtworkLruCache } from "../src/utils.ts";
import { groupAlbums, orderAlbumTracks } from "../src/services/albums.ts";
import { loadTrackPages } from "../src/services/libraryQueries.ts";
import { transitionMode, transitionConfig } from "../src/services/transitions.ts";
import { pickArtworkColor, artworkDarkPalette, resolveArtworkTheme, contrastRatio, type ArtworkColor } from "../src/services/artworkTheme.ts";
import { preferencesStorage, STORAGE_KEYS } from "../src/services/persistence.ts";
import { themePalettes, ACCENT_COLORS } from "../src/types.ts";
import type { Track } from "../src/types.ts";

function makeTrack(name: string, duration = 180): Track {
    return {
        id: `id-${name}`,
        title: name,
        artist: "Artist",
        album: "Album",
        path: `/music/${name}.mp3`,
        duration
    };
}

test("rapid track switching A -> B -> C serializes operations and supersedes obsolete ones", async () => {
    const queue = new PlaybackOperationQueue();
    const fade = new FadeController();
    const playedOrder: string[] = [];
    const committedTracks: string[] = [];

    const playTrack = (name: string, delayMs: number) => {
        fade.cancel();
        return queue.enqueue(async (opId) => {
            playedOrder.push(`start:${name}`);
            await new Promise((r) => setTimeout(r, delayMs));
            if (queue.isLatest(opId)) {
                committedTracks.push(name);
            }
        });
    };

    const pA = playTrack("A", 30);
    const pB = playTrack("B", 20);
    const pC = playTrack("C", 10);

    await Promise.all([pA, pB, pC]);

    assert.deepEqual(playedOrder, ["start:A", "start:B", "start:C"]);
    assert.deepEqual(committedTracks, ["C"]);
});

test("repeated play/pause interactions execute in strict FIFO order", async () => {
    const queue = new PlaybackOperationQueue();
    let enginePlaying = false;
    const transitions: boolean[] = [];

    const toggle = () =>
        queue.enqueue(async (opId) => {
            await new Promise((r) => setTimeout(r, 5));
            enginePlaying = !enginePlaying;
            if (queue.isLatest(opId)) {
                transitions.push(enginePlaying);
            }
        });

    await Promise.all([toggle(), toggle(), toggle(), toggle()]);
    assert.equal(enginePlaying, false);
    assert.deepEqual(transitions, [false]);
});

test("manual skips during repeat-one advance instead of replaying current track", () => {
    const t1 = makeTrack("One");
    const t2 = makeTrack("Two");
    const bag = new ShuffleBag();

    const manualRes = resolveNextTrack({
        reason: "manual",
        allTracks: [t1, t2],
        currentTrack: t1,
        queue: [],
        shuffle: false,
        repeat: "one",
        shuffleBag: bag
    });
    assert.equal(manualRes.action, "play");
    if (manualRes.action === "play") {
        assert.equal(manualRes.track.title, "Two");
    }

    const finishedRes = resolveNextTrack({
        reason: "finished",
        allTracks: [t1, t2],
        currentTrack: t1,
        queue: [],
        shuffle: false,
        repeat: "one",
        shuffleBag: bag
    });
    assert.equal(finishedRes.action, "play");
    if (finishedRes.action === "play") {
        assert.equal(finishedRes.track.title, "One");
        assert.equal(finishedRes.addToHistory, false);
    }
});

test("repeat-all wraps at end of sequence and repeat-off stops", () => {
    const t1 = makeTrack("One");
    const t2 = makeTrack("Two");
    const bag = new ShuffleBag();

    const wrapRes = resolveNextTrack({
        reason: "finished",
        allTracks: [t1, t2],
        currentTrack: t2,
        queue: [],
        shuffle: false,
        repeat: "all",
        shuffleBag: bag
    });
    assert.equal(wrapRes.action, "play");
    if (wrapRes.action === "play") {
        assert.equal(wrapRes.track.title, "One");
    }

    const stopRes = resolveNextTrack({
        reason: "finished",
        allTracks: [t1, t2],
        currentTrack: t2,
        queue: [],
        shuffle: false,
        repeat: "off",
        shuffleBag: bag
    });
    assert.equal(stopRes.action, "stop");
});

test("shuffle-bag visits every track once per cycle and respects repeat mode and history", () => {
    const t1 = makeTrack("A");
    const t2 = makeTrack("B");
    const t3 = makeTrack("C");
    const all = [t1, t2, t3];
    const bag = new ShuffleBag();

    // Start from t1 with repeat=off: bag should yield t2 and t3 (in any order), then stop
    const r1 = resolveNextTrack({
        reason: "finished",
        allTracks: all,
        currentTrack: t1,
        queue: [],
        shuffle: true,
        repeat: "off",
        shuffleBag: bag
    });
    assert.equal(r1.action, "play");
    const picked1 = r1.action === "play" ? r1.track : null;
    assert.ok(picked1 && picked1.path !== t1.path);

    const r2 = resolveNextTrack({
        reason: "finished",
        allTracks: all,
        currentTrack: picked1,
        queue: [],
        shuffle: true,
        repeat: "off",
        shuffleBag: bag
    });
    assert.equal(r2.action, "play");
    const picked2 = r2.action === "play" ? r2.track : null;
    assert.ok(picked2 && picked2.path !== t1.path && picked2.path !== picked1!.path);

    // Cycle exhausted with repeat=off -> stops
    const r3 = resolveNextTrack({
        reason: "finished",
        allTracks: all,
        currentTrack: picked2,
        queue: [],
        shuffle: true,
        repeat: "off",
        shuffleBag: bag
    });
    assert.equal(r3.action, "stop");

    // With repeat=all, shuffle-bag refills and continues
    const r4 = resolveNextTrack({
        reason: "finished",
        allTracks: all,
        currentTrack: picked2,
        queue: [],
        shuffle: true,
        repeat: "all",
        shuffleBag: bag
    });
    assert.equal(r4.action, "play");

    // Previous in shuffle mode returns to previous played track from history
    const prevRes = resolvePrevTrack({
        allTracks: all,
        currentTrack: picked2,
        history: [t1, picked1!],
        shuffle: true,
        repeat: "all"
    });
    assert.equal(prevRes.action, "play");
    if (prevRes.action === "play") {
        assert.equal(prevRes.track.path, picked1!.path);
        assert.equal(prevRes.popHistoryCount, 1);
    }
});

test("empty and single-track libraries", () => {
    const bag = new ShuffleBag();
    assert.equal(
        resolveNextTrack({
            reason: "manual",
            allTracks: [],
            currentTrack: null,
            queue: [],
            shuffle: false,
            repeat: "all",
            shuffleBag: bag
        }).action,
        "stop"
    );

    const solo = makeTrack("Solo");
    const singleStop = resolveNextTrack({
        reason: "finished",
        allTracks: [solo],
        currentTrack: solo,
        queue: [],
        shuffle: true,
        repeat: "off",
        shuffleBag: bag
    });
    // First shuffle on single-track plays solo, second stops
    if (singleStop.action === "play") {
        const second = resolveNextTrack({
            reason: "finished",
            allTracks: [solo],
            currentTrack: solo,
            queue: [],
            shuffle: true,
            repeat: "off",
            shuffleBag: bag
        });
        assert.equal(second.action, "stop");
    }
});

test("multiple queued tracks take precedence FIFO", () => {
    const t1 = makeTrack("Lib1");
    const t2 = makeTrack("Lib2");
    const q1 = makeTrack("Queued1");
    const q2 = makeTrack("Queued2");
    const bag = new ShuffleBag();

    const first = resolveNextTrack({
        reason: "manual",
        allTracks: [t1, t2],
        currentTrack: t1,
        queue: [q1, q2],
        shuffle: true,
        repeat: "off",
        shuffleBag: bag
    });
    assert.equal(first.action, "play");
    if (first.action === "play") {
        assert.equal(first.track.title, "Queued1");
        assert.equal(first.consumeQueue, true);
    }
});

test("sleep timer expiration, session deduplication, and cancellation", () => {
    const timer = new TrackSleepTimer();
    timer.set(2);

    // Manual skip does not decrement
    assert.equal(timer.onTrackEvent("manual", 1, "off").action, "none");
    assert.equal(timer.getRemaining(), 2);

    // Repeat-one does not decrement
    assert.equal(timer.onTrackEvent("finished", 1, "one").action, "none");
    assert.equal(timer.getRemaining(), 2);

    // Natural finish decrements once per sessionId
    assert.equal(timer.onTrackEvent("finished", 1, "off").action, "decrement");
    assert.equal(timer.onTrackEvent("finished", 1, "off").action, "none");
    assert.equal(timer.getRemaining(), 1);

    // Next session expires
    assert.equal(timer.onTrackEvent("finished", 2, "off").action, "expired");
    assert.equal(timer.getRemaining(), null);

    // Minute-based absolute deadline handles suspend/resume jump
    const deadline = 1_000_000 + 60_000;
    assert.equal(computeRemainingSeconds(deadline, 1_000_000), 60);
    assert.equal(computeRemainingSeconds(deadline, 1_065_000), 0);
    assert.equal(computeRemainingSeconds(null, 1_065_000), null);
});

test("volume change during fade cancels obsolete fade", async () => {
    const fade = new FadeController();
    const applied: number[] = [];

    const fadePromise = fade.fade(0, 80, 60, async (v) => {
        applied.push(v);
    });

    await new Promise((r) => setTimeout(r, 15));
    // User changes volume mid-fade
    fade.cancel();
    const completed = await fadePromise;
    assert.equal(completed, false);
    assert.ok(applied.length < 7);
});

test("fullscreen player does not register duplicate Space keydown listener", () => {
    const fullScreenSrc = fs.readFileSync(
        path.resolve("src/components/FullScreenPlayer.tsx"),
        "utf8"
    );
    assert.equal(fullScreenSrc.includes('e.code === "Space"'), false);

    const shortcutsSrc = fs.readFileSync(
        path.resolve("src/hooks/useKeyboardShortcuts.ts"),
        "utf8"
    );
    assert.equal(shortcutsSrc.includes('e.code === "Space"'), true);
    assert.equal(shortcutsSrc.includes("if (e.repeat) return;"), true);
});

test("ArtworkLruCache enforces genuine LRU eviction, byte bounds, and negative TTL", () => {
    // 1. Entry count + genuine LRU refresh
    const cache = new ArtworkLruCache(2, 1024 * 1024, 5000);
    cache.set("a", "data:a", 100);
    cache.set("b", "data:b", 100);
    // Access "a" so "b" becomes least recently used
    assert.equal(cache.get("a", 200), "data:a");
    // Adding "c" must evict "b", keeping "a" and "c"
    cache.set("c", "data:c", 300);
    assert.equal(cache.get("a", 400), "data:a");
    assert.equal(cache.get("b", 400), undefined);
    assert.equal(cache.get("c", 400), "data:c");

    // 2. Byte limit eviction
    const byteCache = new ArtworkLruCache(10, 40, 5000);
    byteCache.set("k1", "123456789012345", 100); // 30 bytes
    byteCache.set("k2", "123456789012345", 100); // 30 bytes -> evicts k1
    assert.equal(byteCache.get("k1", 200), undefined);
    assert.equal(byteCache.get("k2", 200), "123456789012345");

    // 3. Negative cache TTL expiration
    const ttlCache = new ArtworkLruCache(10, 1024, 5000);
    ttlCache.set("missing", null, 1000);
    assert.equal(ttlCache.get("missing", 3000), null);
    assert.equal(ttlCache.get("missing", 6001), undefined);
});

test("Cross-platform: no hardcoded Windows music path fallback and native media deduplication", () => {
    // Provide minimal localStorage mock if absent in Node test runner
    const store = new Map<string, string>();
    (globalThis as Record<string, unknown>).localStorage = {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => store.set(k, String(v)),
        removeItem: (k: string) => store.delete(k),
    };

    const { preferencesStorage } = require("../src/services/persistence.ts");
    assert.equal(preferencesStorage.getScanPath(), "");

    const shortcutsPath = path.resolve(process.cwd(), "src/hooks/useKeyboardShortcuts.ts");
    const shortcutsSrc = fs.readFileSync(shortcutsPath, "utf8");
    assert.equal(shortcutsSrc.includes("hasNativeMediaControls"), true);
    assert.equal(shortcutsSrc.includes("native-media-action"), true);
});

test("previewing an advance preserves the live shuffle bag until transition is committed", () => {
    const tracks = [makeTrack("A"), makeTrack("B"), makeTrack("C"), makeTrack("D")];
    const live = new ShuffleBag();
    const initial = live.next(tracks, tracks[0], "off", () => 0);
    assert.ok(initial);
    const remaining = live.remainingCount();
    const preview = live.fork();
    const next = preview.next(tracks, initial, "off", () => 0);
    assert.ok(next);
    assert.equal(live.remainingCount(), remaining);
    assert.equal(preview.remainingCount(), remaining - 1);
    assert.equal(live.next(tracks, initial, "off", () => 0)?.id, next.id);
});

test("large library pagination loads all 5001 tracks without silent truncation", async () => {
    const tracks = Array.from({ length: 5001 }, (_, i) => makeTrack(String(i)));
    const requested: number[] = [];
    const actual = await loadTrackPages(async query => {
        const offset = query.offset ?? 0;
        const limit = query.limit ?? 1000;
        requested.push(offset);
        return { tracks: tracks.slice(offset, offset + limit), total: tracks.length, limit, offset };
    });
    assert.equal(actual.length, tracks.length);
    assert.deepEqual(requested, [0, 1000, 2000, 3000, 4000, 5000]);
    assert.equal(actual.at(-1)?.title, "5000");
});

test("outdated library refresh exits without returning a partial page", async () => {
    let current = true;
    const result = await loadTrackPages(async () => {
        current = false;
        return { tracks: [makeTrack("stale")], total: 2000, limit: 1000, offset: 0 };
    }, {}, () => current);
    assert.deepEqual(result, []);
});

test("idle playback honors the explicit queue even when shuffle is on", () => {
    const library = [makeTrack("A"), makeTrack("B")];
    const queued = makeTrack("Queued");
    const result = resolveNextTrack({
        reason: "manual", allTracks: library, currentTrack: null,
        queue: [queued], shuffle: true, repeat: "off", shuffleBag: new ShuffleBag()
    });
    assert.deepEqual(result, { action: "play", track: queued, consumeQueue: true, addToHistory: true });
});

test("shuffle selects a track from the bag on the first play", () => {
    const library = [makeTrack("A"), makeTrack("B"), makeTrack("C")];
    const bag = new ShuffleBag();
    const first = resolveNextTrack({
        reason: "manual", allTracks: library, currentTrack: null,
        queue: [], shuffle: true, repeat: "off", shuffleBag: bag, rng: () => 0
    });
    assert.equal(first.action, "play");
    if (first.action === "play") assert.equal(first.track, library[1]);
    assert.equal(bag.remainingCount(), 2);
});

test("queue reordering is immutable and preserves duplicate entries", () => {
    const a = makeTrack("A");
    const duplicate = { ...a };
    const b = makeTrack("B");
    const original = [a, duplicate, b];
    const reordered = moveQueueItem(original, 2, 0);
    assert.deepEqual(original, [a, duplicate, b]);
    assert.equal(reordered[0], b);
    assert.equal(reordered[1], a);
    assert.equal(reordered[2], duplicate);
    assert.equal(moveQueueItem(original, 0, -1), original);
    assert.equal(moveQueueItem(original, 2, 3), original);
    assert.equal(moveQueueItem(original, 1, 1), original);
    const next = resolveNextTrack({
        reason: "manual", allTracks: [a, b], currentTrack: a,
        queue: reordered, shuffle: true, repeat: "off", shuffleBag: new ShuffleBag()
    });
    assert.equal(next.action, "play");
    if (next.action === "play") assert.equal(next.track, b);
});

test("album pages group compilation tracks by album artist and order disc then track number", () => {
    const base = { ...makeTrack("base"), album: "Collection", album_artist: "Various Artists" };
    const track = (title: string, disc_number: number | null, track_number: number | null, artist: string) =>
        ({ ...base, title, path: `/music/${title}.flac`, disc_number, track_number, artist });
    const tracks = [track("Disc 2 track 1", 2, 1, "B"), track("Track 10", 1, 10, "A"), track("Track 2", 1, 2, "B"), track("Unnumbered", 1, null, "C")];
    const other = { ...tracks[0], album_artist: "Other artist" };
    const groups = groupAlbums([...tracks, other]);
    assert.equal(groups.length, 2);
    const compilation = groups.find(group => group.artist === "Various Artists")!;
    assert.deepEqual(compilation.tracks.map(t => t.title), ["Track 2", "Track 10", "Unnumbered", "Disc 2 track 1"]);
    assert.equal(tracks[0].title, "Disc 2 track 1");
});

test("tracks without number tags use natural filename order", () => {
    const tracks = [{...makeTrack("Ten"),path:"/music/10.flac"}, {...makeTrack("Two"),path:"/music/2.flac"}];
    assert.deepEqual(orderAlbumTracks(tracks).map(t => t.title), ["Two", "Ten"]);
});

test("album gallery defaults to case-insensitive alphabetical title order with natural numbers", () => {
    const album = (title: string, artist: string, number: number) => ({ ...makeTrack(title + number), album: title, artist, album_artist: artist, track_number: number });
    const tracks = [album("Zebra", "A", 1), album("Volume 10", "B", 1), album("afterglow", "C", 2), album("Volume 2", "B", 1), album("Afterglow", "C", 1)];
    const albums = groupAlbums(tracks);
    assert.deepEqual(albums.map(a => a.title.toLowerCase()), ["afterglow", "volume 2", "volume 10", "zebra"]);
    assert.deepEqual(albums[0].tracks.map(t => t.track_number), [1, 2]);
    assert.deepEqual(groupAlbums(tracks, "title-desc").map(a => a.title.toLowerCase()), ["zebra", "volume 10", "volume 2", "afterglow"]);
    assert.deepEqual(groupAlbums(tracks, "artist-asc").map(a => a.artist), ["A", "B", "B", "C"]);
});

test("transition modes are mutually exclusive and crossfade is bounded to ten seconds", () => {
    assert.deepEqual(transitionConfig("standard", 5), { gapless_enabled: false, crossfade_secs: 0 });
    assert.deepEqual(transitionConfig("gapless", 5), { gapless_enabled: true, crossfade_secs: 0 });
    assert.deepEqual(transitionConfig("crossfade", 4.5), { gapless_enabled: false, crossfade_secs: 4.5 });
    assert.equal(transitionConfig("crossfade", 100).crossfade_secs, 10);
    assert.equal(transitionConfig("crossfade", -5).crossfade_secs, 1);
    assert.equal(transitionConfig("crossfade", NaN).crossfade_secs, 5);
    assert.equal(transitionMode({ gapless_enabled: true, crossfade_secs: 12 }), "crossfade");
    assert.equal(transitionMode(transitionConfig("gapless", 5)), "gapless");
    assert.equal(transitionMode(transitionConfig("standard", 5)), "standard");
});

test("artwork theme picks a chromatic region and falls back for neutral artwork", () => {
    const pixels = new Uint8ClampedArray([25, 65, 200, 255, 25, 65, 200, 255, 25, 65, 200, 255, 230, 40, 45, 255, 100, 100, 100, 255]);
    assert.deepEqual(pickArtworkColor(pixels), [25, 65, 200]);
    assert.equal(pickArtworkColor(new Uint8ClampedArray([100, 100, 100, 255, 0, 200, 255, 0])), null);
    assert.deepEqual(artworkDarkPalette(null), themePalettes.dark);
    const palette = artworkDarkPalette([25, 65, 200]);
    assert.notEqual(palette.background, themePalettes.dark.background);
    const whitePalette = artworkDarkPalette([255, 255, 255]);
    assert.ok([...whitePalette.background.matchAll(/\d+/g)].every(m => Number(m[0]) < 64));
    assert.equal(palette.textDark, themePalettes.dark.textDark);
});

test("adaptive palettes follow both artwork surfaces and accents; fixed palettes stay stable", () => {
    const preset = ACCENT_COLORS[2];
    const blue: ArtworkColor = [20, 65, 230], orange: ArtworkColor = [213, 90, 21];
    for (const base of ["dark", "light", "amoled"] as const) {
        const cool = resolveArtworkTheme(base, "artwork", preset, blue);
        const warm = resolveArtworkTheme(base, "artwork", preset, orange);
        assert.notEqual(cool.accent.primary, warm.accent.primary);
        if (base === "amoled") assert.equal(warm.surface.background, "#000000");
        else assert.notEqual(cool.surface.background, warm.surface.background);
        assert.deepEqual(resolveArtworkTheme(base, "fixed", preset, blue), resolveArtworkTheme(base, "fixed", preset, orange));
        assert.equal(resolveArtworkTheme(base, "artwork", preset, null).surface.background, themePalettes[base].background);
    }
});

test("sidebar background matches the workspace for artwork palettes, fixed presets, and defaults", () => {
    for (const base of ["dark", "light", "amoled"] as const) {
        for (const artwork of [[165, 40, 25], [25, 65, 200], [240, 215, 50], null] as (ArtworkColor | null)[]) {
            const adaptive = resolveArtworkTheme(base, "artwork", ACCENT_COLORS[0], artwork);
            assert.equal(adaptive.surface.sidebar, adaptive.surface.background);
            for (const preset of ACCENT_COLORS) {
                const fixed = resolveArtworkTheme(base, "fixed", preset, artwork);
                assert.equal(fixed.surface.sidebar, fixed.surface.background);
            }
        }
    }
});

test("artwork and fixed accents maintain foreground contrast across themes", () => {
    const parseRgb = (value: string) => value.match(/\d+/g)!.map(Number) as ArtworkColor;
    const colors: ArtworkColor[] = [[255, 0, 0], [255, 255, 0], [0, 0, 255], [255, 255, 255], [0, 0, 0], [20, 180, 100]];
    for (const base of ["dark", "light", "amoled"] as const) {
        const themes = [...colors.map(c => resolveArtworkTheme(base, "artwork", ACCENT_COLORS[0], c)), ...ACCENT_COLORS.map(p => resolveArtworkTheme(base, "fixed", p, null))];
        for (const theme of themes) {
            const primary = parseRgb(theme.accent.primary);
            const background = (base === "light" ? [220, 220, 220] : [76, 76, 76]) as ArtworkColor;
            assert.ok(contrastRatio(primary, background) >= 4.5);
            assert.ok(contrastRatio(primary, parseRgb(theme.accent.onPrimary)) >= 4.5);
            assert.ok(contrastRatio(parseRgb(theme.accent.hover), parseRgb(theme.accent.onPrimary)) >= 4.5);
        }
    }
});

test("artwork is the default even with a saved legacy accent; fixed mode is remembered separately", () => {
    const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
    const storage = new Map<string, string>();
    Object.defineProperty(globalThis, "localStorage", { configurable: true, value: { getItem: (key: string) => storage.get(key) ?? null, setItem: (key: string, value: string) => storage.set(key, value) } });
    try {
        preferencesStorage.setAccentColor("purple");
        assert.equal(preferencesStorage.getAccentMode(), "artwork");
        assert.equal(preferencesStorage.getAccentColor().id, "purple");
        preferencesStorage.setAccentMode("fixed");
        assert.equal(preferencesStorage.getAccentMode(), "fixed");
        preferencesStorage.setAccentMode("artwork");
        assert.equal(preferencesStorage.getAccentColor().id, "purple");
        storage.set(STORAGE_KEYS.ACCENT_MODE, "invalid");
        assert.equal(preferencesStorage.getAccentMode(), "artwork");
    } finally {
        if (previous) Object.defineProperty(globalThis, "localStorage", previous);
        else Reflect.deleteProperty(globalThis, "localStorage");
    }
});
