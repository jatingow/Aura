import { useState, useEffect, useRef } from "react";
import { getAlbumArtCached, getAlbumArtSynchronous } from "../utils";

interface ArtworkProps {
    src?: string | null;
    trackPath?: string;
    trackId?: string;
    alt?: string;
    width?: number | string;
    height?: number | string;
    borderRadius?: number | string;
    className?: string;
    style?: React.CSSProperties;
    iconSize?: number;
    showLabel?: string;
    sublabel?: string;
}

export default function Artwork({
    src,
    trackPath,
    trackId,
    alt = "",
    width = "100%",
    height = "100%",
    borderRadius = "12px",
    className = "",
    style = {},
    iconSize,
    showLabel,
    sublabel
}: ArtworkProps) {
    const [hasError, setHasError] = useState(false);
    const [lazySrc, setLazySrc] = useState<string | null>(() => {
        if (src !== undefined) return src;
        if (trackPath || trackId) {
            return getAlbumArtSynchronous(trackPath || "", trackId, "thumb") ?? null;
        }
        return null;
    });
    const containerRef = useRef<HTMLDivElement>(null);
    const label = showLabel || sublabel;

    useEffect(() => {
        setHasError(false);
        if (src !== undefined) {
            setLazySrc(src);
            return;
        }
        if (!trackPath && !trackId) {
            setLazySrc(null);
            return;
        }
        const syncHit = getAlbumArtSynchronous(trackPath || "", trackId, "thumb");
        if (syncHit !== undefined) {
            setLazySrc(syncHit);
            return;
        }

        const el = containerRef.current;
        if (!el || typeof IntersectionObserver === "undefined") {
            let active = true;
            void getAlbumArtCached(trackPath || "", trackId, "thumb").then((art) => {
                if (active) setLazySrc(art);
            });
            return () => {
                active = false;
            };
        }

        let cancelled = false;
        const observer = new IntersectionObserver(
            (entries) => {
                if (entries.some((e) => e.isIntersecting)) {
                    observer.disconnect();
                    void getAlbumArtCached(trackPath || "", trackId, "thumb").then((art) => {
                        if (!cancelled) setLazySrc(art);
                    });
                }
            },
            { rootMargin: "120px" }
        );
        observer.observe(el);
        return () => {
            cancelled = true;
            observer.disconnect();
        };
    }, [src, trackPath, trackId]);

    const effectiveSrc = src !== undefined ? src : lazySrc;
    const hasValidArt = effectiveSrc && !hasError && effectiveSrc.trim().length > 0;

    const computedIconSize =
        iconSize ||
        (typeof width === "number"
            ? Math.max(16, Math.min(48, Math.round(width * 0.4)))
            : 24);

    return (
        <div
            ref={containerRef}
            className={className}
            style={{
                width,
                height,
                borderRadius,
                overflow: "hidden",
                backgroundColor: "var(--surface-solid)",
                border: "1px solid var(--border)",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                position: "relative",
                flexShrink: 0,
                ...style
            }}
        >
            {hasValidArt ? (
                <img
                    src={effectiveSrc}
                    alt={alt}
                    loading="lazy"
                    onError={() => setHasError(true)}
                    style={{
                        width: "100%",
                        height: "100%",
                        objectFit: "cover",
                        display: "block"
                    }}
                />
            ) : (
                <div
                    style={{
                        width: "100%",
                        height: "100%",
                        display: "flex",
                        flexDirection: "column",
                        alignItems: "center",
                        justifyContent: "center",
                        gap: "6px",
                        color: "var(--text-muted)",
                        userSelect: "none",
                        pointerEvents: "none"
                    }}
                >
                    <svg
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        strokeWidth="1.6"
                        strokeLinecap="round"
                        strokeLinejoin="round"
                        width={computedIconSize}
                        height={computedIconSize}
                        style={{ opacity: 0.55 }}
                    >
                        <path d="M9 18V5l12-2v13"></path>
                        <circle cx="6" cy="18" r="3"></circle>
                        <circle cx="18" cy="16" r="3"></circle>
                    </svg>
                    {label && (
                        <span style={{ fontSize: "0.72rem", opacity: 0.65, fontWeight: "500" }}>
                            {label}
                        </span>
                    )}
                </div>
            )}
        </div>
    );
}
