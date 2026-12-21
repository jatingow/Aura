import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";
import { NativeMediaActionEvent, Track } from "../types";
import { AdvanceReason } from "../playbackController";
import { ipc } from "../services/ipc";

interface UseKeyboardShortcutsOptions {
    togglePause: () => Promise<void>;
    playNext: (reason?: AdvanceReason) => void;
    playPrev: () => void;
    handleSeek: (targetTime: number) => Promise<void>;
    isFullScreenPlayerRef: React.MutableRefObject<boolean>;
    setIsFullScreenPlayer: React.Dispatch<React.SetStateAction<boolean>>;
    progressRef: React.MutableRefObject<number>;
    currentTrackRef: React.MutableRefObject<Track | null>;
}

export function useKeyboardShortcuts({
    togglePause,
    playNext,
    playPrev,
    handleSeek,
    isFullScreenPlayerRef,
    setIsFullScreenPlayer,
    progressRef,
    currentTrackRef
}: UseKeyboardShortcutsOptions) {
    const engineRef = useRef({ togglePause, playNext, playPrev, handleSeek });
    engineRef.current = { togglePause, playNext, playPrev, handleSeek };

    useEffect(() => {
        async function setupShortcuts() {
            try {
                await unregisterAll();
            } catch (err) {
                console.warn("Could not clear previous global shortcuts:", err);
            }

            let nativeActive = false;
            try {
                nativeActive = await ipc.hasNativeMediaControls();
            } catch {
                nativeActive = false;
            }

            // When native MPRIS/SMTC is active, avoid registering hardware MediaPlayPause/Next/Prev
            // as global shortcuts to prevent duplicate actions; register Alt+Shift shortcuts instead.
            if (!nativeActive) {
                try {
                    await register("MediaPlayPause", (event) => {
                        if (event.state === "Pressed") void engineRef.current.togglePause();
                    });
                    await register("MediaNextTrack", (event) => {
                        if (event.state === "Pressed") engineRef.current.playNext("manual");
                    });
                    await register("MediaPreviousTrack", (event) => {
                        if (event.state === "Pressed") engineRef.current.playPrev();
                    });
                    return;
                } catch (e) {
                    console.warn("Media key registration failed, falling back to Alt+Shift shortcuts:", e);
                }
            }

            try {
                await register("Alt+Shift+Space", (event) => {
                    if (event.state === "Pressed") void engineRef.current.togglePause();
                });
                await register("Alt+Shift+Right", (event) => {
                    if (event.state === "Pressed") engineRef.current.playNext("manual");
                });
                await register("Alt+Shift+Left", (event) => {
                    if (event.state === "Pressed") engineRef.current.playPrev();
                });
            } catch (err) {
                console.warn("Global shortcut registration unavailable in this environment:", err);
            }
        }
        void setupShortcuts();
        return () => {
            unregisterAll().catch((err) => {
                console.warn("Global shortcut cleanup failed:", err);
            });
        };
    }, []);

    // Route native MPRIS, Windows SMTC, and System Tray events through the authoritative controller
    useEffect(() => {
        const unlisten = listen<NativeMediaActionEvent>("native-media-action", (event) => {
            const payload = event.payload;
            if (!payload || !payload.action) return;
            switch (payload.action) {
                case "play_pause":
                case "play":
                case "pause":
                    void engineRef.current.togglePause();
                    break;
                case "next":
                    engineRef.current.playNext("manual");
                    break;
                case "prev":
                    engineRef.current.playPrev();
                    break;
                case "seek_to":
                    if (typeof payload.position_secs === "number") {
                        void engineRef.current.handleSeek(payload.position_secs);
                    }
                    break;
                case "seek_by":
                    if (typeof payload.position_secs === "number") {
                        const target = Math.max(0, progressRef.current + payload.position_secs);
                        void engineRef.current.handleSeek(target);
                    }
                    break;
                default:
                    break;
            }
        });
        return () => {
            void unlisten.then((fn) => fn());
        };
    }, [progressRef]);

    useEffect(() => {
        const handleKeyDown = (e: KeyboardEvent) => {
            if (document.querySelector('[aria-modal="true"]')) return;
            const target = e.target as HTMLElement | null;
            const tag = target?.tagName;
            const isInteractive =
                tag === "INPUT" ||
                tag === "TEXTAREA" ||
                tag === "SELECT" ||
                tag === "BUTTON" ||
                Boolean(target?.isContentEditable);

            if (e.key === "F11") {
                if (e.repeat) return;
                e.preventDefault();
                setIsFullScreenPlayer((prev) => !prev);
                void ipc.toggleFullscreen();
                return;
            }

            if (e.key === "Escape" && isFullScreenPlayerRef.current) {
                e.preventDefault();
                setIsFullScreenPlayer(false);
                void ipc.setFullscreen(false);
                return;
            }

            if (isInteractive) return;

            if (e.code === "Space") {
                if (e.repeat) return;
                e.preventDefault();
                void engineRef.current.togglePause();
                return;
            }

            if (isFullScreenPlayerRef.current) {
                if (e.key === "ArrowLeft") {
                    e.preventDefault();
                    void engineRef.current.handleSeek(Math.max(0, progressRef.current - 5));
                } else if (e.key === "ArrowRight") {
                    e.preventDefault();
                    const dur = currentTrackRef.current?.duration || 0;
                    const nextPos =
                        dur > 0
                            ? Math.min(dur, progressRef.current + 5)
                            : progressRef.current + 5;
                    void engineRef.current.handleSeek(nextPos);
                }
            }
        };
        window.addEventListener("keydown", handleKeyDown);
        return () => window.removeEventListener("keydown", handleKeyDown);
    }, [currentTrackRef, isFullScreenPlayerRef, progressRef, setIsFullScreenPlayer]);
}
