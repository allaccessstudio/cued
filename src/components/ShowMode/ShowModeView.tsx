// Read-only "Show Mode" cue list — bubble cards, no editing.

import { useEffect, useRef, useMemo } from "react";
import { useShallow } from "zustand/react/shallow";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useTimingStore } from "../../stores/timingStore";
import { setActiveCueList, setPlayhead } from "../../lib/commands";
import type { CueSummary } from "../../lib/types";

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function msToMmss(ms: number): string {
  const s = Math.floor(ms / 1000);
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

function flattenAll(cues: CueSummary[]): CueSummary[] {
  const out: CueSummary[] = [];
  for (const c of cues) {
    if (c.cue_type === "group") {
      // A group shows as its children — or as itself when it has none, so it
      // is still there to click (and its problem still shows).
      if (c.children?.length) out.push(...flattenAll(c.children));
      else out.push(c);
    } else {
      out.push(c);
    }
  }
  return out;
}

// Returns the set of cue IDs that are effectively "armed" (next to fire).
// Handles sequential groups (armed = active_child_id) and simultaneous
// groups (armed = all children), mirroring CueListView's inner-playhead logic.
function computeArmedIds(cues: CueSummary[], playheadId: string | null): Set<string> {
  const result = new Set<string>();
  if (!playheadId) return result;

  function walk(list: CueSummary[]) {
    for (const cue of list) {
      const atPlayhead = cue.id === playheadId;
      const running    = cue.state === "running";
      if (cue.cue_type === "group") {
        if (cue.group_mode === "sequential" || cue.group_mode === "playlist") {
          // One armed child (the next GO target). Start Random has none.
          if ((atPlayhead || running) && cue.active_child_id) result.add(cue.active_child_id);
        } else if (cue.group_mode === "simultaneous") {
          // Every child fires together — arm them all.
          if (atPlayhead || running) for (const child of cue.children ?? []) result.add(child.id);
        }
        // A group with nothing to arm inside (empty, or Start Random) shows
        // as armed itself — it is what the next GO fires.
        if (atPlayhead && !(cue.children ?? []).some((k) => result.has(k.id))) result.add(cue.id);
        if (cue.children?.length) walk(cue.children);
      } else if (atPlayhead) {
        result.add(cue.id);
      }
    }
  }
  walk(cues);
  return result;
}

// ---------------------------------------------------------------------------
// Card
// ---------------------------------------------------------------------------

interface CardProps {
  cue: CueSummary;
  isArmed: boolean;
  isCompleted: boolean;
  /** Click: stand this cue by (move the Playhead to it), as in QLab. */
  onStandBy: () => void;
}

function ShowCard({ cue, isArmed, isCompleted, onStandBy }: CardProps) {
  const timing    = useTimingStore((s) => s.timings[cue.id]);
  const isRunning = cue.state === "running";
  const isPaused  = cue.state === "paused";

  let statusLabel: string;
  let statusColor: string;
  let borderColor: string;
  let bgTint: string;
  let opacity = 1;

  if (isRunning) {
    const elapsed = timing?.action_elapsed_ms ?? 0;
    statusLabel = `Running ${msToMmss(elapsed)}`;
    statusColor = "#4ade80";
    borderColor = "#22c55e";
    bgTint      = "rgba(34, 197, 94, 0.07)";
  } else if (isPaused) {
    const elapsed = timing?.action_elapsed_ms ?? 0;
    statusLabel = `Paused ${msToMmss(elapsed)}`;
    statusColor = "#fbbf24";
    borderColor = "#f59e0b";
    bgTint      = "rgba(245, 158, 11, 0.06)";
  } else if (cue.is_loading) {
    statusLabel = "Loading…";
    statusColor = "#f59e0b";
    borderColor = "var(--wc-border)";
    bgTint      = "transparent";
  } else if (isArmed) {
    statusLabel = "Armed";
    statusColor = "#22d3ee";
    borderColor = "#06b6d4";
    bgTint      = "rgba(6, 182, 212, 0.06)";
  } else if (cue.is_broken || cue.is_warning) {
    statusLabel = cue.is_broken ? "Can't play" : (cue.warning_message ?? "Warning");
    statusColor = cue.is_broken ? "#f87171" : "#fbbf24";
    borderColor = "var(--wc-border)";
    bgTint      = "transparent";
    opacity     = isCompleted ? 0.6 : 1;
  } else if (isCompleted) {
    statusLabel = "Completed";
    statusColor = "var(--wc-text-faint)";
    borderColor = "transparent";
    bgTint      = "transparent";
    opacity     = 0.45;
  } else {
    statusLabel = "Ready";
    statusColor = "var(--wc-text-muted)";
    borderColor = "var(--wc-border)";
    bgTint      = "transparent";
  }

  const progressPct =
    isRunning && timing && cue.duration_ms && cue.duration_ms > 0
      ? Math.min(100, (timing.action_elapsed_ms / cue.duration_ms) * 100)
      : null;

  return (
    <div
      data-cue-id={cue.id}
      data-armed={isArmed ? "true" : undefined}
      data-running={isRunning ? "true" : undefined}
      onClick={onStandBy}
      title={isArmed ? "Standing by — press GO" : "Click to stand by this cue (moves the Playhead here)"}
      style={{
        position: "relative",
        cursor: "pointer",
        border: `1px solid ${borderColor}`,
        borderRadius: 8,
        padding: "10px 16px",
        background: bgTint !== "transparent" ? bgTint : "var(--wc-bg-surface)",
        display: "flex",
        alignItems: "center",
        gap: 12,
        opacity,
        overflow: "hidden",
        flexShrink: 0,
        // Cards out of view skip layout and paint: a long show stays light.
        contentVisibility: "auto",
        containIntrinsicSize: "auto 60px",
      }}
    >
      {/* Progress bar */}
      {progressPct !== null && (
        <div
          style={{
            position: "absolute",
            bottom: 0, left: 0,
            height: 2,
            width: "100%",
            transform: `scaleX(${progressPct / 100})`,
            transformOrigin: "left",
            background: "#22c55e",
            borderRadius: "0 1px 0 8px",
            willChange: "transform",
          }}
        />
      )}

      {/* Cue number */}
      <span
        style={{
          width: 48,
          flexShrink: 0,
          textAlign: "right",
          fontSize: 12,
          fontFamily: "monospace",
          color: "var(--wc-text-secondary)",
        }}
      >
        {cue.number ?? ""}
      </span>

      {/* Name */}
      <span
        style={{
          flex: 1,
          fontSize: 15,
          fontWeight: 600,
          color: "var(--wc-text-bright)",
          overflow: "hidden",
          textOverflow: "ellipsis",
          whiteSpace: "nowrap",
        }}
      >
        {cue.name}
      </span>

      {/* Status */}
      <span
        style={{
          flexShrink: 0,
          fontSize: 12,
          color: statusColor,
          minWidth: 100,
          textAlign: "right",
        }}
      >
        {statusLabel}
      </span>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Main view
// ---------------------------------------------------------------------------

/** Switch-only cue list tabs: in Show mode the operator can move between
 *  lists (Act 1 → Act 2) but not add, rename or remove them. */
function ShowListTabs({ onRefresh }: { onRefresh: () => void }) {
  const { cueLists, activeCueListId } = useWorkspaceStore(useShallow((s) => ({ cueLists: s.cueLists, activeCueListId: s.activeCueListId })));
  if (cueLists.length < 2) return null;
  return (
    <div
      role="tablist"
      aria-label="Cue lists"
      style={{
        display: "flex", gap: 4, padding: "8px 24px 0", flexShrink: 0,
        overflowX: "auto",
      }}
    >
      {cueLists.map((list) => {
        const active = list.id === activeCueListId;
        return (
          <button
            key={list.id}
            role="tab"
            aria-selected={active}
            onClick={(e) => {
              // Give focus back so Space stays GO, never "press this tab".
              e.currentTarget.blur();
              if (active) return;
              setActiveCueList(list.id).then(onRefresh).catch(console.error);
            }}
            style={{
              padding: "6px 14px", borderRadius: 6, fontSize: 13,
              cursor: active ? "default" : "pointer",
              background: active ? "var(--wc-bg-surface)" : "transparent",
              color: active ? "var(--wc-text)" : "var(--wc-text-muted)",
              border: active ? "1px solid var(--wc-border-strong)" : "1px solid transparent",
              fontWeight: active ? 600 : 400,
            }}
          >
            {list.name}
          </button>
        );
      })}
    </div>
  );
}

export function ShowModeView({ onRefresh }: { onRefresh: () => void }) {
  const { cues, playheadCueId } = useWorkspaceStore(useShallow((s) => ({ cues: s.cues, playheadCueId: s.playheadCueId })));
  const wentPastEnd = useWorkspaceStore((s) => s.playheadPastEnd);
  const scrollRef = useRef<HTMLDivElement>(null);

  const flatCues  = useMemo(() => flattenAll(cues), [cues]);
  const armedIds  = useMemo(() => computeArmedIds(cues, playheadCueId ?? null), [cues, playheadCueId]);

  // Cues before the armed one count as played. With no Playhead (GO ran past
  // the last cue) every cue has been played — unless nothing has run yet.
  const boundaryIndex = useMemo(() => {
    for (let i = 0; i < flatCues.length; i++) {
      if (armedIds.has(flatCues[i].id)) return i;
    }
    return playheadCueId ? -1 : (wentPastEnd ? flatCues.length : -1);
  }, [flatCues, armedIds, playheadCueId, wentPastEnd]);

  // Scroll armed cue into center when playhead changes.
  useEffect(() => {
    if (!scrollRef.current) return;
    const target = (
      scrollRef.current.querySelector("[data-armed='true']") ??
      scrollRef.current.querySelector("[data-running='true']")
    ) as HTMLElement | null;
    target?.scrollIntoView({ block: "center", behavior: "smooth" });
  }, [playheadCueId]);

  return (
    <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", overflow: "hidden" }}>
    <ShowListTabs onRefresh={onRefresh} />
    <div
      ref={scrollRef}
      style={{
        flex: 1,
        overflow: "auto",
        padding: "16px 24px",
        display: "flex",
        flexDirection: "column",
        gap: 6,
      }}
    >
      {flatCues.map((cue, index) => {
        const isRunning   = cue.state === "running";
        const isPaused    = cue.state === "paused";
        const isArmed     = armedIds.has(cue.id);
        const isCompleted = !isRunning && !isPaused && !isArmed && boundaryIndex >= 0 && index < boundaryIndex;

        return (
          <ShowCard
            key={cue.id}
            cue={cue}
            isArmed={isArmed}
            isCompleted={isCompleted}
            onStandBy={() => {
              void setPlayhead(cue.id).then(onRefresh).catch(console.error);
            }}
          />
        );
      })}
    </div>
    </div>
  );
}
