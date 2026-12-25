// Panel showing all currently running or paused cues, always visible while active.

import { CueTypeIcon } from "../icons/CueTypeIcon";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useTimingStore } from "../../stores/timingStore";
import type { CueSummary } from "../../lib/types";
import { stopCue } from "../../lib/commands";
import { cueTimeline, formatClock, timelinePosition } from "../../lib/timeline";
import { ActiveCueProgress } from "./ActiveCueProgress";


const COLOR_SWATCHES: Record<string, string> = {
  none: "transparent", red: "#ef4444", orange: "#f97316", yellow: "#eab308",
  green: "#22c55e", cyan: "#06b6d4", blue: "#3b82f6",
  purple: "#a855f7", pink: "#ec4899", white: "#f1f5f9", black: "#334155",
};

function flattenActive(cues: CueSummary[]): CueSummary[] {
  const result: CueSummary[] = [];
  for (const cue of cues) {
    if (cue.state === "running" || cue.state === "paused") result.push(cue);
    if (cue.children?.length) result.push(...flattenActive(cue.children));
  }
  return result;
}

function ActiveCueRow({ cue }: { cue: CueSummary }) {
  const timing = useTimingStore((s) => s.timings[cue.id]);
  const isPaused = cue.state === "paused";
  const colorAccent = COLOR_SWATCHES[cue.color] ?? "transparent";

  const timeline = cueTimeline(cue);
  const elapsed = timing?.action_elapsed_ms ?? 0;
  const remaining = timing?.remaining_ms ?? (cue.duration_ms != null ? Math.max(0, cue.duration_ms - elapsed) : null);

  return (
    <div
      style={{
        position: "relative",
        display: "flex",
        alignItems: "center",
        height: 26,
        gap: 6,
        padding: "0 8px 0 12px",
        borderBottom: "1px solid var(--wc-border)",
        background: isPaused ? "var(--wc-bg-paused)" : "var(--wc-bg-running)",
        fontSize: 12,
        flexShrink: 0,
      }}
    >
      {colorAccent !== "transparent" && (
        <div style={{
          position: "absolute", left: 0, top: 0, bottom: 0, width: 4,
          background: colorAccent, pointerEvents: "none",
        }} />
      )}
      {timeline !== null && (
        <ActiveCueProgress
          cueId={cue.id}
          timeline={timeline}
          positionMs={timelinePosition(timeline, elapsed)}
          seekable={cue.seekable}
          color={isPaused ? "#fb923c" : "#22c55e"}
        />
      )}

      <span style={{ flexShrink: 0, fontSize: 11 }}>
        <CueTypeIcon type={cue.cue_type} size={14} />
      </span>

      {cue.number && (
        <span style={{ flexShrink: 0, color: "var(--wc-text-secondary)", fontFamily: "monospace", fontSize: 11, minWidth: 28, textAlign: "right" }}>
          {cue.number}
        </span>
      )}

      <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", color: "var(--wc-text)" }}>
        {cue.name || "(untitled)"}
      </span>

      {cue.output_patch_name && (
        <span style={{
          flexShrink: 0, fontSize: 10, fontWeight: 700,
          color: isPaused ? "#fb923c" : "#4ade80",
          letterSpacing: "0.04em",
          maxWidth: 120, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap",
        }}>
          OUTPUT: {cue.output_patch_name}
        </span>
      )}

      <span style={{
        flexShrink: 0, fontSize: 10, fontWeight: 700,
        color: isPaused ? "#fb923c" : "#4ade80",
        letterSpacing: "0.04em",
      }}>
        {isPaused ? "PAUSED" : "RUNNING"}
      </span>

      <span style={{ flexShrink: 0, fontFamily: "monospace", fontSize: 11, color: "var(--wc-text-secondary)", minWidth: 36, textAlign: "right" }}>
        {remaining !== null
          ? formatClock(remaining)
          : elapsed > 0
          ? `+${formatClock(elapsed)}`
          : ""}
      </span>

      <button
        onClick={() => stopCue(cue.id).catch(console.error)}
        title="Stop"
        style={{
          flexShrink: 0, position: "relative", zIndex: 3,
          display: "flex", alignItems: "center", justifyContent: "center",
          width: 18, height: 18,
          background: "rgba(239,68,68,0.15)",
          border: "1px solid rgba(239,68,68,0.4)",
          borderRadius: 3,
          cursor: "pointer", padding: 0,
        }}
      >
        <div style={{ width: 6, height: 6, background: "#ef4444", borderRadius: 1 }} />
      </button>
    </div>
  );
}

/** Accent per cue type for the card edge (the cue's own colour wins). */
const TYPE_ACCENT: Record<string, string> = {
  audio: "#3b82f6", mic: "#3b82f6", video: "#a855f7", camera: "#a855f7", image: "#a855f7",
  text: "#a855f7", light: "#eab308", fade: "#f97316", group: "#14b8a6",
};

/** One running / paused cue as a card: name, time left, progress. Sidebar layout. */
export function ActiveCueCard({ cue }: { cue: CueSummary }) {
  const timing = useTimingStore((s) => s.timings[cue.id]);
  const isPaused = cue.state === "paused";
  const own = COLOR_SWATCHES[cue.color];
  const edge = own && own !== "transparent" ? own : TYPE_ACCENT[cue.cue_type] ?? "var(--wc-accent)";
  const timeline = cueTimeline(cue);
  const elapsed = timing?.action_elapsed_ms ?? 0;
  const remaining = timing?.remaining_ms ?? (cue.duration_ms != null ? Math.max(0, cue.duration_ms - elapsed) : null);
  return (
    <div className="cued-active-card" data-paused={isPaused || undefined} style={{ borderLeftColor: edge }}>
      <div className="cued-active-card-head">
        <CueTypeIcon type={cue.cue_type} size={13} />
        <span className="name" title={cue.name}>
          {cue.number ? <span className="num">{cue.number}</span> : null}
          {cue.name || "(untitled)"}
        </span>
        <span className="time">
          {isPaused ? "Paused " : ""}
          {remaining !== null ? `−${formatClock(remaining)}` : elapsed > 0 ? `+${formatClock(elapsed)}` : ""}
        </span>
        <button className="stop" onClick={() => stopCue(cue.id).catch(console.error)} title="Stop" aria-label={`Stop ${cue.name || "cue"}`}>
          <span aria-hidden />
        </button>
      </div>
      <div className="cued-active-card-track">
        {timeline !== null && (
          <ActiveCueProgress
            cueId={cue.id}
            timeline={timeline}
            positionMs={timelinePosition(timeline, elapsed)}
            seekable={cue.seekable}
            color={isPaused ? "#fb923c" : "#22c55e"}
          />
        )}
      </div>
    </div>
  );
}

/** Running and paused cues, depth-first. */
export function activeCuesOf(cues: CueSummary[]): CueSummary[] {
  return flattenActive(cues);
}

export function ActiveCuesView() {
  const cues = useWorkspaceStore((s) => s.cues);
  const activeCues = flattenActive(cues);

  if (activeCues.length === 0) return null;

  return (
    <div style={{
      flexShrink: 0,
      maxHeight: 180,
      overflowY: "auto",
      background: "var(--wc-bg-surface)",
      borderBottom: "1px solid var(--wc-border-strong)",
    }}>
      <div style={{
        display: "flex", alignItems: "center", gap: 6,
        padding: "3px 10px",
        borderBottom: "1px solid var(--wc-border)",
        position: "sticky", top: 0, zIndex: 1,
        background: "var(--wc-bg-surface)",
        flexShrink: 0,
      }}>
        <span style={{ fontSize: 10, fontWeight: 700, color: "var(--wc-text-muted)" }}>
          Active
        </span>
        <span style={{
          fontSize: 9, fontWeight: 700,
          background: "#22c55e", color: "#052e16",
          borderRadius: 8, padding: "0 5px", lineHeight: "14px",
        }}>
          {activeCues.length}
        </span>
      </div>
      {activeCues.map((cue) => (
        <ActiveCueRow key={cue.id} cue={cue} />
      ))}
    </div>
  );
}
