import { useEffect, useRef, useState } from "react";
import type { Track } from "../../types";
import { getAlbumArtCached, getAlbumArtSynchronous } from "../../utils";
import Artwork from "../Artwork";

/** Load just covers near the viewport, rather than reading every audio file in the library. */
export default function TrackCover({ track, alt, eager = false, iconSize = 40, revision = 0, onArtworkChange }: {
    track: Track; alt: string; eager?: boolean; iconSize?: number; revision?: number; onArtworkChange?: (art: string | null) => void;
}) {
    const ref = useRef<HTMLDivElement>(null);
    const [visible, setVisible] = useState(eager);
    const [art, setArt] = useState<string | null>(() => getAlbumArtSynchronous(track.path, track.id, eager ? "full" : "thumb") ?? null);
    useEffect(() => {
        if (eager || visible) return;
        if (!ref.current || typeof IntersectionObserver === "undefined") {
            setVisible(true);
            return;
        }
        const observer = new IntersectionObserver(entries => {
            if (entries.some(entry => entry.isIntersecting)) {
                setVisible(true);
                observer.disconnect();
            }
        }, { rootMargin: "180px" });
        observer.observe(ref.current);
        return () => observer.disconnect();
    }, [eager, visible]);
    useEffect(() => {
        if (!visible && !eager) return;
        let active = true;
        const variant = eager ? "full" : "thumb";
        const cached = getAlbumArtSynchronous(track.path, track.id, variant);
        setArt(cached ?? null);
        if (cached === undefined) void getAlbumArtCached(track.path, track.id, variant).then(value => {
            if (active) setArt(value);
        });
        return () => { active = false; };
    }, [track.path, track.id, track.modified_at, track.file_size, revision, eager, visible]);
    useEffect(() => {
        onArtworkChange?.(art);
    }, [onArtworkChange, art]);
    return <div ref={ref} className="album-cover-frame">
        <Artwork src={art} alt={alt} width="100%" height="100%" borderRadius="inherit" iconSize={iconSize} />
    </div>;
}
