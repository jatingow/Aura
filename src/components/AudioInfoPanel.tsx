import { useEffect, useState } from "react";
import { AudioTechnicalInfo } from "../types";
import { ipc } from "../services/ipc";
import { formatTime } from "../utils";

interface AudioInfoPanelProps {
    trackId: string | null;
}

export default function AudioInfoPanel({ trackId }: AudioInfoPanelProps) {
    const [info, setInfo] = useState<AudioTechnicalInfo | null>(null);

    useEffect(() => {
        void ipc
            .getAudioTechnicalInfo()
            .then(setInfo)
            .catch(() => setInfo(null));
    }, [trackId]);

    if (!info) return null;

    const fmtSize = info.file_size
        ? `${(info.file_size / (1024 * 1024)).toFixed(2)} MB`
        : "Unknown";

    const rows: Array<[string, string]> = [
        ["Format / Codec", info.codec || info.format || "Unknown"],
        ["Bitrate", info.bitrate_kbps ? `${info.bitrate_kbps} kbps` : "Unknown"],
        ["Source Sample Rate", info.source_sample_rate ? `${info.source_sample_rate} Hz` : "Unknown"],
        ["Output Sample Rate", info.output_sample_rate ? `${info.output_sample_rate} Hz` : "Unknown"],
        ["Bit Depth", info.bit_depth ? `${info.bit_depth}-bit` : "Unknown"],
        ["Channels", info.channels ? `${info.channels} ch` : "Unknown"],
        ["File Size", fmtSize],
        ["Duration", info.duration_secs ? formatTime(info.duration_secs) : "Unknown"],
        ["Output Device", info.active_device || "System Default"],
        [
            "DSP State",
            [
                info.eq_enabled ? "10-Band EQ" : "EQ Bypassed",
                info.replay_gain_mode !== "disabled"
                    ? `ReplayGain (${info.replay_gain_mode}${
                          info.applied_replay_gain_db != null
                              ? ` ${info.applied_replay_gain_db > 0 ? "+" : ""}${info.applied_replay_gain_db.toFixed(1)} dB`
                              : ""
                      })`
                    : "ReplayGain Off",
                info.crossfade_secs > 0
                    ? `Crossfade ${info.crossfade_secs.toFixed(1)}s`
                    : info.gapless_enabled
                    ? "Gapless On"
                    : "Standard"
            ].join(" • ")
        ]
    ];

    return (
        <div
            style={{
                padding: "12px 14px",
                borderRadius: "12px",
                background: "rgba(0,0,0,0.28)",
                border: "1px solid rgba(255,255,255,0.1)",
                display: "grid",
                gridTemplateColumns: "repeat(auto-fit, minmax(165px, 1fr))",
                gap: "8px 14px",
                fontSize: "0.78rem"
            }}
        >
            {rows.map(([label, value]) => (
                <div key={label} style={{ display: "flex", flexDirection: "column", gap: "2px" }}>
                    <span style={{ color: "rgba(255,255,255,0.55)", fontSize: "0.7rem" }}>{label}</span>
                    <span style={{ color: "#fff", fontWeight: 600 }}>{value}</span>
                </div>
            ))}
        </div>
    );
}
