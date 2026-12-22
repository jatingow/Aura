import type { DspConfig } from "../types";

export const MAX_CROSSFADE_SECONDS = 10;
export type TransitionMode = "standard" | "gapless" | "crossfade";

export function transitionMode(config: Pick<DspConfig, "gapless_enabled" | "crossfade_secs">): TransitionMode {
    return config.crossfade_secs > 0 ? "crossfade" : config.gapless_enabled ? "gapless" : "standard";
}

export function transitionConfig(mode: TransitionMode, seconds: number): Pick<DspConfig, "gapless_enabled" | "crossfade_secs"> {
    return {
        gapless_enabled: mode === "gapless",
        crossfade_secs: mode === "crossfade" ? Math.max(1, Math.min(MAX_CROSSFADE_SECONDS, Number.isFinite(seconds) ? seconds : 5)) : 0
    };
}
