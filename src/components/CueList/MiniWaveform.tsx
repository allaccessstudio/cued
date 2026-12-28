// Waveform thumbnail for an Audio Cue's row (the "Waveform" column). Peaks
// come from the decoded file (`get_waveform_peaks`), fetched once per file
// and cached; while the cue plays, the part already heard is drawn brighter.

import { memo, useEffect, useRef, useState } from "react";
import { getWaveformPeaks } from "../../lib/commands";
import { useTimingStore } from "../../stores/timingStore";

/** Bars across the thumbnail. */
const BINS = 56;

// file key → peaks (0–1). Module-level so rows re-mounting while scrolling,
// or the same file on several cues, don't scan it again: the peaks are of
// the whole decoded file, which every cue playing that file shares.
const cache = new Map<string, number[]>();
const inflight = new Map<string, Promise<number[] | null>>();

function keyOf(filePath: string, durationMs: number | null) {
  return `${filePath}|${durationMs ?? ""}`;
}

/** Peaks for a cue, or null while its file is still decoding (or failed). */
export function loadPeaks(cueId: string, filePath: string, durationMs: number | null): Promise<number[] | null> {
  const key = keyOf(filePath, durationMs);
  const hit = cache.get(key);
  if (hit) return Promise.resolve(hit);
  const pending = inflight.get(key);
  if (pending) return pending;
  const p = getWaveformPeaks(cueId, BINS)
    .then((w) => {
      const max = Math.max(...w.peaks, 1e-6);
      // Normalise so quiet files still show their shape; keep a floor so
      // silence reads as a flat line rather than nothing.
      const peaks = w.peaks.map((v) => Math.max(0.04, v / max));
      cache.set(key, peaks);
      return peaks;
    })
    .catch(() => null)
    .finally(() => inflight.delete(key));
  inflight.set(key, p);
  return p;
}

interface Props {
  cueId: string;
  filePath: string;
  /** Changes when the file is re-decoded (new file, trim reload). */
  durationMs: number | null;
  isLoading: boolean;
  isRunning: boolean;
  color: string;
}

function MiniWaveformImpl({ cueId, filePath, durationMs, isLoading, isRunning, color }: Props) {
  const key = keyOf(filePath, durationMs);
  const [peaks, setPeaks] = useState<number[] | null>(() => cache.get(key) ?? null);
  // Fetch only once the row is on screen: a long cue list would otherwise
  // ask for every file's peaks at once when the workspace opens.
  const box = useRef<HTMLDivElement>(null);
  const [seen, setSeen] = useState(() => typeof IntersectionObserver === "undefined");
  useEffect(() => {
    if (seen || !box.current) return;
    const io = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        setSeen(true);
        io.disconnect();
      }
    }, { rootMargin: "200px" });
    io.observe(box.current);
    return () => io.disconnect();
  }, [seen]);

  useEffect(() => {
    if (isLoading || !seen) return;
    const cached = cache.get(key);
    if (cached) { setPeaks(cached); return; }
    let live = true;
    void loadPeaks(cueId, filePath, durationMs).then((p) => { if (live) setPeaks(p); });
    return () => { live = false; };
  }, [key, cueId, filePath, durationMs, isLoading, seen]);

  // Fraction already played (only subscribes while running).
  const played = useTimingStore((s) => {
    if (!isRunning) return 0;
    const t = s.timings[cueId];
    const total = t ? t.action_elapsed_ms + (t.remaining_ms ?? 0) : 0;
    return t && total > 0 ? Math.min(1, t.action_elapsed_ms / total) : 0;
  });

  if (!peaks) {
    return (
      <div ref={box} className="cued-mini-wave-empty" aria-hidden>
        {isLoading ? "…" : ""}
      </div>
    );
  }
  const w = 100 / peaks.length;
  const playedBars = Math.round(played * peaks.length);
  return (
    <svg
      className="cued-mini-wave"
      viewBox="0 0 100 20"
      preserveAspectRatio="none"
      role="img"
      aria-label="Waveform"
    >
      {peaks.map((p, i) => {
        const h = p * 18;
        return (
          <rect
            key={i}
            x={i * w + w * 0.15}
            y={10 - h / 2}
            width={w * 0.7}
            height={h}
            rx={0.4}
            fill={color}
            opacity={i < playedBars ? 1 : isRunning ? 0.4 : 0.7}
          />
        );
      })}
    </svg>
  );
}

export const MiniWaveform = memo(MiniWaveformImpl);
