import { themePalettes, type AccentColor, type AccentMode, type BaseTheme } from "../types";

export type ArtworkColor = [number, number, number];

// Group colored pixels by hue instead of averaging a multicolored cover to gray.
export function pickArtworkColor(pixels: ArrayLike<number>): ArtworkColor | null {
    const bins = Array.from({ length: 12 }, () => ({ weight: 0, r: 0, g: 0, b: 0 }));
    for (let i = 0; i + 3 < pixels.length; i += 4) {
        const [r, g, b, alpha] = [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]];
        if (alpha < 128) continue;
        const max = Math.max(r, g, b), min = Math.min(r, g, b), delta = max - min;
        if (max < 22 || delta < 15) continue;
        const saturation = delta / Math.max(1, max);
        const hue = ((max === r ? (g - b) / delta : max === g ? (b - r) / delta + 2 : (r - g) / delta + 4) * 60 + 360) % 360;
        const bin = bins[Math.round(hue / 30) % bins.length];
        // Favor distinctive chromatic regions, but avoid single bright pixels dominating.
        const weight = saturation * saturation * (0.25 + max / 255);
        bin.weight += weight;
        bin.r += r * weight;
        bin.g += g * weight;
        bin.b += b * weight;
    }
    const winner = bins.reduce((a, b) => a.weight >= b.weight ? a : b);
    if (winner.weight < 0.1) return null;
    return [winner.r, winner.g, winner.b].map(channel => Math.round(channel / winner.weight)) as ArtworkColor;
}

const rgb = (channels: ArtworkColor) => `rgb(${channels.join(", ")})`;
const blend = (base: ArtworkColor, color: ArtworkColor, amount: number): ArtworkColor =>
    base.map((value, i) => Math.round(value * (1 - amount) + color[i] * amount)) as ArtworkColor;
function mix(base: ArtworkColor, color: ArtworkColor, amount: number): string {
    return rgb(blend(base, color, amount));
}

/** Dark surfaces stay dark for readable type, even with extremely bright artwork. */
export function artworkDarkPalette(color: ArtworkColor | null): typeof themePalettes.dark {
    if (!color) return themePalettes.dark;
    const background = mix([14, 15, 18], color, 0.16);
    return {
        ...themePalettes.dark,
        background,
        surface: mix([24, 25, 29], color, 0.14),
        surfaceSolid: mix([25, 26, 30], color, 0.12),
        sidebar: background,
        cardBg: mix([26, 27, 31], color, 0.10),
        sliderTrack: mix([48, 49, 54], color, 0.12),
        scrollbar: mix([49, 49, 53], color, 0.12),
        scrollbarHover: mix([75, 76, 81], color, 0.15),
        nowPlayingBg: mix([28, 29, 33], color, 0.18),
        surfaceHover: `rgba(${blend(color, [255, 255, 255], 0.38).join(", ")}, 0.10)`,
        heroGradient: `linear-gradient(135deg, ${mix([24, 25, 29], color, 0.29)}, ${mix([14, 15, 18], color, 0.12)})`
    };
}

function artworkLightPalette(color: ArtworkColor | null): typeof themePalettes.light {
    if (!color) return themePalettes.light;
    const background = mix([249, 249, 250], color, 0.075);
    return {
        ...themePalettes.light,
        background,
        surface: mix([255, 255, 255], color, 0.035),
        surfaceSolid: mix([255, 255, 255], color, 0.045),
        surfaceHover: `rgba(${color.join(", ")}, 0.09)`,
        sidebar: background,
        cardBg: mix([255, 255, 255], color, 0.025),
        sliderTrack: mix([221, 223, 229], color, 0.12),
        scrollbar: mix([205, 209, 219], color, 0.13),
        scrollbarHover: mix([173, 178, 190], color, 0.17),
        nowPlayingBg: mix([252, 252, 253], color, 0.10),
        heroGradient: `linear-gradient(135deg, ${mix([255, 255, 255], color, 0.09)}, ${mix([249, 249, 250], color, 0.16)})`
    };
}

const WHITE: ArtworkColor = [255, 255, 255];
const BLACK: ArtworkColor = [0, 0, 0];
const NEUTRAL_SEED: ArtworkColor = [140, 151, 179];

function luminance(color: ArtworkColor): number {
    const channels = color.map(byte => {
        const value = byte / 255;
        return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    });
    return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}

export function contrastRatio(a: ArtworkColor, b: ArtworkColor): number {
    const [la, lb] = [luminance(a), luminance(b)];
    return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

function hexColor(value: string): ArtworkColor | null {
    if (!/^#[\da-f]{6}$/i.test(value)) return null;
    return [1, 3, 5].map(index => parseInt(value.slice(index, index + 2), 16)) as ArtworkColor;
}

/** Tonal accents from the artwork or a preset, adjusted for readable controls and text. */
export function tonalAccent(seed: ArtworkColor, base: BaseTheme) {
    const light = base === "light";
    const toward = light ? BLACK : WHITE;
    // Conservative bounds cover tinted cards, dock and selected-row backgrounds.
    const against: ArtworkColor = light ? [220, 220, 220] : [76, 76, 76];
    const onPrimary: ArtworkColor = light ? WHITE : [12, 15, 20];
    let tone = blend(seed, toward, light ? 0.18 : 0.32);
    for (let i = 0; i < 100 && (contrastRatio(tone, against) < 4.5 || contrastRatio(tone, onPrimary) < 4.5); i++) {
        tone = blend(tone, toward, 0.06);
    }
    return {
        primary: rgb(tone),
        hover: mix(tone, toward, 0.10),
        soft: `rgba(${tone.join(", ")}, ${light ? 0.13 : 0.16})`,
        onPrimary: rgb(onPrimary)
    };
}

export function resolveArtworkTheme(base: BaseTheme, mode: AccentMode, preset: AccentColor, artwork: ArtworkColor | null) {
    const seed = mode === "fixed" ? hexColor(preset.primary) : artwork;
    const surface = base === "dark" ? artworkDarkPalette(seed) : base === "light" ? artworkLightPalette(seed) : themePalettes.amoled;
    const toneSeed = seed ?? NEUTRAL_SEED;
    return {
        surface,
        accent: tonalAccent(toneSeed, base),
        immersiveAccent: tonalAccent(toneSeed, "dark"),
        wash: seed && base !== "amoled" ? `rgba(${seed.join(", ")}, ${base === "light" ? 0.08 : 0.12})` : "transparent"
    };
}
