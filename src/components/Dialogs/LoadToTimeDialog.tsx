// Load to Time…: park a cue paused at a point in its media, so Resume plays
// from there — for rehearsing from the middle of a song or video.
import { useState } from "react";
import { loadCueToTime } from "../../lib/commands";

/** "83", "1:23", "1:23.5", "0:01:23" → milliseconds; null if not a time. */
export function parseTime(text: string): number | null {
  const t = text.trim();
  if (!/^\d+(:\d{1,2}){0,2}(\.\d+)?$/.test(t)) return null;
  const [main, frac = ""] = t.split(".");
  const parts = main.split(":").map(Number);
  if (parts.slice(1).some((p) => p > 59)) return null;
  const secs = parts.reduce((acc, p) => acc * 60 + p, 0);
  return Math.round((secs + (frac ? Number(`0.${frac}`) : 0)) * 1000);
}

export function formatTime(ms: number): string {
  const s = Math.max(0, ms) / 1000;
  const m = Math.floor(s / 60);
  return `${m}:${(s - m * 60).toFixed(1).padStart(4, "0")}`;
}

export function LoadToTimeDialog({ cueId, cueName, durationMs, onClose, onDone }: {
  cueId: string;
  cueName: string;
  durationMs: number | null;
  onClose: () => void;
  onDone: () => void;
}) {
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const ms = parseTime(text);
  const tooLong = ms !== null && durationMs !== null && ms >= durationMs;
  const ok = ms !== null && !tooLong;

  const load = async () => {
    if (!ok || ms === null) return;
    try {
      await loadCueToTime(cueId, ms);
      onDone();
      onClose();
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div className="cued-dialog-backdrop" onMouseDown={onClose}>
      <div className="cued-dialog" role="dialog" aria-label="Load to time" onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") onClose();
          if (e.key === "Enter") { e.preventDefault(); void load(); }
        }}>
        <h2>Load to time</h2>
        <p>
          <strong>{cueName}</strong> starts paused at this point; press Resume all (or the cue’s resume)
          to play from there.{durationMs !== null ? ` Length ${formatTime(durationMs)}.` : ""}
        </p>
        <div className="cued-dialog-fields">
          <label>Time (seconds, or minutes:seconds)
            <input autoFocus placeholder="1:23.5" value={text} onChange={(e) => setText(e.target.value)} spellCheck={false} />
          </label>
        </div>
        {text && ms === null && <p className="error">Type a time like 83, 1:23 or 1:23.5.</p>}
        {tooLong && <p className="error">That’s past the end of the cue.</p>}
        {error && <p className="error">{error}</p>}
        <div className="cued-dialog-actions">
          <button className="cued-quick" onClick={onClose}>Cancel</button>
          <button className="cued-add-btn" disabled={!ok} onClick={() => void load()}>Load</button>
        </div>
      </div>
    </div>
  );
}
