// A cue's live output meter (QLab 5.6 shows one in the Levels and Trim tabs):
// left and right, -60…0 dBFS, with peak hold and a clip light. It polls the
// engine only while it is on screen; a cue that isn't playing shows grey.
import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { cueMeters } from "../../lib/commands";
import { dbFraction, SILENT, stepChannel, type MeterChannel } from "../../lib/meter";

const POLL_MS = 50;
const TICKS = [-48, -36, -24, -12, -6, 0];

type Peaks = { peak_l: number; peak_r: number } | undefined;

/** Step a stereo meter every `POLL_MS` with what `read()` returns (undefined:
 *  nothing is playing). `key` restarts it (another cue or patch). */
function useStereoMeter(read: () => Promise<Peaks>, key: string) {
  const [chans, setChans] = useState<[MeterChannel, MeterChannel]>([SILENT, SILENT]);
  const [playing, setPlaying] = useState(false);
  const last = useRef(performance.now());
  const readRef = useRef(read);
  readRef.current = read;
  useEffect(() => {
    let alive = true;
    let timer = 0;
    setChans([SILENT, SILENT]);
    const tick = async () => {
      let m: Peaks;
      if (document.visibilityState === "visible") {
        try { m = await readRef.current(); } catch { m = undefined; }
      }
      if (!alive) return;
      const now = performance.now();
      const dt = now - last.current;
      last.current = now;
      setPlaying(m !== undefined);
      setChans(([l, r]) => [stepChannel(l, m?.peak_l, now, dt), stepChannel(r, m?.peak_r, now, dt)]);
      timer = window.setTimeout(tick, POLL_MS);
    };
    void tick();
    return () => { alive = false; window.clearTimeout(timer); };
  }, [key]);
  return { chans, playing };
}

/** The live level of one cue (polls the engine while on screen). */
export function LiveCueMeter({ cueId, label = "Output" }: { cueId: string; label?: string }) {
  const { chans, playing } = useStereoMeter(async () => (await cueMeters([cueId]))[cueId], cueId);
  return <StereoMeter chans={chans} playing={playing} label={label} idleTitle="Not playing" liveTitle="Live level of this cue (before the main volume)" />;
}

/** The live level of output patch `patchId`, from the engine's
 *  `patch-levels` updates (each carries the patch it belongs to). */
export function PatchMeter({ patchId, name }: { patchId: string; name: string }) {
  const latest = useRef<{ p: Peaks; at: number }>({ p: undefined, at: 0 });
  useEffect(() => {
    const un = listen<{ levels: { patch_id?: string | null; peak_l: number; peak_r: number }[] }>("patch-levels", (e) => {
      const l = e.payload.levels.find((x) => x.patch_id === patchId);
      if (!l) return;
      const prev = latest.current.p;
      latest.current = {
        p: { peak_l: Math.max(l.peak_l, prev?.peak_l ?? 0), peak_r: Math.max(l.peak_r, prev?.peak_r ?? 0) },
        at: performance.now(),
      };
    });
    return () => void un.then((f) => f());
  }, [patchId]);
  const { chans, playing } = useStereoMeter(async () => {
    const { p, at } = latest.current;
    latest.current = { p: undefined, at };
    // Quiet for a moment = nothing playing through this patch.
    return p ?? (performance.now() - at < 400 ? { peak_l: 0, peak_r: 0 } : undefined);
  }, patchId);
  return <StereoMeter chans={chans} playing={playing} label={name} idleTitle="Nothing playing through this patch" liveTitle={`Live level of “${name}” (first two channels)`} />;
}

function StereoMeter({ chans, playing, label, idleTitle, liveTitle }: {
  chans: [MeterChannel, MeterChannel];
  playing: boolean;
  label: string;
  idleTitle: string;
  liveTitle: string;
}) {
  const now = performance.now();
  const clip = chans.some((c) => c.clipUntil > now);
  return (
    <div
      role="meter"
      aria-label={`${label} level`}
      aria-valuemin={-60}
      aria-valuemax={0}
      aria-valuenow={Number.isFinite(Math.max(chans[0].db, chans[1].db)) ? Math.round(Math.max(chans[0].db, chans[1].db)) : -60}
      title={playing ? liveTitle : idleTitle}
      style={{ display: "flex", alignItems: "center", gap: 8, opacity: playing ? 1 : 0.45 }}
    >
      <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 2, position: "relative" }}>
        {chans.map((c, i) => <Bar key={i} c={c} />)}
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {TICKS.map((t) => (
            <span key={t} style={{ position: "absolute", left: `${dbFraction(t) * 100}%`, top: 0, bottom: 0, width: 1, background: "rgba(255,255,255,0.18)" }} />
          ))}
        </div>
      </div>
      <span
        aria-label={clip ? "Clipping" : undefined}
        style={{
          width: 10, height: 10, borderRadius: 2, flex: "none",
          background: clip ? "#ef4444" : "var(--wc-bg-deepest)",
          border: "1px solid var(--wc-border)",
        }}
      />
      <span style={{ fontSize: 10, color: "var(--wc-text-muted)", width: 42, textAlign: "right", fontVariantNumeric: "tabular-nums" }}>
        {playing ? fmt(Math.max(chans[0].holdDb, chans[1].holdDb)) : "—"}
      </span>
    </div>
  );
}

function fmt(db: number): string {
  return Number.isFinite(db) ? `${db.toFixed(1)} dB` : "-inf";
}

function Bar({ c }: { c: MeterChannel }) {
  const fill = dbFraction(c.db) * 100;
  const hold = dbFraction(c.holdDb) * 100;
  return (
    <div style={{ height: 5, borderRadius: 2, background: "var(--wc-bg-deepest)", position: "relative", overflow: "hidden" }}>
      <div
        style={{
          position: "absolute", inset: 0,
          clipPath: `inset(0 ${100 - fill}% 0 0)`,
          background: "linear-gradient(to right, #15803d 0%, #22c55e 60%, #a3e635 75%, #eab308 85%, #f59e0b 92%, #ef4444 97%)",
        }}
      />
      {hold > 0 && <div style={{ position: "absolute", top: 0, bottom: 0, left: `calc(${hold}% - 1px)`, width: 2, background: "#e5e7eb" }} />}
    </div>
  );
}
