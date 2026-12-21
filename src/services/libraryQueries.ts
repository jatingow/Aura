import type { LibraryQuery, PaginatedTracks, Track } from "../types";

/** Fetch every page in a deterministic order; never silently truncate playback contexts. */
export async function loadTrackPages(
    fetchPage: (query: LibraryQuery) => Promise<PaginatedTracks>,
    query: LibraryQuery = {},
    isCurrent: () => boolean = () => true
): Promise<Track[]> {
    const tracks = new Map<string, Track>();
    let offset = 0;
    const limit = 1000;
    while (isCurrent()) {
        const page = await fetchPage({ ...query, limit, offset });
        if (!isCurrent()) return [];
        for (const track of page.tracks) tracks.set(track.id ?? track.path, track);
        offset += page.tracks.length;
        if (page.tracks.length === 0 || offset >= page.total) break;
    }
    return [...tracks.values()];
}
