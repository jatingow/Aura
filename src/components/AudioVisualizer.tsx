import { useEffect, useRef, useState } from "react";
import { Track, VisualizationFrame, VisualizerMode } from "../types";
import { ipc } from "../services/ipc";

interface AudioVisualizerProps {
    mode: VisualizerMode;
    isPlaying: boolean;
    currentTrack: Track | null;
    progress: number;
    duration: number;
    onSeek?: (position: number) => void;
    height?: number;
}

export default function AudioVisualizer({
    mode,
    isPlaying,
    currentTrack,
    progress,
    duration,
    onSeek,
    height = 140
}: AudioVisualizerProps) {
    const canvasRef = useRef<HTMLCanvasElement | null>(null);
    const frameRef = useRef<VisualizationFrame | null>(null);
    const [waveformBins, setWaveformBins] = useState<number[] | null>(null);
    const [waveformLoading, setWaveformLoading] = useState(false);

    const reducedMotion =
        typeof window !== "undefined" &&
        window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

    // Fetch waveform when in waveform mode and track changes
    useEffect(() => {
        if (mode !== "waveform" || !currentTrack?.path) {
            return;
        }
        let cancelled = false;
        setWaveformLoading(true);
        void ipc
            .getTrackWaveform(currentTrack.id ?? null, currentTrack.path, 160)
            .then((bins) => {
                if (!cancelled) {
                    setWaveformBins(bins);
                }
            })
            .catch(() => {
                if (!cancelled) {
                    setWaveformBins(null);
                }
            })
            .finally(() => {
                if (!cancelled) {
                    setWaveformLoading(false);
                }
            });
        return () => {
            cancelled = true;
        };
    }, [mode, currentTrack?.id, currentTrack?.path]);

    // Toggle backend sample tapping only when a real-time mode is visible and playing
    useEffect(() => {
        const needsRealtime =
            isPlaying && (mode === "spectrum" || mode === "circular" || mode === "meters");
        void ipc.setVisualizerActive(needsRealtime).catch(() => {});
        if (!needsRealtime) {
            frameRef.current = null;
            return;
        }

        let stopped = false;
        let inFlight = false;
        const pollIntervalMs = reducedMotion ? 120 : 34; // ~29 fps max

        const timer = window.setInterval(() => {
            if (stopped || inFlight) return;
            inFlight = true;
            void ipc
                .getVisualizationFrame()
                .then((frame) => {
                    if (!stopped) {
                        frameRef.current = frame;
                    }
                })
                .catch(() => {})
                .finally(() => {
                    inFlight = false;
                });
        }, pollIntervalMs);

        return () => {
            stopped = true;
            clearInterval(timer);
            void ipc.setVisualizerActive(false).catch(() => {});
        };
    }, [mode, isPlaying, reducedMotion]);

    // Canvas draw loop (no React rerenders per frame)
    useEffect(() => {
        if (mode === "off") return;
        const canvas = canvasRef.current;
        if (!canvas) return;
        const ctx = canvas.getContext("2d");
        if (!ctx) return;

        let rafId = 0;

        const draw = () => {
            const dpr = window.devicePixelRatio || 1;
            const rect = canvas.getBoundingClientRect();
            const w = Math.max(1, Math.floor(rect.width));
            const h = Math.max(1, Math.floor(rect.height));
            if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
                canvas.width = w * dpr;
                canvas.height = h * dpr;
            }
            ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
            ctx.clearRect(0, 0, w, h);

            const accent =
                getComputedStyle(document.documentElement)
                    .getPropertyValue("--accent-primary")
                    .trim() || "#00e5cc";

            if (mode === "waveform") {
                const bins = waveformBins ?? [];
                if (bins.length > 0) {
                    const barW = w / bins.length;
                    const playFrac = duration > 0 ? Math.max(0, Math.min(1, progress / duration)) : 0;
                    const splitX = playFrac * w;

                    for (let i = 0; i < bins.length; i++) {
                        const x = i * barW;
                        const barH = Math.max(4, bins[i] * (h - 14));
                        const y = (h - barH) / 2;
                        ctx.fillStyle = x <= splitX ? accent : "rgba(255,255,255,0.22)";
                        ctx.fillRect(x + 0.5, y, Math.max(1.5, barW - 1.5), barH);
                    }
                } else {
                    ctx.fillStyle = "rgba(255,255,255,0.35)";
                    ctx.font = "12px system-ui, sans-serif";
                    ctx.fillText(
                        waveformLoading ? "Analyzing waveform..." : "Waveform unavailable",
                        12,
                        h / 2 + 4
                    );
                }
            } else if (mode === "spectrum") {
                const bands = frameRef.current?.spectrum ?? new Array(32).fill(0);
                const count = bands.length;
                const gap = 4;
                const barW = Math.max(2, (w - gap * (count - 1)) / count);
                for (let i = 0; i < count; i++) {
                    const val = Math.max(0.02, Math.min(1, bands[i] || 0));
                    const barH = val * (h - 12);
                    const x = i * (barW + gap);
                    const y = h - barH;
                    ctx.fillStyle = accent;
                    ctx.globalAlpha = 0.35 + val * 0.65;
                    ctx.beginPath();
                    ctx.roundRect(x, y, barW, barH, 3);
                    ctx.fill();
                }
                ctx.globalAlpha = 1;
            } else if (mode === "circular") {
                const bands = frameRef.current?.spectrum ?? new Array(32).fill(0);
                const cx = w / 2;
                const cy = h / 2;
                const baseR = Math.min(w, h) * 0.25;
                const maxBar = Math.min(w, h) * 0.22;
                const count = bands.length;
                ctx.strokeStyle = accent;
                ctx.lineWidth = 3;
                for (let i = 0; i < count; i++) {
                    const angle = (i / count) * Math.PI * 2 - Math.PI / 2;
                    const val = Math.max(0.05, Math.min(1, bands[i] || 0));
                    const r0 = baseR;
                    const r1 = baseR + val * maxBar;
                    ctx.globalAlpha = 0.4 + val * 0.6;
                    ctx.beginPath();
                    ctx.moveTo(cx + Math.cos(angle) * r0, cy + Math.sin(angle) * r0);
                    ctx.lineTo(cx + Math.cos(angle) * r1, cy + Math.sin(angle) * r1);
                    ctx.stroke();
                }
                ctx.globalAlpha = 1;
            } else if (mode === "meters") {
                const f = frameRef.current;
                const lRms = f?.left_rms ?? 0;
                const rRms = f?.right_rms ?? 0;
                const lPeak = f?.left_peak ?? 0;
                const rPeak = f?.right_peak ?? 0;
                const clipping = f?.clipping ?? false;

                const drawMeter = (label: string, rms: number, peak: number, y: number) => {
                    ctx.fillStyle = "rgba(255,255,255,0.65)";
                    ctx.font = "600 11px system-ui, sans-serif";
                    ctx.fillText(label, 8, y + 13);

                    const barX = 32;
                    const barW = w - 48;
                    ctx.fillStyle = "rgba(255,255,255,0.12)";
                    ctx.fillRect(barX, y, barW, 16);

                    ctx.fillStyle = clipping ? "#ef4444" : accent;
                    ctx.fillRect(barX, y, Math.min(1, rms * 1.4) * barW, 16);

                    // Peak hold marker
                    const peakX = barX + Math.min(1, peak) * barW;
                    ctx.fillStyle = peak >= 0.99 ? "#ef4444" : "#ffffff";
                    ctx.fillRect(Math.max(barX, peakX - 2), y, 2, 16);
                };

                const midY = h / 2;
                drawMeter("L", lRms, lPeak, midY - 24);
                drawMeter("R", rRms, rPeak, midY + 8);
                if (clipping) {
                    ctx.fillStyle = "#ef4444";
                    ctx.font = "700 10px system-ui, sans-serif";
                    ctx.fillText("DIGITAL CLIP", w - 82, 14);
                }
            }

            if (mode !== "waveform" && isPlaying) {
                rafId = requestAnimationFrame(draw);
            }
        };

        draw();
        return () => {
            if (rafId) cancelAnimationFrame(rafId);
        };
    }, [mode, isPlaying, waveformBins, waveformLoading, progress, duration]);

    if (mode === "off") return null;

    const handleCanvasClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
        if (mode !== "waveform" || !onSeek || duration <= 0) return;
        const rect = e.currentTarget.getBoundingClientRect();
        const frac = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
        onSeek(frac * duration);
    };

    return (
        <div
            style={{
                width: "100%",
                height: `${height}px`,
                borderRadius: "14px",
                background: "rgba(0,0,0,0.22)",
                border: "1px solid rgba(255,255,255,0.08)",
                overflow: "hidden",
                position: "relative"
            }}
        >
            <canvas
                ref={canvasRef}
                onClick={handleCanvasClick}
                style={{
                    width: "100%",
                    height: "100%",
                    display: "block",
                    cursor: mode === "waveform" && duration > 0 ? "pointer" : "default"
                }}
            />
        </div>
    );
}
