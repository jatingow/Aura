import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Track, TrackMetadataEdit } from "../types";
import { ipc, formatIpcError } from "../services/ipc";
import { getAlbumArtCached } from "../utils";
import Artwork from "./Artwork";

const textFields = [
    ["title", "Track title"], ["artist", "Artist"], ["album", "Album"],
    ["album_artist", "Album artist"], ["genre", "Genre"]
] as const;
const numberFields = [["track_number", "Track number"], ["disc_number", "Disc number"]] as const;

function initialValues(track: Track) {
    return {
        title: track.title, artist: track.artist === "Unknown Artist" ? "" : track.artist,
        album: track.album === "Unknown Album" ? "" : track.album,
        album_artist: track.album_artist ?? "", genre: track.genre ?? "",
        track_number: track.track_number ? String(track.track_number) : "",
        disc_number: track.disc_number ? String(track.disc_number) : ""
    };
}

export default function TrackMetadataEditor({ track, onClose, onSaved }: {
    track: Track; onClose: () => void; onSaved: (track: Track) => void;
}) {
    const original = initialValues(track);
    const [form, setForm] = useState(() => initialValues(track));
    const [existingCover, setExistingCover] = useState<string | null>(null);
    const [newCover, setNewCover] = useState<{ data: string; name: string } | null>(null);
    const [reading, setReading] = useState(false);
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState("");
    const titleRef = useRef<HTMLInputElement>(null);
    const fileRef = useRef<HTMLInputElement>(null);
    const dialogRef = useRef<HTMLDivElement>(null);
    const activeRef = useRef(true);
    const dirty = !!newCover || Object.keys(form).some(key => form[key as keyof typeof form] !== original[key as keyof typeof form]);

    useEffect(() => {
        activeRef.current = true;
        titleRef.current?.focus();
        void getAlbumArtCached(track.path, track.id, "full").then(art => {
            if (activeRef.current) setExistingCover(art);
        });
        return () => { activeRef.current = false; };
    }, [track.path, track.id]);
    useEffect(() => {
        const onKey = (event: KeyboardEvent) => {
            if (event.key === "Escape") {
                event.stopPropagation();
                if (!saving && !reading) onClose();
            }
            if (event.key === "Tab" && dialogRef.current) {
                const controls = Array.from(dialogRef.current.querySelectorAll<HTMLElement>("input:not([disabled]):not([type=hidden]), button:not([disabled])")).filter(el => el.offsetParent !== null);
                const first = controls[0], last = controls[controls.length - 1];
                if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
                else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
            }
        };
        window.addEventListener("keydown", onKey, true);
        return () => window.removeEventListener("keydown", onKey, true);
    }, [onClose, saving, reading]);

    const chooseCover = async (file: File | undefined) => {
        if (!file) return;
        setError("");
        if (!["image/png", "image/jpeg"].includes(file.type) || file.size > 10 * 1024 * 1024) {
            setError("Choose a PNG or JPEG image no larger than 10 MB.");
            return;
        }
        setReading(true);
        try {
            const data = await new Promise<string>((resolve, reject) => {
                const reader = new FileReader();
                reader.onload = () => typeof reader.result === "string" ? resolve(reader.result) : reject(new Error("Could not read image."));
                reader.onerror = () => reject(new Error("Could not read image."));
                reader.readAsDataURL(file);
            });
            if (activeRef.current) setNewCover({ data, name: file.name });
        } catch (err) {
            if (activeRef.current) setError(formatIpcError(err));
        } finally {
            if (activeRef.current) setReading(false);
        }
    };

    const submit = async (event: React.FormEvent) => {
        event.preventDefault();
        if (!dirty || saving || reading) return;
        if (!track.id || track.file_size == null || track.modified_at == null) {
            setError("Rescan this track before editing its metadata.");
            return;
        }
        const edit: TrackMetadataEdit = {};
        for (const [key] of textFields) {
            if (form[key] !== original[key]) edit[key] = form[key].trim();
        }
        for (const [key] of numberFields) {
            if (form[key] !== original[key]) edit[key] = form[key] === "" ? 0 : Number(form[key]);
        }
        if (newCover) edit.cover_base64 = newCover.data.split(",", 2)[1];
        setSaving(true);
        setError("");
        try {
            const updated = await ipc.updateTrackMetadata(track.id, track.file_size, track.modified_at, edit);
            onSaved(updated);
        } catch (err) {
            setError(formatIpcError(err));
        } finally {
            if (activeRef.current) setSaving(false);
        }
    };

    return createPortal(
        <div className="metadata-backdrop" onMouseDown={event => { if (event.target === event.currentTarget && !saving && !reading) onClose(); }}>
            <div ref={dialogRef} role="dialog" aria-modal="true" aria-labelledby="metadata-title" className="metadata-dialog">
                <header className="metadata-header">
                    <div><h2 id="metadata-title">Edit track metadata</h2><p title={track.path}>{track.path.split(/[\\/]/).pop()}</p></div>
                    <button type="button" className="album-icon-button" title="Close" aria-label="Close editor" onClick={onClose} disabled={saving || reading}>×</button>
                </header>
                <form onSubmit={submit}>
                    <div className="metadata-body">
                        <div className="metadata-cover-editor">
                            <div className="album-cover-frame">
                                <Artwork src={newCover?.data ?? existingCover} width="100%" height="100%" borderRadius={12} iconSize={42} alt="Track cover" />
                            </div>
                            <input ref={fileRef} hidden type="file" accept="image/jpeg,image/png" disabled={saving || reading} onChange={event => { void chooseCover(event.target.files?.[0]); event.target.value = ""; }} />
                            <button type="button" className="album-secondary-button" disabled={saving || reading} onClick={() => fileRef.current?.click()}>{reading ? "Reading image…" : "Change cover"}</button>
                            <small>{newCover?.name ?? "JPEG or PNG · up to 10 MB"}</small>
                            {newCover && <button type="button" className="album-text-button" onClick={() => setNewCover(null)} disabled={saving}>Keep original cover</button>}
                        </div>
                        <div className="metadata-fields">
                            {textFields.map(([key, label]) => <label key={key}>
                                {label}
                                <input ref={key === "title" ? titleRef : undefined} value={form[key]} required={key === "title"} maxLength={4096} disabled={saving} onChange={event => setForm(prev => ({ ...prev, [key]: event.target.value }))} />
                            </label>)}
                            <div className="metadata-number-fields">
                                {numberFields.map(([key, label]) => <label key={key}>
                                    {label}
                                    <input type="number" min={1} max={9999} step={1} placeholder="Not set" value={form[key]} disabled={saving} onChange={event => setForm(prev => ({ ...prev, [key]: event.target.value }))} />
                                </label>)}
                            </div>
                        </div>
                    </div>
                    {error && <p className="metadata-error" role="alert">{error}</p>}
                    <footer className="metadata-footer">
                        <p>Changes are saved to this audio file’s tags.</p>
                        <button type="button" className="album-secondary-button" onClick={onClose} disabled={saving || reading}>Cancel</button>
                        <button type="submit" className="album-primary-button" disabled={!dirty || saving || reading}>{saving ? "Saving…" : "Save changes"}</button>
                    </footer>
                </form>
            </div>
        </div>, document.body
    );
}
