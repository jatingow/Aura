import { useEffect, useState } from "react";
import { DspConfig, EqPreset } from "../types";
import { ipc, formatIpcError } from "../services/ipc";

const BAND_LABELS = [
    "31 Hz",
    "62 Hz",
    "125 Hz",
    "250 Hz",
    "500 Hz",
    "1 kHz",
    "2 kHz",
    "4 kHz",
    "8 kHz",
    "16 kHz"
];

interface EqualizerPanelProps {
    dspConfig: DspConfig;
    onUpdateConfig: (next: DspConfig) => void;
    notify: (msg: string) => void;
}

export default function EqualizerPanel({
    dspConfig,
    onUpdateConfig,
    notify
}: EqualizerPanelProps) {
    const [presets, setPresets] = useState<EqPreset[]>([]);
    const [newPresetName, setNewPresetName] = useState("");
    const [renameTarget, setRenameTarget] = useState("");

    useEffect(() => {
        void ipc
            .getEqPresets()
            .then(setPresets)
            .catch(() => {});
    }, []);

    const activePresetObj = presets.find((p) => p.name === dspConfig.eq.active_preset);

    const handleBandChange = (idx: number, valDb: number) => {
        const nextGains = [...dspConfig.eq.gains_db];
        nextGains[idx] = Math.max(-12, Math.min(12, valDb));
        onUpdateConfig({
            ...dspConfig,
            eq: {
                ...dspConfig.eq,
                gains_db: nextGains,
                active_preset: "Custom"
            }
        });
    };

    const handlePreampChange = (valDb: number) => {
        onUpdateConfig({
            ...dspConfig,
            eq: {
                ...dspConfig.eq,
                preamp_db: Math.max(-12, Math.min(12, valDb))
            }
        });
    };

    const handleApplyPreset = (presetName: string) => {
        const p = presets.find((item) => item.name === presetName);
        if (!p) return;
        onUpdateConfig({
            ...dspConfig,
            eq: {
                ...dspConfig.eq,
                enabled: true,
                gains_db: [...p.gains_db],
                preamp_db: p.preamp_db,
                active_preset: p.name
            }
        });
    };

    const handleResetFlat = () => {
        onUpdateConfig({
            ...dspConfig,
            eq: {
                ...dspConfig.eq,
                gains_db: new Array(10).fill(0),
                preamp_db: 0,
                active_preset: "Flat"
            }
        });
    };

    const handleSavePreset = async () => {
        const trimmed = newPresetName.trim();
        if (!trimmed) return;
        try {
            const updated = await ipc.saveCustomEqPreset(
                trimmed,
                dspConfig.eq.gains_db,
                dspConfig.eq.preamp_db
            );
            setPresets(updated);
            setNewPresetName("");
            onUpdateConfig({
                ...dspConfig,
                eq: {
                    ...dspConfig.eq,
                    active_preset: trimmed
                }
            });
            notify(`Saved EQ preset "${trimmed}".`);
        } catch (err) {
            notify(`Could not save preset: ${formatIpcError(err)}`);
        }
    };

    const handleRenamePreset = async () => {
        if (!activePresetObj || activePresetObj.is_builtin) return;
        const trimmed = renameTarget.trim();
        if (!trimmed) return;
        try {
            const updated = await ipc.renameCustomEqPreset(activePresetObj.name, trimmed);
            setPresets(updated);
            setRenameTarget("");
            onUpdateConfig({
                ...dspConfig,
                eq: {
                    ...dspConfig.eq,
                    active_preset: trimmed
                }
            });
            notify(`Renamed preset to "${trimmed}".`);
        } catch (err) {
            notify(`Could not rename preset: ${formatIpcError(err)}`);
        }
    };

    const handleDeletePreset = async () => {
        if (!activePresetObj || activePresetObj.is_builtin) return;
        try {
            const updated = await ipc.deleteCustomEqPreset(activePresetObj.name);
            setPresets(updated);
            onUpdateConfig({
                ...dspConfig,
                eq: {
                    ...dspConfig.eq,
                    active_preset: "Custom"
                }
            });
            notify(`Deleted preset "${activePresetObj.name}".`);
        } catch (err) {
            notify(`Could not delete preset: ${formatIpcError(err)}`);
        }
    };

    return (
        <div
            className="glass-card"
            style={{
                padding: "22px",
                borderRadius: "18px",
                display: "flex",
                flexDirection: "column",
                gap: "16px"
            }}
        >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", flexWrap: "wrap", gap: "12px" }}>
                <div>
                    <h3 style={{ margin: "0 0 4px 0", fontSize: "1.05rem", color: "var(--text-dark)" }}>
                        10-Band Graphic Equalizer
                    </h3>
                    <p style={{ margin: 0, color: "var(--text-muted)", fontSize: "0.82rem" }}>
                        Real-time biquad filtering with per-channel state, headroom protection, and smooth ramping.
                    </p>
                </div>
                <div style={{ display: "flex", gap: "8px", alignItems: "center" }}>
                    <button
                        onClick={() =>
                            onUpdateConfig({
                                ...dspConfig,
                                eq: { ...dspConfig.eq, enabled: !dspConfig.eq.enabled }
                            })
                        }
                        style={{
                            padding: "7px 14px",
                            borderRadius: "10px",
                            border: "1px solid var(--border-color)",
                            background: dspConfig.eq.enabled ? "var(--accent-primary)" : "var(--bg-subtle)",
                            color: dspConfig.eq.enabled ? "var(--primary-ink)" : "var(--text-dark)",
                            fontWeight: 700,
                            fontSize: "0.8rem",
                            cursor: "pointer"
                        }}
                    >
                        {dspConfig.eq.enabled ? "EQ Enabled" : "Bypassed"}
                    </button>
                    <button
                        onClick={handleResetFlat}
                        style={{
                            padding: "7px 12px",
                            borderRadius: "10px",
                            border: "1px solid var(--border-color)",
                            background: "var(--bg-subtle)",
                            color: "var(--text-dark)",
                            fontSize: "0.8rem",
                            cursor: "pointer"
                        }}
                    >
                        Reset Flat
                    </button>
                </div>
            </div>

            {/* Preset Selector & Preamp */}
            <div style={{ display: "flex", flexWrap: "wrap", gap: "14px", alignItems: "center" }}>
                <label style={{ display: "flex", alignItems: "center", gap: "8px", fontSize: "0.82rem", color: "var(--text-dark)" }}>
                    <span>Preset:</span>
                    <select
                        value={dspConfig.eq.active_preset}
                        onChange={(e) => handleApplyPreset(e.target.value)}
                        style={{
                            padding: "6px 10px",
                            borderRadius: "8px",
                            border: "1px solid var(--border-color)",
                            backgroundColor: "var(--surface-solid)",
                            color: "var(--text-dark)",
                            fontSize: "0.82rem"
                        }}
                    >
                        {presets.map((p) => (
                            <option key={p.name} value={p.name}>
                                {p.name} {p.is_builtin ? "" : "(Custom)"}
                            </option>
                        ))}
                        {!presets.some((p) => p.name === dspConfig.eq.active_preset) && (
                            <option value={dspConfig.eq.active_preset}>
                                {dspConfig.eq.active_preset}
                            </option>
                        )}
                    </select>
                </label>

                <label style={{ display: "flex", alignItems: "center", gap: "8px", fontSize: "0.82rem", color: "var(--text-dark)" }}>
                    <span>Preamp ({dspConfig.eq.preamp_db > 0 ? "+" : ""}{dspConfig.eq.preamp_db.toFixed(1)} dB):</span>
                    <input
                        type="range"
                        min={-12}
                        max={12}
                        step={0.5}
                        value={dspConfig.eq.preamp_db}
                        onChange={(e) => handlePreampChange(Number(e.target.value))}
                        style={{ width: "120px", accentColor: "var(--accent-primary)" }}
                    />
                </label>
            </div>

            {/* 10 Band Sliders */}
            <div
                style={{
                    display: "grid",
                    gridTemplateColumns: "repeat(10, minmax(46px, 1fr))",
                    gap: "8px",
                    padding: "12px 8px",
                    borderRadius: "12px",
                    background: "var(--bg-subtle)",
                    opacity: dspConfig.eq.enabled ? 1 : 0.6
                }}
            >
                {BAND_LABELS.map((label, idx) => {
                    const val = dspConfig.eq.gains_db[idx] ?? 0;
                    return (
                        <div
                            key={label}
                            style={{
                                display: "flex",
                                flexDirection: "column",
                                alignItems: "center",
                                gap: "6px"
                            }}
                        >
                            <span style={{ fontSize: "0.7rem", color: "var(--accent-primary)", fontWeight: 700 }}>
                                {val > 0 ? `+${val.toFixed(1)}` : val.toFixed(1)}
                            </span>
                            <input
                                type="range"
                                min={-12}
                                max={12}
                                step={0.5}
                                value={val}
                                onChange={(e) => handleBandChange(idx, Number(e.target.value))}
                                aria-label={`${label} gain`}
                                style={{
                                    writingMode: "vertical-lr" as React.CSSProperties["writingMode"],
                                    direction: "rtl",
                                    height: "110px",
                                    width: "24px",
                                    accentColor: "var(--accent-primary)",
                                    cursor: "pointer"
                                }}
                            />
                            <span style={{ fontSize: "0.7rem", color: "var(--text-muted)" }}>
                                {label}
                            </span>
                        </div>
                    );
                })}
            </div>

            {/* Custom Preset Management */}
            <div style={{ display: "flex", flexWrap: "wrap", gap: "8px", alignItems: "center" }}>
                <input
                    type="text"
                    placeholder="New custom preset name..."
                    value={newPresetName}
                    onChange={(e) => setNewPresetName(e.target.value)}
                    style={{
                        padding: "6px 10px",
                        borderRadius: "8px",
                        border: "1px solid var(--border-color)",
                        background: "var(--bg-card)",
                        color: "var(--text-dark)",
                        fontSize: "0.8rem",
                        minWidth: "180px"
                    }}
                />
                <button
                    onClick={handleSavePreset}
                    style={{
                        padding: "6px 12px",
                        borderRadius: "8px",
                        border: "1px solid var(--border-color)",
                        background: "var(--bg-subtle)",
                        color: "var(--text-dark)",
                        fontSize: "0.8rem",
                        cursor: "pointer"
                    }}
                >
                    Save Preset
                </button>

                {activePresetObj && !activePresetObj.is_builtin && (
                    <>
                        <input
                            type="text"
                            placeholder="Rename selected..."
                            value={renameTarget}
                            onChange={(e) => setRenameTarget(e.target.value)}
                            style={{
                                padding: "6px 10px",
                                borderRadius: "8px",
                                border: "1px solid var(--border-color)",
                                background: "var(--bg-card)",
                                color: "var(--text-dark)",
                                fontSize: "0.8rem",
                                width: "140px"
                            }}
                        />
                        <button
                            onClick={handleRenamePreset}
                            style={{
                                padding: "6px 10px",
                                borderRadius: "8px",
                                border: "1px solid var(--border-color)",
                                background: "var(--bg-subtle)",
                                color: "var(--text-dark)",
                                fontSize: "0.8rem",
                                cursor: "pointer"
                            }}
                        >
                            Rename
                        </button>
                        <button
                            onClick={handleDeletePreset}
                            style={{
                                padding: "6px 10px",
                                borderRadius: "8px",
                                border: "1px solid rgba(239,68,68,0.4)",
                                background: "rgba(239,68,68,0.12)",
                                color: "#f87171",
                                fontSize: "0.8rem",
                                cursor: "pointer"
                            }}
                        >
                            Delete
                        </button>
                    </>
                )}
            </div>
        </div>
    );
}
