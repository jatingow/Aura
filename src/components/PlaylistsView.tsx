import { useState, useEffect, useCallback } from "react";
import { PlaybackContext, PlaylistEntry, PlaylistSummary, Track } from "../types";
import { ipc, formatIpcError } from "../services/ipc";
import { formatTime } from "../utils";

interface PlaylistsViewProps {
    playlists: PlaylistSummary[];
    onRefreshPlaylists: () => Promise<void>;
    currentTrack: Track | null;
    isPlaying: boolean;
    handlePlayTrack: (
        track: Track,
        addToHistory?: boolean,
        context?: PlaybackContext,
        contextTracks?: Track[]
    ) => void;
    togglePause: () => void;
    addToQueue: (track: Track) => void;
    notify: (msg: string) => void;
}

export default function PlaylistsView({
    playlists,
    onRefreshPlaylists,
    currentTrack,
    isPlaying: _isPlaying,
    handlePlayTrack,
    togglePause,
    addToQueue,
    notify
}: PlaylistsViewProps) {
    const [selectedPlaylistId, setSelectedPlaylistId] = useState<number | null>(
        playlists[0]?.id ?? null
    );
    const [entries, setEntries] = useState<PlaylistEntry[]>([]);
    const [newName, setNewName] = useState("");
    const [editingId, setEditingId] = useState<number | null>(null);
    const [editingName, setEditingName] = useState("");

    const selectedPlaylist = playlists.find((p) => p.id === selectedPlaylistId) ?? null;

    const loadEntries = useCallback(async (playlistId: number | null) => {
        if (playlistId === null) {
            setEntries([]);
            return;
        }
        try {
            const list = await ipc.getPlaylistTracks(playlistId);
            setEntries(list);
        } catch (err) {
            notify(`Could not load playlist: ${formatIpcError(err)}`);
        }
    }, [notify]);

    useEffect(() => {
        if (selectedPlaylistId === null && playlists.length > 0) {
            setSelectedPlaylistId(playlists[0].id);
            return;
        }
        void loadEntries(selectedPlaylistId);
    }, [selectedPlaylistId, playlists, loadEntries]);

    const handleCreate = async (e: React.FormEvent) => {
        e.preventDefault();
        if (!newName.trim()) return;
        try {
            const created = await ipc.createPlaylist(newName.trim());
            setNewName("");
            await onRefreshPlaylists();
            setSelectedPlaylistId(created.id);
            notify(`Created playlist "${created.name}".`);
        } catch (err) {
            notify(`Could not create playlist: ${formatIpcError(err)}`);
        }
    };

    const handleRename = async (playlistId: number) => {
        if (!editingName.trim()) return;
        try {
            await ipc.renamePlaylist(playlistId, editingName.trim());
            setEditingId(null);
            await onRefreshPlaylists();
            notify("Playlist renamed.");
        } catch (err) {
            notify(`Could not rename playlist: ${formatIpcError(err)}`);
        }
    };

    const handleDelete = async (playlist: PlaylistSummary) => {
        if (
            !window.confirm(
                `Delete playlist "${playlist.name}"? Your music files on disk will not be deleted.`
            )
        ) {
            return;
        }
        try {
            await ipc.deletePlaylist(playlist.id);
            if (selectedPlaylistId === playlist.id) {
                setSelectedPlaylistId(null);
            }
            await onRefreshPlaylists();
            notify(`Deleted playlist "${playlist.name}".`);
        } catch (err) {
            notify(`Could not delete playlist: ${formatIpcError(err)}`);
        }
    };

    const handleRemoveEntry = async (entryId: number) => {
        if (selectedPlaylistId === null) return;
        try {
            await ipc.removePlaylistEntry(selectedPlaylistId, entryId);
            await Promise.all([loadEntries(selectedPlaylistId), onRefreshPlaylists()]);
        } catch (err) {
            notify(`Could not remove track: ${formatIpcError(err)}`);
        }
    };

    const handleMoveEntry = async (index: number, direction: -1 | 1) => {
        if (selectedPlaylistId === null) return;
        const targetIndex = index + direction;
        if (targetIndex < 0 || targetIndex >= entries.length) return;
        const reordered = [...entries];
        const [moved] = reordered.splice(index, 1);
        reordered.splice(targetIndex, 0, moved);
        setEntries(reordered);
        try {
            await ipc.reorderPlaylistTracks(
                selectedPlaylistId,
                reordered.map((e) => e.entry_id)
            );
            await loadEntries(selectedPlaylistId);
        } catch (err) {
            notify(`Could not reorder playlist: ${formatIpcError(err)}`);
            await loadEntries(selectedPlaylistId);
        }
    };

    const availableTracks = entries
        .map((e) => e.track)
        .filter((t) => t.is_available !== false);

    const handlePlayAll = () => {
        if (!selectedPlaylist || availableTracks.length === 0) {
            notify("No available tracks in this playlist.");
            return;
        }
        handlePlayTrack(
            availableTracks[0],
            true,
            { kind: "playlist", playlist_id: selectedPlaylist.id },
            availableTracks
        );
    };

    const handleShufflePlay = () => {
        if (!selectedPlaylist || availableTracks.length === 0) {
            notify("No available tracks in this playlist.");
            return;
        }
        const pick = availableTracks[Math.floor(Math.random() * availableTracks.length)];
        handlePlayTrack(
            pick,
            true,
            { kind: "playlist", playlist_id: selectedPlaylist.id },
            availableTracks
        );
    };

    const handleAddPlaylistToQueue = () => {
        if (availableTracks.length === 0) return;
        for (const t of availableTracks) {
            addToQueue(t);
        }
    };

    return (
        <main
            className="glass-panel aura-playlists-view"
            style={{
                flex: 1,
                display: "flex",
                flexDirection: "column",
                height: "100%",
                overflow: "hidden",
                padding: "26px 30px",
                borderRadius: "24px",
                gap: "20px"
            }}
        >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                <div>
                    <h2
                        style={{
                            fontSize: "1.8rem",
                            fontWeight: "800",
                            color: "var(--text-dark)",
                            margin: "0 0 4px 0"
                        }}
                    >
                        Playlists
                    </h2>
                    <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.85rem" }}>
                        Organize custom collections. Deleting playlists never deletes audio files.
                    </p>
                </div>

                <form onSubmit={handleCreate} style={{ display: "flex", gap: "8px" }}>
                    <input
                        type="text"
                        placeholder="New playlist name..."
                        value={newName}
                        onChange={(e) => setNewName(e.target.value)}
                        style={{
                            padding: "8px 14px",
                            borderRadius: "12px",
                            border: "1px solid var(--border)",
                            backgroundColor: "var(--surface)",
                            color: "var(--text-dark)",
                            fontSize: "0.84rem",
                            outline: "none"
                        }}
                    />
                    <button
                        type="submit"
                        style={{
                            padding: "8px 16px",
                            borderRadius: "12px",
                            backgroundColor: "var(--primary)",
                            color: "var(--primary-ink)",
                            fontWeight: "700",
                            fontSize: "0.84rem",
                            cursor: "pointer"
                        }}
                    >
                        + Create
                    </button>
                </form>
            </div>

            <div style={{ display: "flex", gap: "20px", flex: 1, overflow: "hidden" }}>
                {/* Left: Playlist list */}
                <div
                    className="aura-dock-scroll-region"
                    style={{
                        width: "260px",
                        display: "flex",
                        flexDirection: "column",
                        gap: "8px",
                        overflowY: "auto",
                        paddingRight: "6px"
                    }}
                >
                    {playlists.length === 0 ? (
                        <div
                            className="glass-card"
                            style={{
                                padding: "18px",
                                borderRadius: "14px",
                                color: "var(--text-muted)",
                                fontSize: "0.84rem"
                            }}
                        >
                            No playlists yet. Create one above or right-click any track to add it.
                        </div>
                    ) : (
                        playlists.map((pl) => {
                            const active = pl.id === selectedPlaylistId;
                            return (
                                <div
                                    key={pl.id}
                                    onClick={() => setSelectedPlaylistId(pl.id)}
                                    className="glass-card"
                                    style={{
                                        padding: "12px 14px",
                                        borderRadius: "14px",
                                        cursor: "pointer",
                                        border: active
                                            ? "1px solid var(--primary)"
                                            : "1px solid var(--border)",
                                        backgroundColor: active
                                            ? "var(--primary-soft)"
                                            : "var(--card-bg)"
                                    }}
                                >
                                    {editingId === pl.id ? (
                                        <div
                                            style={{ display: "flex", gap: "6px" }}
                                            onClick={(e) => e.stopPropagation()}
                                        >
                                            <input
                                                type="text"
                                                value={editingName}
                                                onChange={(e) => setEditingName(e.target.value)}
                                                style={{
                                                    flex: 1,
                                                    padding: "4px 8px",
                                                    borderRadius: "8px",
                                                    border: "1px solid var(--border)",
                                                    backgroundColor: "var(--surface)",
                                                    color: "var(--text-dark)",
                                                    fontSize: "0.82rem"
                                                }}
                                            />
                                            <button
                                                onClick={() => void handleRename(pl.id)}
                                                style={{
                                                    padding: "4px 8px",
                                                    borderRadius: "8px",
                                                    backgroundColor: "var(--primary)",
                                                    color: "var(--primary-ink)",
                                                    fontWeight: "700",
                                                    fontSize: "0.75rem"
                                                }}
                                            >
                                                Save
                                            </button>
                                        </div>
                                    ) : (
                                        <div
                                            style={{
                                                display: "flex",
                                                justifyContent: "space-between",
                                                alignItems: "center",
                                                gap: "8px"
                                            }}
                                        >
                                            <div style={{ minWidth: 0 }}>
                                                <div
                                                    style={{
                                                        fontWeight: "700",
                                                        fontSize: "0.9rem",
                                                        color: "var(--text-dark)",
                                                        whiteSpace: "nowrap",
                                                        overflow: "hidden",
                                                        textOverflow: "ellipsis"
                                                    }}
                                                >
                                                    {pl.name}
                                                </div>
                                                <div
                                                    style={{
                                                        fontSize: "0.75rem",
                                                        color: "var(--text-muted)"
                                                    }}
                                                >
                                                    {pl.track_count} tracks •{" "}
                                                    {formatTime(pl.total_duration_ms / 1000)}
                                                </div>
                                            </div>
                                            <div
                                                style={{ display: "flex", gap: "4px" }}
                                                onClick={(e) => e.stopPropagation()}
                                            >
                                                <button
                                                    onClick={() => {
                                                        setEditingId(pl.id);
                                                        setEditingName(pl.name);
                                                    }}
                                                    title="Rename"
                                                    className="icon-btn"
                                                    style={{ fontSize: "0.75rem", padding: "4px 6px" }}
                                                >
                                                    ✎
                                                </button>
                                                <button
                                                    onClick={() => void handleDelete(pl)}
                                                    title="Delete playlist"
                                                    className="icon-btn"
                                                    style={{
                                                        fontSize: "0.75rem",
                                                        padding: "4px 6px",
                                                        color: "#f87171"
                                                    }}
                                                >
                                                    ✕
                                                </button>
                                            </div>
                                        </div>
                                    )}
                                </div>
                            );
                        })
                    )}
                </div>

                {/* Right: Selected Playlist tracks */}
                <div
                    className="glass-card"
                    style={{
                        flex: 1,
                        borderRadius: "18px",
                        padding: "18px",
                        display: "flex",
                        flexDirection: "column",
                        gap: "14px",
                        overflow: "hidden"
                    }}
                >
                    {selectedPlaylist ? (
                        <>
                            <div
                                style={{
                                    display: "flex",
                                    justifyContent: "space-between",
                                    alignItems: "center",
                                    borderBottom: "1px solid var(--border)",
                                    paddingBottom: "12px"
                                }}
                            >
                                <div>
                                    <h3 style={{ margin: 0, color: "var(--text-dark)" }}>
                                        {selectedPlaylist.name}
                                    </h3>
                                    <span style={{ fontSize: "0.78rem", color: "var(--text-muted)" }}>
                                        {selectedPlaylist.track_count} tracks •{" "}
                                        {formatTime(selectedPlaylist.total_duration_ms / 1000)}
                                    </span>
                                </div>
                                <div style={{ display: "flex", gap: "8px" }}>
                                    <button
                                        onClick={handlePlayAll}
                                        disabled={availableTracks.length === 0}
                                        style={{
                                            padding: "7px 14px",
                                            borderRadius: "10px",
                                            backgroundColor: "var(--primary)",
                                            color: "var(--primary-ink)",
                                            fontWeight: "700",
                                            fontSize: "0.8rem",
                                            cursor:
                                                availableTracks.length === 0
                                                    ? "default"
                                                    : "pointer"
                                        }}
                                    >
                                        ▶ Play All
                                    </button>
                                    <button
                                        onClick={handleShufflePlay}
                                        disabled={availableTracks.length === 0}
                                        style={{
                                            padding: "7px 14px",
                                            borderRadius: "10px",
                                            backgroundColor: "var(--surface)",
                                            color: "var(--text-dark)",
                                            border: "1px solid var(--border)",
                                            fontWeight: "600",
                                            fontSize: "0.8rem",
                                            cursor:
                                                availableTracks.length === 0
                                                    ? "default"
                                                    : "pointer"
                                        }}
                                    >
                                        Shuffle
                                    </button>
                                    <button
                                        onClick={handleAddPlaylistToQueue}
                                        disabled={availableTracks.length === 0}
                                        style={{
                                            padding: "7px 14px",
                                            borderRadius: "10px",
                                            backgroundColor: "var(--surface)",
                                            color: "var(--text-dark)",
                                            border: "1px solid var(--border)",
                                            fontWeight: "600",
                                            fontSize: "0.8rem",
                                            cursor:
                                                availableTracks.length === 0
                                                    ? "default"
                                                    : "pointer"
                                        }}
                                    >
                                        + Queue
                                    </button>
                                </div>
                            </div>

                            <div className="aura-dock-scroll-region" style={{ flex: 1, overflowY: "auto", display: "flex", flexDirection: "column", gap: "6px" }}>
                                {entries.length === 0 ? (
                                    <p style={{ color: "var(--text-muted)", fontSize: "0.85rem" }}>
                                        This playlist is empty. Right-click any track in your library to add it.
                                    </p>
                                ) : (
                                    entries.map((entry, idx) => {
                                        const isUnavailable = entry.track.is_available === false;
                                        const isActive =
                                            currentTrack?.path.toLowerCase() ===
                                            entry.track.path.toLowerCase();
                                        return (
                                            <div
                                                key={entry.entry_id}
                                                onClick={() => {
                                                    if (isUnavailable) {
                                                        notify("Track file is currently unavailable.");
                                                        return;
                                                    }
                                                    if (isActive) {
                                                        togglePause();
                                                    } else {
                                                        handlePlayTrack(
                                                            entry.track,
                                                            true,
                                                            {
                                                                kind: "playlist",
                                                                playlist_id: selectedPlaylist.id
                                                            },
                                                            availableTracks
                                                        );
                                                    }
                                                }}
                                                style={{
                                                    display: "flex",
                                                    alignItems: "center",
                                                    justifyContent: "space-between",
                                                    padding: "10px 12px",
                                                    borderRadius: "10px",
                                                    backgroundColor: isActive
                                                        ? "var(--primary-soft)"
                                                        : "var(--surface)",
                                                    opacity: isUnavailable ? 0.5 : 1,
                                                    cursor: isUnavailable ? "not-allowed" : "pointer"
                                                }}
                                            >
                                                <div style={{ display: "flex", alignItems: "center", gap: "12px", minWidth: 0 }}>
                                                    <span style={{ fontSize: "0.78rem", color: "var(--text-muted)", width: "22px" }}>
                                                        {idx + 1}
                                                    </span>
                                                    <div style={{ minWidth: 0 }}>
                                                        <div
                                                            style={{
                                                                fontWeight: "600",
                                                                fontSize: "0.88rem",
                                                                color: isActive
                                                                    ? "var(--primary)"
                                                                    : "var(--text-dark)",
                                                                whiteSpace: "nowrap",
                                                                overflow: "hidden",
                                                                textOverflow: "ellipsis"
                                                            }}
                                                        >
                                                            {entry.track.title}
                                                            {isUnavailable && " (Unavailable)"}
                                                        </div>
                                                        <div
                                                            style={{
                                                                fontSize: "0.76rem",
                                                                color: "var(--text-muted)"
                                                            }}
                                                        >
                                                            {entry.track.artist} • {entry.track.album}
                                                        </div>
                                                    </div>
                                                </div>

                                                <div
                                                    style={{ display: "flex", alignItems: "center", gap: "6px" }}
                                                    onClick={(e) => e.stopPropagation()}
                                                >
                                                    <span style={{ fontSize: "0.76rem", color: "var(--text-muted)", marginRight: "6px" }}>
                                                        {formatTime(entry.track.duration)}
                                                    </span>
                                                    <button
                                                        onClick={() => void handleMoveEntry(idx, -1)}
                                                        disabled={idx === 0}
                                                        className="icon-btn"
                                                        title="Move up"
                                                        style={{ fontSize: "0.75rem", padding: "4px 6px" }}
                                                    >
                                                        ↑
                                                    </button>
                                                    <button
                                                        onClick={() => void handleMoveEntry(idx, 1)}
                                                        disabled={idx === entries.length - 1}
                                                        className="icon-btn"
                                                        title="Move down"
                                                        style={{ fontSize: "0.75rem", padding: "4px 6px" }}
                                                    >
                                                        ↓
                                                    </button>
                                                    <button
                                                        onClick={() => void handleRemoveEntry(entry.entry_id)}
                                                        className="icon-btn"
                                                        title="Remove from playlist"
                                                        style={{ fontSize: "0.75rem", padding: "4px 6px", color: "#f87171" }}
                                                    >
                                                        ✕
                                                    </button>
                                                </div>
                                            </div>
                                        );
                                    })
                                )}
                            </div>
                        </>
                    ) : (
                        <div style={{ color: "var(--text-muted)", fontSize: "0.88rem" }}>
                            Select or create a playlist to view its tracks.
                        </div>
                    )}
                </div>
            </div>
        </main>
    );
}
