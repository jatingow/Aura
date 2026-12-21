import React, { useState, useEffect, useMemo, useRef } from "react";
import { Track, theme } from "../types";
import { formatTime } from "../utils";
import Artwork from "./Artwork";
import { ipc } from "../services/ipc";
import { loadTrackPages } from "../services/libraryQueries";

interface LibraryProps {
    tracks: Track[];
    currentTrack: Track | null;
    isPlaying: boolean;
    handlePlayTrack: (track: Track) => void;
    togglePause: () => void;
    handleContextMenu: (e: React.MouseEvent, track: Track) => void;
    searchQuery: string;
    setSearchQuery: (value: string) => void;
    favorites: string[];
    toggleFavorite: (path: string) => void;
    filterOnlyFavorites?: boolean;
}

const VIRTUALIZATION_THRESHOLD = 80;
const ROW_HEIGHT = 60;
const OVERSCAN = 8;

function LibraryComponent({
    tracks,
    currentTrack,
    isPlaying,
    handlePlayTrack,
    togglePause,
    handleContextMenu,
    searchQuery,
    setSearchQuery,
    favorites,
    toggleFavorite,
    filterOnlyFavorites = false
}: LibraryProps) {
    const [viewMode, setViewMode] = useState<"list" | "grid">("list");
    const [sortMode, setSortMode] = useState<"newest" | "a-z" | "artist" | "duration">("newest");
    const [debouncedQuery, setDebouncedQuery] = useState(searchQuery);
    const [searchResults, setSearchResults] = useState<Track[] | null>(null);
    const [scrollTop, setScrollTop] = useState(0);
    const [viewportHeight, setViewportHeight] = useState(600);
    const scrollContainerRef = useRef<HTMLElement>(null);

    useEffect(() => {
        const timer = window.setTimeout(() => setDebouncedQuery(searchQuery), 150);
        return () => clearTimeout(timer);
    }, [searchQuery]);

    useEffect(() => {
        const el = scrollContainerRef.current;
        if (!el || typeof ResizeObserver === "undefined") return;
        setViewportHeight(el.clientHeight || 600);
        const ro = new ResizeObserver(() => {
            if (el) setViewportHeight(el.clientHeight || 600);
        });
        ro.observe(el);
        return () => ro.disconnect();
    }, []);

    useEffect(() => {
        let current = true;
        const search = debouncedQuery.trim();
        setSearchResults(null);
        if (search) {
            void loadTrackPages(ipc.queryTracks, { search, available_only: true, favorites_only: filterOnlyFavorites }, () => current)
                .then(result => { if (current) setSearchResults(result); })
                .catch(err => console.warn("Library search failed:", err));
        }
        return () => { current = false; };
    }, [debouncedQuery, filterOnlyFavorites, tracks, favorites]);

    const favoriteSet = useMemo(() => new Set(favorites), [favorites]);

    const sortedTracks = useMemo(() => {
        const query = debouncedQuery.trim().toLowerCase();
        const filtered = (searchResults ?? tracks).filter((track) => {
            if (filterOnlyFavorites && !favoriteSet.has(track.path)) {
                return false;
            }
            if (!query || searchResults !== null) return true;
            return (
                track.title.toLowerCase().includes(query) ||
                track.artist.toLowerCase().includes(query) ||
                track.album.toLowerCase().includes(query)
            );
        });

        const sorted = [...filtered];
        if (sortMode === "a-z") {
            sorted.sort((a, b) => a.title.localeCompare(b.title));
        } else if (sortMode === "artist") {
            sorted.sort((a, b) => a.artist.localeCompare(b.artist));
        } else if (sortMode === "duration") {
            sorted.sort((a, b) => b.duration - a.duration);
        } else if (sortMode === "newest") {
            sorted.reverse();
        }
        return sorted;
    }, [tracks, filterOnlyFavorites, favoriteSet, debouncedQuery, sortMode, searchResults]);

    const useVirtualList = viewMode === "list" && sortedTracks.length > VIRTUALIZATION_THRESHOLD;
    const totalHeight = sortedTracks.length * ROW_HEIGHT;
    const startIdx = useVirtualList
        ? Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN)
        : 0;
    const visibleCount = Math.ceil(viewportHeight / ROW_HEIGHT) + OVERSCAN * 2;
    const endIdx = useVirtualList
        ? Math.min(sortedTracks.length, startIdx + visibleCount)
        : sortedTracks.length;
    const visibleSlice = sortedTracks.slice(startIdx, endIdx);

    return (
        <main
            ref={scrollContainerRef}
            onScroll={(e) => {
                if (useVirtualList) {
                    setScrollTop(e.currentTarget.scrollTop);
                }
            }}
            className="glass-panel"
            style={{
                flex: 1,
                display: "flex",
                flexDirection: "column",
                height: "100%",
                overflowY: "auto",
                padding: "24px 28px",
                borderRadius: "24px"
            }}
        >
            {/* Header controls */}
            <div
                style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    marginBottom: "22px"
                }}
            >
                <div>
                    <h2
                        style={{
                            fontSize: "1.7rem",
                            fontWeight: "800",
                            color: "var(--text-dark)",
                            margin: "0 0 4px 0"
                        }}
                    >
                        {filterOnlyFavorites ? "Liked Songs" : "Your Music Library"}
                    </h2>
                    <span style={{ fontSize: "0.82rem", color: "var(--text-muted)" }}>
                        {sortedTracks.length} {sortedTracks.length === 1 ? "track" : "tracks"} available
                    </span>
                </div>

                <div style={{ display: "flex", alignItems: "center", gap: "12px" }}>
                    <input
                        type="search"
                        placeholder="Filter tracks..."
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        style={{
                            width: "200px",
                            padding: "8px 14px",
                            borderRadius: "14px",
                            backgroundColor: "var(--surface-solid)",
                            border: `1px solid ${theme.border}`,
                            color: "var(--text-dark)",
                            fontSize: "0.85rem",
                            outline: "none"
                        }}
                    />

                    <select
                        value={sortMode}
                        onChange={(e) =>
                            setSortMode(e.target.value as "newest" | "a-z" | "artist" | "duration")
                        }
                        style={{
                            padding: "8px 12px",
                            borderRadius: "14px",
                            backgroundColor: "var(--surface-solid)",
                            border: `1px solid ${theme.border}`,
                            color: "var(--text-dark)",
                            fontSize: "0.85rem",
                            outline: "none",
                            cursor: "pointer"
                        }}
                    >
                        <option value="newest">Recently Added</option>
                        <option value="a-z">Title (A-Z)</option>
                        <option value="artist">Artist</option>
                        <option value="duration">Duration</option>
                    </select>

                    <div
                        style={{
                            display: "flex",
                            backgroundColor: "var(--surface-solid)",
                            borderRadius: "12px",
                            padding: "3px",
                            border: `1px solid ${theme.border}`
                        }}
                    >
                        <button
                            onClick={() => setViewMode("list")}
                            title="List View"
                            className="icon-btn"
                            style={{
                                padding: "6px",
                                borderRadius: "8px",
                                backgroundColor:
                                    viewMode === "list" ? "var(--primary)" : "transparent",
                                color: viewMode === "list" ? "#0c0f14" : "var(--text-muted)"
                            }}
                        >
                            <svg
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                strokeWidth="2"
                                width="16"
                                height="16"
                            >
                                <line x1="8" y1="6" x2="21" y2="6"></line>
                                <line x1="8" y1="12" x2="21" y2="12"></line>
                                <line x1="8" y1="18" x2="21" y2="18"></line>
                                <line x1="3" y1="6" x2="3.01" y2="6"></line>
                                <line x1="3" y1="12" x2="3.01" y2="12"></line>
                                <line x1="3" y1="18" x2="3.01" y2="18"></line>
                            </svg>
                        </button>
                        <button
                            onClick={() => setViewMode("grid")}
                            title="Grid View"
                            className="icon-btn"
                            style={{
                                padding: "6px",
                                borderRadius: "8px",
                                backgroundColor:
                                    viewMode === "grid" ? "var(--primary)" : "transparent",
                                color: viewMode === "grid" ? "#0c0f14" : "var(--text-muted)"
                            }}
                        >
                            <svg viewBox="0 0 24 24" fill="currentColor" width="16" height="16">
                                <rect x="3" y="3" width="7" height="7" rx="1"></rect>
                                <rect x="14" y="3" width="7" height="7" rx="1"></rect>
                                <rect x="14" y="14" width="7" height="7" rx="1"></rect>
                                <rect x="3" y="14" width="7" height="7" rx="1"></rect>
                            </svg>
                        </button>
                    </div>
                </div>
            </div>

            {viewMode === "list" ? (
                <div
                    style={
                        useVirtualList
                            ? {
                                  position: "relative",
                                  height: `${totalHeight}px`,
                                  flexShrink: 0
                              }
                            : {
                                  display: "flex",
                                  flexDirection: "column",
                                  gap: "6px",
                                  paddingBottom: "20px"
                              }
                    }
                >
                    {visibleSlice.map((track, localIdx) => {
                        const idx = startIdx + localIdx;
                        const isCurrent = currentTrack?.path === track.path;
                        const isFav = favoriteSet.has(track.path);

                        return (
                            <div
                                key={track.id || track.path}
                                className={`track-row ${isCurrent ? "is-active" : ""}`}
                                onClick={() => handlePlayTrack(track)}
                                onContextMenu={(e) => handleContextMenu(e, track)}
                                style={
                                    useVirtualList
                                        ? {
                                              position: "absolute",
                                              top: `${idx * ROW_HEIGHT}px`,
                                              left: 0,
                                              right: 0,
                                              height: `${ROW_HEIGHT - 6}px`
                                          }
                                        : undefined
                                }
                            >
                                <span
                                    style={{
                                        width: "32px",
                                        fontSize: "0.85rem",
                                        color: isCurrent ? "var(--primary)" : "var(--text-muted)",
                                        fontWeight: "600"
                                    }}
                                >
                                    {String(idx + 1).padStart(2, "0")}
                                </span>

                                <Artwork
                                    trackPath={track.path}
                                    trackId={track.id}
                                    alt={track.title}
                                    width={38}
                                    height={38}
                                    borderRadius={10}
                                    iconSize={18}
                                    style={{ marginRight: "14px", flexShrink: 0 }}
                                />

                                <div style={{ flex: 1.5, minWidth: 0 }}>
                                    <div
                                        style={{
                                            fontSize: "0.88rem",
                                            fontWeight: "600",
                                            color: isCurrent
                                                ? "var(--primary)"
                                                : "var(--text-dark)",
                                            whiteSpace: "nowrap",
                                            overflow: "hidden",
                                            textOverflow: "ellipsis"
                                        }}
                                    >
                                        {track.title}
                                    </div>
                                    <div
                                        style={{
                                            fontSize: "0.76rem",
                                            color: "var(--text-muted)",
                                            whiteSpace: "nowrap",
                                            overflow: "hidden",
                                            textOverflow: "ellipsis"
                                        }}
                                    >
                                        {track.artist}
                                    </div>
                                </div>

                                <div
                                    style={{
                                        flex: 1,
                                        fontSize: "0.8rem",
                                        color: "var(--text-muted)",
                                        whiteSpace: "nowrap",
                                        overflow: "hidden",
                                        textOverflow: "ellipsis",
                                        padding: "0 10px"
                                    }}
                                >
                                    {track.album || "—"}
                                </div>

                                <div
                                    style={{
                                        width: "70px",
                                        fontSize: "0.8rem",
                                        color: "var(--text-muted)",
                                        fontVariantNumeric: "tabular-nums"
                                    }}
                                >
                                    {formatTime(track.duration)}
                                </div>

                                <button
                                    onClick={(e) => {
                                        e.stopPropagation();
                                        toggleFavorite(track.path);
                                    }}
                                    title={isFav ? "Unlike" : "Like"}
                                    className="icon-btn"
                                    style={{
                                        padding: "6px",
                                        color: isFav ? "var(--primary)" : "var(--text-muted)",
                                        marginRight: "10px"
                                    }}
                                >
                                    <svg
                                        viewBox="0 0 24 24"
                                        fill={isFav ? "currentColor" : "none"}
                                        stroke="currentColor"
                                        strokeWidth="2"
                                        width="16"
                                        height="16"
                                    >
                                        <path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"></path>
                                    </svg>
                                </button>

                                <button
                                    onClick={(e) => {
                                        e.stopPropagation();
                                        if (isCurrent) togglePause();
                                        else handlePlayTrack(track);
                                    }}
                                    style={{
                                        width: "32px",
                                        height: "32px",
                                        borderRadius: "50%",
                                        backgroundColor: isCurrent
                                            ? "var(--primary)"
                                            : "var(--surface-solid)",
                                        color: isCurrent ? "#0c0f14" : "var(--text-dark)",
                                        display: "flex",
                                        alignItems: "center",
                                        justifyContent: "center",
                                        border: `1px solid ${theme.border}`
                                    }}
                                >
                                    {isCurrent && isPlaying ? "⏸" : "▶"}
                                </button>
                            </div>
                        );
                    })}
                </div>
            ) : (
                <div
                    style={{
                        display: "grid",
                        gridTemplateColumns: "repeat(auto-fill, minmax(140px, 1fr))",
                        gap: "16px",
                        paddingBottom: "24px"
                    }}
                >
                    {sortedTracks.slice(0, 200).map((track) => {
                        const isCurrent = currentTrack?.path === track.path;
                        return (
                            <div
                                key={track.id || track.path}
                                onClick={() => handlePlayTrack(track)}
                                onContextMenu={(e) => handleContextMenu(e, track)}
                                className="glass-card"
                                style={{
                                    padding: "10px",
                                    cursor: "pointer",
                                    border: isCurrent
                                        ? "1px solid var(--primary)"
                                        : `1px solid ${theme.border}`
                                }}
                            >
                                <div
                                    style={{
                                        width: "100%",
                                        aspectRatio: "1",
                                        borderRadius: "12px",
                                        overflow: "hidden",
                                        backgroundColor: "var(--surface-solid)",
                                        marginBottom: "8px"
                                    }}
                                >
                                    <Artwork
                                        trackPath={track.path}
                                        trackId={track.id}
                                        alt={track.title}
                                        width="100%"
                                        height="100%"
                                        borderRadius={12}
                                        iconSize={32}
                                    />
                                </div>
                                <div
                                    style={{
                                        fontSize: "0.85rem",
                                        fontWeight: "700",
                                        color: isCurrent ? "var(--primary)" : "var(--text-dark)",
                                        whiteSpace: "nowrap",
                                        overflow: "hidden",
                                        textOverflow: "ellipsis"
                                    }}
                                >
                                    {track.title}
                                </div>
                                <div
                                    style={{
                                        fontSize: "0.75rem",
                                        color: "var(--text-muted)",
                                        whiteSpace: "nowrap",
                                        overflow: "hidden",
                                        textOverflow: "ellipsis",
                                        marginTop: "2px"
                                    }}
                                >
                                    {track.artist}
                                </div>
                            </div>
                        );
                    })}
                </div>
            )}

            {sortedTracks.length === 0 && (
                <div style={{ textAlign: "center", padding: "50px 20px", color: "var(--text-muted)" }}>
                    {filterOnlyFavorites
                        ? "You haven't liked any songs yet."
                        : "No songs found. Add music from Settings."}
                </div>
            )}
        </main>
    );
}

export default React.memo(LibraryComponent);
