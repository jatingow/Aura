import { useState, useEffect } from "react";
import { AnalyticsSummary, Track } from "../types";
import { ipc } from "../services/ipc";
import { formatTime } from "../utils";

interface AnalyticsViewProps {
    tracks: Track[];
    handlePlayTrack: (track: Track) => void;
}

function formatListeningDuration(ms: number): string {
    const totalMinutes = Math.floor(ms / 60000);
    if (totalMinutes < 60) {
        return `${totalMinutes}m`;
    }
    const hours = (ms / 3_600_000).toFixed(1);
    return `${hours}h`;
}

export default function AnalyticsView({ tracks, handlePlayTrack }: AnalyticsViewProps) {
    const [rangeDays, setRangeDays] = useState<number | null>(null);
    const [bucketTab, setBucketTab] = useState<"daily" | "weekly" | "monthly">("daily");
    const [summary, setSummary] = useState<AnalyticsSummary | null>(null);

    useEffect(() => {
        let cancelled = false;
        void ipc
            .getAnalyticsSummary(rangeDays)
            .then((res) => {
                if (!cancelled) setSummary(res);
            })
            .catch((err) => {
                console.warn("Analytics query failed:", err);
            });
        return () => {
            cancelled = true;
        };
    }, [rangeDays, tracks]);

    const totalCounted = summary?.total_counted_plays ?? 0;
    const legacyPlays = summary?.legacy_total_plays ?? 0;
    const displayPlays = rangeDays === null ? totalCounted + legacyPlays : totalCounted;
    const totalListenedMs = summary?.total_listened_ms ?? 0;

    const topTrack = summary?.top_tracks[0] ?? null;
    const topArtist = summary?.top_artists[0] ?? null;

    const activeBuckets =
        bucketTab === "daily"
            ? summary?.daily_stats ?? []
            : bucketTab === "weekly"
              ? summary?.weekly_stats ?? []
              : summary?.monthly_stats ?? [];

    const maxBucketMs = Math.max(1, ...activeBuckets.map((b) => b.listened_ms));

    return (
        <main
            className="glass-panel"
            style={{
                flex: 1,
                display: "flex",
                flexDirection: "column",
                height: "100%",
                overflowY: "auto",
                padding: "26px 30px",
                borderRadius: "24px",
                gap: "24px"
            }}
        >
            {/* Header + Time-range filter */}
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
                        Listening Analytics
                    </h2>
                    <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.85rem" }}>
                        Calculated from recorded playback sessions (excluding pauses and seek jumps).
                    </p>
                </div>

                <div style={{ display: "flex", gap: "6px" }}>
                    {[
                        { label: "All Time", value: null },
                        { label: "30 Days", value: 30 },
                        { label: "7 Days", value: 7 }
                    ].map((opt) => {
                        const active = rangeDays === opt.value;
                        return (
                            <button
                                key={opt.label}
                                onClick={() => setRangeDays(opt.value)}
                                style={{
                                    padding: "7px 14px",
                                    borderRadius: "10px",
                                    border: "1px solid var(--border)",
                                    backgroundColor: active ? "var(--primary)" : "var(--surface-solid)",
                                    color: active ? "var(--primary-ink)" : "var(--text-dark)",
                                    fontWeight: "700",
                                    fontSize: "0.8rem",
                                    cursor: "pointer"
                                }}
                            >
                                {opt.label}
                            </button>
                        );
                    })}
                </div>
            </div>

            {/* Overview Stat Cards */}
            <div
                style={{
                    display: "grid",
                    gridTemplateColumns: "repeat(auto-fit, minmax(200px, 1fr))",
                    gap: "14px"
                }}
            >
                <div className="glass-card" style={{ padding: "16px", borderRadius: "16px" }}>
                    <span
                        style={{
                            fontSize: "0.74rem",
                            fontWeight: "700",
                            color: "var(--text-muted)",
                            textTransform: "uppercase",
                            letterSpacing: "0.5px"
                        }}
                    >
                        Counted Plays
                    </span>
                    <div
                        style={{
                            fontSize: "1.8rem",
                            fontWeight: "800",
                            color: "var(--primary)",
                            marginTop: "4px"
                        }}
                    >
                        {displayPlays}
                    </div>
                    <span style={{ fontSize: "0.74rem", color: "var(--text-muted)" }}>
                        {rangeDays === null && legacyPlays > 0
                            ? `${totalCounted} session + ${legacyPlays} legacy`
                            : `across ${tracks.length} library tracks`}
                    </span>
                </div>

                <div className="glass-card" style={{ padding: "16px", borderRadius: "16px" }}>
                    <span
                        style={{
                            fontSize: "0.74rem",
                            fontWeight: "700",
                            color: "var(--text-muted)",
                            textTransform: "uppercase",
                            letterSpacing: "0.5px"
                        }}
                    >
                        Actual Listening Time
                    </span>
                    <div
                        style={{
                            fontSize: "1.8rem",
                            fontWeight: "800",
                            color: "var(--text-dark)",
                            marginTop: "4px"
                        }}
                    >
                        {formatListeningDuration(totalListenedMs)}
                    </div>
                    <span style={{ fontSize: "0.74rem", color: "var(--text-muted)" }}>
                        recorded active playback
                    </span>
                </div>

                <div className="glass-card" style={{ padding: "16px", borderRadius: "16px" }}>
                    <span
                        style={{
                            fontSize: "0.74rem",
                            fontWeight: "700",
                            color: "var(--text-muted)",
                            textTransform: "uppercase",
                            letterSpacing: "0.5px"
                        }}
                    >
                        #1 Most Played Song
                    </span>
                    <div
                        style={{
                            fontSize: "1.1rem",
                            fontWeight: "800",
                            color: "var(--text-dark)",
                            marginTop: "6px",
                            whiteSpace: "nowrap",
                            overflow: "hidden",
                            textOverflow: "ellipsis"
                        }}
                    >
                        {topTrack ? topTrack.title : "None yet"}
                    </div>
                    <span style={{ fontSize: "0.74rem", color: "var(--primary)", fontWeight: "600" }}>
                        {topTrack ? `${topTrack.play_count ?? topTrack.playCount ?? 0} plays` : "Start listening"}
                    </span>
                </div>

                <div className="glass-card" style={{ padding: "16px", borderRadius: "16px" }}>
                    <span
                        style={{
                            fontSize: "0.74rem",
                            fontWeight: "700",
                            color: "var(--text-muted)",
                            textTransform: "uppercase",
                            letterSpacing: "0.5px"
                        }}
                    >
                        #1 Top Artist
                    </span>
                    <div
                        style={{
                            fontSize: "1.1rem",
                            fontWeight: "800",
                            color: "var(--text-dark)",
                            marginTop: "6px",
                            whiteSpace: "nowrap",
                            overflow: "hidden",
                            textOverflow: "ellipsis"
                        }}
                    >
                        {topArtist ? topArtist.name : "None yet"}
                    </div>
                    <span style={{ fontSize: "0.74rem", color: "var(--primary)", fontWeight: "600" }}>
                        {topArtist
                            ? `${topArtist.play_count} plays • ${formatListeningDuration(topArtist.listened_ms)}`
                            : "Start listening"}
                    </span>
                </div>
            </div>

            {/* Daily / Weekly / Monthly Listening Activity */}
            <div className="glass-card" style={{ padding: "18px", borderRadius: "18px" }}>
                <div
                    style={{
                        display: "flex",
                        justifyContent: "space-between",
                        alignItems: "center",
                        marginBottom: "14px"
                    }}
                >
                    <h3 style={{ fontSize: "1rem", fontWeight: "700", color: "var(--text-dark)", margin: 0 }}>
                        Listening Activity
                    </h3>
                    <div style={{ display: "flex", gap: "6px" }}>
                        {(["daily", "weekly", "monthly"] as const).map((tab) => (
                            <button
                                key={tab}
                                onClick={() => setBucketTab(tab)}
                                style={{
                                    padding: "5px 12px",
                                    borderRadius: "8px",
                                    border: "1px solid var(--border)",
                                    backgroundColor:
                                        bucketTab === tab ? "var(--primary-soft)" : "var(--surface)",
                                    color:
                                        bucketTab === tab ? "var(--primary)" : "var(--text-muted)",
                                    fontWeight: "700",
                                    fontSize: "0.76rem",
                                    textTransform: "capitalize",
                                    cursor: "pointer"
                                }}
                            >
                                {tab}
                            </button>
                        ))}
                    </div>
                </div>

                {activeBuckets.length === 0 ? (
                    <p style={{ fontSize: "0.84rem", color: "var(--text-muted)", margin: 0 }}>
                        No session listening activity recorded for this range yet.
                    </p>
                ) : (
                    <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                        {activeBuckets.map((b) => (
                            <div
                                key={b.label}
                                style={{
                                    display: "flex",
                                    alignItems: "center",
                                    gap: "12px",
                                    fontSize: "0.8rem"
                                }}
                            >
                                <span style={{ width: "86px", color: "var(--text-muted)" }}>
                                    {b.label}
                                </span>
                                <div
                                    style={{
                                        flex: 1,
                                        height: "8px",
                                        borderRadius: "4px",
                                        backgroundColor: "var(--surface)"
                                    }}
                                >
                                    <div
                                        style={{
                                            width: `${Math.max(4, (b.listened_ms / maxBucketMs) * 100)}%`,
                                            height: "100%",
                                            borderRadius: "4px",
                                            backgroundColor: "var(--primary)"
                                        }}
                                    />
                                </div>
                                <span style={{ width: "95px", textAlign: "right", color: "var(--text-dark)", fontWeight: "600" }}>
                                    {formatListeningDuration(b.listened_ms)} ({b.play_count})
                                </span>
                            </div>
                        ))}
                    </div>
                )}
            </div>

            {/* Split: Most Played Songs & Top Artists / Albums */}
            <div style={{ display: "grid", gridTemplateColumns: "1.2fr 0.8fr", gap: "20px" }}>
                <div className="glass-card" style={{ padding: "18px", borderRadius: "18px" }}>
                    <h3 style={{ fontSize: "1rem", fontWeight: "700", color: "var(--text-dark)", margin: "0 0 14px 0" }}>
                        Most Played Songs
                    </h3>

                    <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
                        {(summary?.top_tracks ?? []).map((track, idx) => (
                            <div
                                key={track.path}
                                onClick={() => handlePlayTrack(track)}
                                style={{
                                    display: "flex",
                                    alignItems: "center",
                                    padding: "8px 10px",
                                    borderRadius: "10px",
                                    cursor: "pointer"
                                }}
                            >
                                <span
                                    style={{
                                        width: "28px",
                                        fontSize: "0.85rem",
                                        fontWeight: "700",
                                        color: "var(--primary)"
                                    }}
                                >
                                    {String(idx + 1).padStart(2, "0")}
                                </span>
                                <div style={{ flex: 1, minWidth: 0 }}>
                                    <div
                                        style={{
                                            fontSize: "0.88rem",
                                            fontWeight: "600",
                                            color: "var(--text-dark)",
                                            whiteSpace: "nowrap",
                                            overflow: "hidden",
                                            textOverflow: "ellipsis"
                                        }}
                                    >
                                        {track.title}
                                    </div>
                                    <div style={{ fontSize: "0.75rem", color: "var(--text-muted)" }}>
                                        {track.artist} • {formatTime(track.duration)}
                                    </div>
                                </div>
                                <span style={{ fontSize: "0.8rem", fontWeight: "700", color: "var(--text-dark)" }}>
                                    {track.play_count ?? track.playCount ?? 0} plays
                                </span>
                            </div>
                        ))}
                        {(summary?.top_tracks.length ?? 0) === 0 && (
                            <p style={{ fontSize: "0.84rem", color: "var(--text-muted)", margin: 0 }}>
                                Play some tracks to build your listening statistics.
                            </p>
                        )}
                    </div>
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: "20px" }}>
                    <div className="glass-card" style={{ padding: "18px", borderRadius: "18px" }}>
                        <h3 style={{ fontSize: "1rem", fontWeight: "700", color: "var(--text-dark)", margin: "0 0 12px 0" }}>
                            Top Artists
                        </h3>
                        <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                            {(summary?.top_artists ?? []).map((artist, idx) => (
                                <div
                                    key={artist.name}
                                    style={{
                                        display: "flex",
                                        justifyContent: "space-between",
                                        fontSize: "0.84rem"
                                    }}
                                >
                                    <span style={{ color: "var(--text-dark)", fontWeight: "600" }}>
                                        {idx + 1}. {artist.name}
                                    </span>
                                    <span style={{ color: "var(--text-muted)" }}>
                                        {artist.play_count} plays
                                    </span>
                                </div>
                            ))}
                            {(summary?.top_artists.length ?? 0) === 0 && (
                                <p style={{ fontSize: "0.82rem", color: "var(--text-muted)", margin: 0 }}>
                                    No artist stats yet.
                                </p>
                            )}
                        </div>
                    </div>

                    <div className="glass-card" style={{ padding: "18px", borderRadius: "18px" }}>
                        <h3 style={{ fontSize: "1rem", fontWeight: "700", color: "var(--text-dark)", margin: "0 0 12px 0" }}>
                            Top Albums
                        </h3>
                        <div style={{ display: "flex", flexDirection: "column", gap: "8px" }}>
                            {(summary?.top_albums ?? []).map((album, idx) => (
                                <div
                                    key={album.name}
                                    style={{
                                        display: "flex",
                                        justifyContent: "space-between",
                                        fontSize: "0.84rem"
                                    }}
                                >
                                    <span style={{ color: "var(--text-dark)", fontWeight: "600" }}>
                                        {idx + 1}. {album.name}
                                    </span>
                                    <span style={{ color: "var(--text-muted)" }}>
                                        {album.play_count} plays
                                    </span>
                                </div>
                            ))}
                            {(summary?.top_albums.length ?? 0) === 0 && (
                                <p style={{ fontSize: "0.82rem", color: "var(--text-muted)", margin: 0 }}>
                                    No album stats yet.
                                </p>
                            )}
                        </div>
                    </div>
                </div>
            </div>
        </main>
    );
}
