import type { Track } from "../types";

const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export function albumKey(track: Track): string {
    return JSON.stringify([
        (track.album_artist?.trim() || track.artist?.trim() || "Unknown Artist").toLowerCase(),
        (track.album?.trim() || "Unknown Album").toLowerCase()
    ]);
}

export function orderAlbumTracks(tracks: Track[]): Track[] {
    return [...tracks].sort((a, b) => {
        const disc = (a.disc_number || 1) - (b.disc_number || 1);
        if (disc) return disc;
        const number = (a.track_number || Number.MAX_SAFE_INTEGER) - (b.track_number || Number.MAX_SAFE_INTEGER);
        if (number) return number;
        return collator.compare(a.path.split(/[\\/]/).pop() || a.title, b.path.split(/[\\/]/).pop() || b.title)
            || collator.compare(a.title, b.title);
    });
}

export interface AlbumGroup {
    key: string;
    title: string;
    artist: string;
    tracks: Track[];
}

export type AlbumSortMode = "title-asc" | "title-desc" | "artist-asc";

export function groupAlbums(tracks: Track[], sortMode: AlbumSortMode = "title-asc"): AlbumGroup[] {
    const groups = new Map<string, AlbumGroup>();
    for (const track of tracks) {
        const key = albumKey(track);
        let group = groups.get(key);
        if (!group) {
            group = { key, title: track.album?.trim() || "Unknown Album", artist: track.album_artist?.trim() || track.artist?.trim() || "Unknown Artist", tracks: [] };
            groups.set(key, group);
        }
        group.tracks.push(track);
    }
    return [...groups.values()].map(group => ({ ...group, tracks: orderAlbumTracks(group.tracks) }))
        .sort((a, b) => {
            const title = collator.compare(a.title, b.title);
            const artist = collator.compare(a.artist, b.artist);
            if (sortMode === "artist-asc") return artist || title;
            return (sortMode === "title-desc" ? -title : title) || artist;
        });
}
