import { useEffect, useMemo, useRef, useState } from "react";
import type { PlaybackContext, Track } from "../types";
import { formatTime, invalidateArtworkCacheForTrack } from "../utils";
import { albumKey, groupAlbums, type AlbumSortMode } from "../services/albums";
import TrackCover from "./shared/TrackCover";
import MediaTile from "./shared/MediaTile";
import TrackMetadataEditor from "./TrackMetadataEditor";

interface AlbumsViewProps {
    tracks: Track[];
    currentTrack: Track | null;
    isPlaying: boolean;
    handlePlayTrack: (track: Track, addToHistory?: boolean, context?: PlaybackContext, contextTracks?: Track[]) => void;
    handleContextMenu: (event: React.MouseEvent, track: Track) => void;
    addToQueue: (track: Track) => void;
    onMetadataSaved: (track: Track) => void;
    setShuffle: (enabled: boolean) => void;
    onAlbumArtworkChange: (art: string | null) => void;
}

export default function AlbumsView({ tracks, currentTrack, isPlaying, handlePlayTrack, handleContextMenu, addToQueue, onMetadataSaved, setShuffle, onAlbumArtworkChange }: AlbumsViewProps) {
    const [selectedKey, setSelectedKey] = useState<string | null>(null);
    const [sortMode, setSortMode] = useState<AlbumSortMode>("title-asc");
    const [editing, setEditing] = useState<Track | null>(null);
    const [artRevision, setArtRevision] = useState(0);
    const mainRef = useRef<HTMLElement>(null);
    const gridScroll = useRef(0);
    const albums = useMemo(() => groupAlbums(tracks, sortMode), [tracks, sortMode]);
    const selected = albums.find(album => album.key === selectedKey);
    const multiDisc = new Set(selected?.tracks.map(track => track.disc_number || 1)).size > 1;

    useEffect(() => {
        mainRef.current?.scrollTo({ top: selectedKey ? 0 : gridScroll.current });
        if (!selectedKey) onAlbumArtworkChange(null);
    }, [selectedKey, onAlbumArtworkChange]);

    useEffect(() => () => onAlbumArtworkChange(null), [onAlbumArtworkChange]);

    const playAlbumTrack = (track: Track) => {
        if (selected) handlePlayTrack(track, true, { kind: "album", title: selected.title }, selected.tracks);
    };

    const onSaved = (updated: Track) => {
        invalidateArtworkCacheForTrack(updated.path, updated.id);
        setEditing(null);
        setArtRevision(previous => previous + 1);
        // A renamed album may no longer exist under its old key.
        if (selected?.tracks.length === 1 && albumKey(updated) !== selectedKey) setSelectedKey(albumKey(updated));
        onMetadataSaved(updated);
    };

    return (
        <main ref={mainRef} className={`glass-panel albums-view ${selected ? "album-detail-page" : ""}`}>
            {!selected ? <>
                <header className="albums-heading">
                    <div>
                        <h2>Albums</h2>
                        <p>{albums.length} {albums.length === 1 ? "album" : "albums"} in your library</p>
                    </div>
                    <label className="album-sort-control">
                        <span>Sort by</span>
                        <select value={sortMode} onChange={event => { setSortMode(event.target.value as AlbumSortMode); gridScroll.current = 0; mainRef.current?.scrollTo({ top: 0 }); }} aria-label="Sort albums">
                            <option value="title-asc">Album title (A–Z)</option>
                            <option value="title-desc">Album title (Z–A)</option>
                            <option value="artist-asc">Artist (A–Z)</option>
                        </select>
                    </label>
                </header>
                {albums.length === 0 ? <div className="albums-empty">Add music to your library to explore albums.</div> : (
                    <div className="media-grid">
                        {albums.map(album => (
                            <MediaTile
                                key={album.key}
                                title={album.title}
                                subtitle={album.artist}
                                label={`Open album ${album.title} by ${album.artist}, ${album.tracks.length} ${album.tracks.length === 1 ? "track" : "tracks"}`}
                                onClick={() => { gridScroll.current = mainRef.current?.scrollTop ?? 0; setSelectedKey(album.key); }}
                            >
                                <TrackCover track={album.tracks[0]} alt="" revision={artRevision} />
                            </MediaTile>
                        ))}
                    </div>
                )}
            </> : <>
                <button className="album-back-button" onClick={() => setSelectedKey(null)}>
                    <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="m15 18-6-6 6-6"/></svg> All albums
                </button>
                <div className="album-detail-hero">
                    <TrackCover key={selected.key} track={selected.tracks[0]} alt={selected.title} eager revision={artRevision} iconSize={54} onArtworkChange={onAlbumArtworkChange} />
                    <div className="album-detail-info">
                        <h1>{selected.title}</h1>
                        <p className="album-detail-artist">{selected.artist}</p>
                        <p className="album-detail-summary">{[[...new Set(selected.tracks.flatMap(t => t.genre?.split(",").map(genre => genre.trim()).filter(Boolean) ?? []))].slice(0, 3).join(" / "), selected.tracks.find(t => t.year)?.year, `${selected.tracks.length} ${selected.tracks.length === 1 ? "track" : "tracks"}`, formatTime(selected.tracks.reduce((sum, track) => sum + track.duration, 0))].filter(Boolean).join(" · ")}</p>
                        <div className="album-detail-actions">
                            <button className="album-primary-button album-play-action" onClick={() => { setShuffle(false); playAlbumTrack(selected.tracks[0]); }}><svg aria-hidden="true" viewBox="0 0 24 24" width="18" height="18" fill="currentColor"><path d="M8 4v16l13-8z"/></svg> Play album</button>
                            <button className="album-secondary-button" onClick={() => { setShuffle(true); playAlbumTrack(selected.tracks[Math.floor(Math.random() * selected.tracks.length)]); }}>
                                <svg aria-hidden="true" viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="m3 5 15 14m-4 0h4v-4M3 19 18 5m-4 0h4v4" /></svg> Shuffle album
                            </button>
                            <button className="album-secondary-button" onClick={() => selected.tracks.forEach(addToQueue)}>+ Add to queue</button>
                        </div>
                    </div>
                </div>
                <div className="album-table-wrap">
                    <table className="album-track-table">
                        <thead><tr><th scope="col">#</th><th scope="col">Title</th><th scope="col">Artist</th><th scope="col">Genre</th><th scope="col" className="album-track-time">Time</th><th scope="col"><span className="album-sr-only">Edit metadata</span></th></tr></thead>
                        <tbody>
                            {selected.tracks.map((track, index) => {
                                const disc = track.disc_number || 1;
                                const discHeader = multiDisc && (index === 0 || (selected.tracks[index - 1].disc_number || 1) !== disc);
                                const active = track.path === currentTrack?.path;
                                return <TrackRows key={track.id || track.path} track={track} discHeader={discHeader} disc={disc} active={active} isPlaying={isPlaying} onPlay={() => playAlbumTrack(track)} onEdit={() => setEditing(track)} onContextMenu={handleContextMenu} />;
                            })}
                        </tbody>
                    </table>
                </div>
            </>}
            {editing && <TrackMetadataEditor key={editing.id || editing.path} track={editing} onClose={() => setEditing(null)} onSaved={onSaved} />}
        </main>
    );
}

function TrackRows({ track, discHeader, disc, active, isPlaying, onPlay, onEdit, onContextMenu }: {
    track: Track; discHeader: boolean; disc: number; active: boolean; isPlaying: boolean;
    onPlay: () => void; onEdit: () => void; onContextMenu: (event: React.MouseEvent, track: Track) => void;
}) {
    return <>
        {discHeader && <tr className="album-disc-header"><th colSpan={6} scope="rowgroup">Disc {disc}</th></tr>}
        <tr className={`album-track-row${active ? " album-track-active" : ""}`} onContextMenu={event => onContextMenu(event, track)}>
            <td><button className="album-track-number" onClick={onPlay} aria-label={`Play ${track.title}`} title={`Play ${track.title}`}>{active && isPlaying ? "▶" : track.track_number || "—"}</button></td>
            <td><button className="album-track-title" onClick={onPlay} title={track.title}>{track.title}</button></td>
            <td title={track.artist}>{track.artist || "Unknown Artist"}</td>
            <td title={track.genre || "Unknown genre"}>{track.genre || "—"}</td>
            <td className="album-track-time">{formatTime(track.duration)}</td>
            <td><button className="album-edit-button" onClick={onEdit} title={`Edit metadata: ${track.title}`} aria-label={`Edit metadata for ${track.title}`}><svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" stroke="currentColor" strokeWidth="1.8" fill="none" strokeLinecap="round" strokeLinejoin="round"><path d="m15 5 4 4M4 20l4-.8L20 7a2.8 2.8 0 0 0-4-4L4 15z"/></svg><span>Edit</span></button></td>
        </tr>
    </>;
}
