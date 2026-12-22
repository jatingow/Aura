import { useEffect, useState } from "react";
import type { DspConfig } from "../../types";
import { MAX_CROSSFADE_SECONDS, transitionConfig, transitionMode, type TransitionMode } from "../../services/transitions";

const modes: { mode: TransitionMode; label: string; description: string }[] = [
    { mode: "standard", label: "Standard", description: "Play tracks normally, without pre-queueing or overlap." },
    { mode: "gapless", label: "Gapless", description: "Join successive tracks without an intentional pause or overlap." },
    { mode: "crossfade", label: "Crossfade", description: "Blend the end of one track into the next." }
];

export default function TransitionSettings({ config, onApply }: {
    config: DspConfig;
    onApply: (patch: Pick<DspConfig, "gapless_enabled" | "crossfade_secs">) => Promise<void>;
}) {
    const [mode, setMode] = useState<TransitionMode>(() => transitionMode(config));
    const [seconds, setSeconds] = useState(() => String(config.crossfade_secs > 0 ? config.crossfade_secs : 5));
    const [saving, setSaving] = useState(false);

    useEffect(() => {
        setMode(transitionMode(config));
        if (config.crossfade_secs > 0) setSeconds(String(Math.min(MAX_CROSSFADE_SECONDS, config.crossfade_secs)));
    }, [config.gapless_enabled, config.crossfade_secs]);

    const value = Number(seconds);
    const valid = mode !== "crossfade" || (seconds !== "" && Number.isFinite(value) && value >= 1 && value <= MAX_CROSSFADE_SECONDS);
    const patch = transitionConfig(mode, value);
    const changed = patch.gapless_enabled !== config.gapless_enabled || patch.crossfade_secs !== config.crossfade_secs;
    const save = async () => {
        if (!valid || !changed || saving) return;
        setSaving(true);
        try { await onApply(patch); }
        finally { setSaving(false); }
    };

    return <fieldset className="transition-settings" disabled={saving}>
        <legend>Track transitions</legend>
        <div className="transition-options">
            {modes.map(option => <label className={`transition-option ${mode === option.mode ? "transition-option--active" : ""}`} key={option.mode}>
                <input type="radio" name="track-transition" checked={mode === option.mode} onChange={() => setMode(option.mode)} />
                <strong>{option.label}</strong>
                <small>{option.description}</small>
            </label>)}
        </div>
        {mode === "crossfade" && <div className="transition-duration">
            <div className="transition-duration-label"><label htmlFor="crossfade-slider">Overlap duration</label><div className="transition-seconds">
                <input aria-label="Crossfade seconds" type="number" min={1} max={MAX_CROSSFADE_SECONDS} step={0.5} value={seconds} onChange={event => setSeconds(event.target.value)} />
                <span>sec</span>
            </div></div>
            <input id="crossfade-slider" type="range" min={1} max={MAX_CROSSFADE_SECONDS} step={0.5} value={valid ? value : 5} onChange={event => setSeconds(event.target.value)} />
            <div className="transition-range-labels"><span>1 sec</span><span>10 sec</span></div>
            {!valid && <small role="alert">Enter a duration between 1 and 10 seconds.</small>}
        </div>}
        <div className="transition-settings-footer">
            <span>{changed ? "Changes take effect at the next transition." : `${modes.find(option => option.mode === mode)?.label} is active.`}</span>
            <button className="album-primary-button" type="button" disabled={!changed || !valid || saving} onClick={() => void save()}>{saving ? "Applying…" : "Apply transition"}</button>
        </div>
    </fieldset>;
}
