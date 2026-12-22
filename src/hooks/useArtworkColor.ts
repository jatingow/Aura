import { useEffect, useState } from "react";
import { pickArtworkColor, type ArtworkColor } from "../services/artworkTheme";

export function useArtworkColor(source: string | null): ArtworkColor | null {
    const [result, setResult] = useState<{ source: string; color: ArtworkColor | null } | null>(null);
    useEffect(() => {
        if (!source?.startsWith("data:image/")) return;
        let active = true;
        const image = new Image();
        image.onload = () => {
            if (!active) return;
            try {
                const canvas = document.createElement("canvas");
                canvas.width = canvas.height = 40;
                const ctx = canvas.getContext("2d", { willReadFrequently: true });
                if (!ctx) return;
                ctx.drawImage(image, 0, 0, 40, 40);
                setResult({ source, color: pickArtworkColor(ctx.getImageData(0, 0, 40, 40).data) });
            } catch {
                setResult({ source, color: null });
            }
        };
        image.onerror = () => { if (active) setResult({ source, color: null }); };
        image.src = source;
        return () => { active = false; image.onload = null; image.onerror = null; };
    }, [source]);
    // Never show a palette belonging to a previous album.
    return result?.source === source ? result.color : null;
}
