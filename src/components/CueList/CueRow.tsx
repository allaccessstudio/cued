// A single row in the cue list table.

import { memo, useState } from "react";
import { MiniWaveform } from "./MiniWaveform";
import { namesOnCue, peerColor, usePresenceStore } from "../../stores/presenceStore";
import { cueTimeline, timelinePosition } from "../../lib/timeline";
import { PlayheadIndicator } from "./PlayheadIndicator";
import { CueTypeIcon, StatusGlyph, ContinueGlyph } from "../icons/CueTypeIcon";
import type { ColumnDef } from "./columns";
import type { CueColorStyle, CueSummary } from "../../lib/types";
import { CUE_TYPE_COLORS } from "../../lib/types";
import { useTimingStore } from "../../stores/timingStore";
import { updateCue } from "../../lib/commands";
import { useWorkspaceStore } from "../../stores/workspaceStore";

function parseSeconds(s: string): number | null {
  const colonMatch = /^(\d+):(\d{1,2})(?:\.(\d+))?$/.exec(s.trim());
  if (colonMatch) {
    const mins = parseInt(colonMatch[1], 10);
    const secs = parseInt(colonMatch[2], 10);
    const frac = colonMatch[3] ? parseFloat("0." + colonMatch[3]) : 0;
    return Math.round((mins * 60 + secs + frac) * 1000);
  }
  const n = parseFloat(s.trim());
  return isNaN(n) || n < 0 ? null : Math.round(n * 1000);
}

const INLINE_INPUT_STYLE: React.CSSProperties = {
  width: "100%",
  background: "var(--wc-bg-app)",
  border: "1px solid var(--wc-accent)",
  borderRadius: 3,
  color: "var(--wc-text)",
  fontSize: 12,
  textAlign: "right",
  padding: "0 4px",
  outline: "none",
  boxSizing: "border-box",
  height: "100%",
};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------



const COLOR_SWATCHES: Record<string, string> = {
  none:   "transparent",
  red:    "#ef4444",
  orange: "#f97316",
  yellow: "#eab308",
  green:  "#22c55e",
  cyan:   "#06b6d4",
  blue:   "#3b82f6",
  purple: "#a855f7",
  pink:   "#ec4899",
  white:  "#f1f5f9",
  black:  "#334155",
};

/** `#rrggbb` -> `rgba(r, g, b, alpha)`, used to tint the whole row without
 *  drowning out the text in "full row" cue colour style. */
function hexToRgba(hex: string, alpha: number): string {
  const m = /^#([0-9a-f]{6})$/i.exec(hex);
  // A CSS variable (theme-aware colours): mix it with transparency instead
  // of returning it solid.
  if (!m) return `color-mix(in srgb, ${hex} ${Math.round(alpha * 100)}%, transparent)`;
  const n = parseInt(m[1], 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

// ---------------------------------------------------------------------------
// Props
// ---------------------------------------------------------------------------

interface Props {
  cue: CueSummary;
  /** Zero-based position of this row in the visible cue list. */
  cueIndex: number;
  /** Pre-built grid style (display, gridTemplateColumns, gap, padding, minWidth). */
  gridStyle: React.CSSProperties;
  visibleDefs: ColumnDef[];
  isSelected: boolean;
  /** Related to the selection (targets it or is its target) — Highlight Related Cues. */
  isRelated?: boolean;
  isAtPlayhead: boolean;
  /** This cue is the child a running Playlist group plays next. */
  isPlaylistNext?: boolean;
  rowHeight?: number;
  isDragOver?: boolean;
  /** True while this cue is being dragged (dims the row). */
  isDragSource?: boolean;
  /** Nesting depth — 0 = top-level, 1 = inside a group, etc. */
  depth?: number;
  /** True if this is a Group cue. */
  isGroup?: boolean;
  /** Whether the group is currently expanded. */
  isGroupExpanded?: boolean;
  /** Toggle the group's expand/collapse state. */
  onToggleExpand?: (id: string) => void;
  /** True when a cue is being dragged over the middle of this group row (drop-into-group). */
  isGroupDropTarget?: boolean;
  /** ID of the parent group, if this cue is a child. Used for within-group insert detection. */
  parentGroupId?: string | null;
  /** Called on mousedown to start a cue drag operation. */
  onCueDragStart: (id: string, index: number, e: React.MouseEvent) => void;
  onClick: (id: string, index: number, parentGroupId: string | null, e: React.MouseEvent) => void;
  onDoubleClick: (cue: CueSummary) => void;
  onContextMenu: (id: string, parentGroupId: string | null, e: React.MouseEvent) => void;
  onRefresh?: () => void;
  /** How the cue's colour tag is rendered — left-edge stripe, or the whole row tinted. */
  cueColorStyle?: CueColorStyle;
}

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

function CueRowImpl({
  cue,
  cueIndex,
  gridStyle,
  visibleDefs,
  rowHeight = 26,
  isSelected,
  isRelated = false,
  isAtPlayhead,
  isPlaylistNext = false,
  isDragOver,
  isDragSource,
  depth = 0,
  isGroup = false,
  isGroupExpanded = false,
  onToggleExpand,
  isGroupDropTarget = false,
  parentGroupId = null,
  onCueDragStart,
  onClick,
  onDoubleClick,
  onContextMenu,
  onRefresh,
  cueColorStyle = "stripe",
}: Props) {
  const timing = useTimingStore((s) => s.timings[cue.id]);

  const [editingCell, setEditingCell] = useState<"pre_wait_ms" | "post_wait_ms" | "duration_ms" | "notes" | null>(null);
  const [editingValue, setEditingValue] = useState("");

  async function commitInlineEdit() {
    if (!editingCell) return;
    let field: Record<string, unknown>;
    if (editingCell === "notes") {
      field = { notes: editingValue };
    } else {
      const ms = parseSeconds(editingValue);
      if (ms === null) { setEditingCell(null); return; }
      if (editingCell === "pre_wait_ms") field = { pre_wait_ms: ms };
      else if (editingCell === "post_wait_ms") field = { post_wait_ms: ms };
      else {
        if (cue.cue_type === "wait") field = { wait_duration_ms: ms };
        else if (cue.cue_type === "fade") field = { fade_duration_ms: ms };
        else { setEditingCell(null); return; }
      }
    }
    await updateCue(cue.id, field).catch(console.error);
    onRefresh?.();
    setEditingCell(null);
  }

  function startEditMs(cell: "pre_wait_ms" | "post_wait_ms" | "duration_ms", currentMs: number) {
    setEditingCell(cell);
    setEditingValue((currentMs / 1000).toFixed(1));
  }

  function startEditNotes() {
    setEditingCell("notes");
    setEditingValue(cue.notes ?? "");
  }

  function inlineInput(align: "left" | "right" = "right") {
    return (
      <input
        autoFocus
        value={editingValue}
        onChange={(e) => setEditingValue(e.target.value)}
        onFocus={(e) => e.target.select()}
        onBlur={() => void commitInlineEdit()}
        onKeyDown={(e) => {
          if (e.key === "Enter") { e.preventDefault(); void commitInlineEdit(); }
          if (e.key === "Escape") { e.preventDefault(); setEditingCell(null); }
          e.stopPropagation();
        }}
        onClick={(e) => e.stopPropagation()}
        onMouseDown={(e) => e.stopPropagation()}
        style={{ ...INLINE_INPUT_STYLE, textAlign: align }}
      />
    );
  }

  const isRunning  = cue.state === "running";
  const isPaused   = cue.state === "paused";
  const isDisabled = cue.is_disabled ?? false;
  const isBroken   = cue.is_broken ?? false;
  const isWarning  = cue.is_warning ?? false;
  const isFlagged  = useWorkspaceStore((st) => st.flaggedIds.has(cue.id));

  // One loop iteration when looping (the bar resets each pass), else the whole cue.
  const timeline = cueTimeline(cue);
  const progressPct =
    isRunning && timing && timeline
      ? (timelinePosition(timeline, timing.action_elapsed_ms) / timeline.lengthMs) * 100
      : null;

  const colorAccent = COLOR_SWATCHES[cue.color] ?? "transparent";
  const fullRowTint = cueColorStyle === "full_row" && colorAccent !== "transparent"
    ? hexToRgba(colorAccent, 0.28)
    : null;

  let bg = fullRowTint ?? "transparent";
  if (isDragOver)      bg = "var(--wc-bg-drag-over)";
  else if (isSelected) bg = "var(--wc-select-bg, var(--wc-accent-dim))";
  else if (isRunning)  bg = "var(--wc-bg-running)";
  else if (isPaused)   bg = "var(--wc-bg-paused)";
  else if (isAtPlayhead && !fullRowTint) bg = "var(--wc-standby-bg, transparent)";

  // Solid background for sticky-right cells (must be opaque to cover scrolled content).
  const stickyBg = isRunning  ? "var(--wc-bg-running)"
    : isPaused ? "var(--wc-bg-paused)"
    : isGroup  ? "var(--wc-bg-group)"
    : "var(--wc-bg-app)";

  const rowStyle: React.CSSProperties = {
    ...gridStyle,
    position: "relative",
    alignItems: "center",
    paddingTop: 2,
    paddingBottom: 2,
    paddingLeft: depth > 0 ? `${8 + depth * 20}px` : undefined,
    cursor: isDragSource ? "none" : "pointer",
    userSelect: "none",
    background: isDragSource ? "transparent"
      : isGroup && !isSelected ? (bg === "transparent" ? "var(--wc-bg-group)" : bg) : bg,
    borderBottom: isDragSource ? "1px dashed var(--wc-border)"
      : isDragOver ? "1px solid var(--wc-accent)" : "1px solid var(--wc-border)",
    boxShadow: isGroupDropTarget
      ? "inset 0 0 0 2px #22d3ee"
      : isRelated && !isSelected
      ? "inset 4px 0 0 var(--wc-accent), inset 0 0 0 1px var(--wc-accent)"
      : isSelected
      ? "inset 3px 0 0 var(--wc-select-edge, transparent)"
      : isAtPlayhead && !isRunning
      ? "inset 3px 0 0 var(--wc-accent)"
      : isDragOver
      ? "inset 0 0 0 1px var(--wc-accent)"
      : "none",
    fontSize: 13,
    color: isDisabled ? "var(--wc-text-faint)" : "var(--wc-text)",
    minHeight: rowHeight,
    opacity: isDragSource ? 0.15 : isDisabled ? 0.55 : 1,
    transition: "opacity 0.15s",
    // Rows scrolled out of view skip layout and paint (they stay in the DOM,
    // so drag-and-drop hit-testing and scroll-to-playhead keep working).
    // Large shows otherwise re-laid-out thousands of rows on every GO.
    contentVisibility: "auto",
    containIntrinsicSize: `auto ${rowHeight}px`,
  };

  // A string, so the row re-renders only when the label itself changes —
  // renumbering the target updates it even though this cue did not change.
  const cuesTargeted = useWorkspaceStore((s) =>
    cue.target_ids?.length || cue.target_numbers?.length ? targetLabel(cue, s.cues) : "",
  );

  const filename = cue.file_path
    ? cue.file_path.split(/[\\/]/).pop() ?? cue.file_path
    : "";

  // A Memo has no file, so its note takes the Target column — that note is the
  // entire content of the cue, and it is where an imported "[Unconverted …]"
  // placeholder explains itself.
  // A PowerPoint cue reports its action ("Go to slide 4") the same way.
  const targetText =
    cue.cue_type === "memo" || cue.cue_type === "powerpoint"
      ? cue.memo_text ?? ""
      : cue.net_target ?? (cuesTargeted || filename);

  const renderCell = (id: string) => {
    switch (id) {
      case "playhead":
        return (
          <div style={{ display: "flex", justifyContent: "flex-start", alignItems: "center", width: "100%", height: "100%", paddingLeft: 6 }}>
            <PlayheadIndicator visible={isAtPlayhead} />
          </div>
        );

      case "led": {
        // Status: playing / paused / broken / warning, in that priority.
        const status = isRunning ? "running" : isPaused ? "paused" : isBroken ? "broken" : isWarning ? "warning" : isFlagged ? "flagged" : null;
        const title = isRunning ? "Playing" : isPaused ? "Paused" : isBroken ? "Can't play — media file missing" : isWarning ? (cue.warning_message ?? "Warning") : isFlagged ? "Flagged" : undefined;
        return (
          <div title={title} style={{ display: "flex", alignItems: "center", justifyContent: "center", height: "100%" }}>
            {status && <StatusGlyph state={status} />}
          </div>
        );
      }

      case "number":
        return (
          <span style={{ fontFamily: "monospace", color: "var(--wc-text-secondary)" }}>
            {cue.number ?? ""}
          </span>
        );

      case "name":
        return (
          <div style={{ position: "relative", overflow: "hidden", minWidth: 0 }}>
            {progressPct !== null && (
              <div
                style={{
                  position: "absolute",
                  inset: 0,
                  transform: `scaleX(${progressPct / 100})`,
                  transformOrigin: "left",
                  background: "rgba(74, 222, 128, 0.28)",
                  pointerEvents: "none",
                  zIndex: 0,
                }}
              />
            )}
            <span
              style={{
                position: "relative",
                zIndex: 1,
                display: "flex",
                alignItems: "center",
                gap: 5,
                overflow: "hidden",
                paddingLeft: 5,
              }}
            >
              {isGroup && (
                <button
                  aria-label={isGroupExpanded ? "Collapse group" : "Expand group"}
                  aria-expanded={isGroupExpanded}
                  style={{
                    background: "none", border: "none", cursor: "pointer", padding: 0,
                    width: 14, height: 14, display: "grid", placeItems: "center", flexShrink: 0,
                    color: "var(--wc-text-secondary)",
                  }}
                  onMouseDown={(e) => e.stopPropagation()}
                  onClick={(e) => { e.stopPropagation(); onToggleExpand?.(cue.id); }}
                >
                  <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden
                    style={{ transform: isGroupExpanded ? "rotate(90deg)" : "none", transition: "transform 0.12s" }}>
                    <path d="M3 1.5L7.5 5 3 8.5z" fill="currentColor" />
                  </svg>
                </button>
              )}
              {isDisabled && (
                <span title="Disabled" style={{ color: "var(--wc-text-faint)", flexShrink: 0, fontSize: 10 }}>off</span>
              )}
              <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", textDecoration: isDisabled ? "line-through" : "none" }}>
                {cue.name}
              </span>
              {isPlaylistNext && (
                <span
                  title="The playlist plays this next"
                  style={{ color: "var(--wc-accent)", flexShrink: 0, fontSize: 10, border: "1px solid currentColor", borderRadius: 3, padding: "0 3px" }}
                >
                  next
                </span>
              )}
              <PresenceTags cueId={cue.id} />
            </span>
          </div>
        );

      case "target":
        return (
          <span
            style={{
              display: "block",
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
              color: "var(--wc-text-muted)",
              fontSize: 12,
              paddingLeft: 5,
            }}
            title={targetText}
          >
            {targetText}
          </span>
        );

      case "output":
        return (
          <span
            style={{
              display: "block",
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
              color: "var(--wc-text-muted)",
              fontSize: 12,
              paddingLeft: 5,
            }}
          >
            {cue.output_patch_name ?? ""}
          </span>
        );

      case "type":
        return (
          <div style={{ display: "flex", alignItems: "center", justifyContent: "center", height: "100%" }} title={cue.cue_type.replace("_", " ")}>
            <span
              className="cued-type-pill"
              style={{ background: isDisabled ? "transparent" : hexToRgba(CUE_TYPE_COLORS[cue.cue_type] ?? "#888888", 0.18) }}
            >
              <CueTypeIcon type={cue.cue_type} color={isDisabled ? "var(--wc-text-faint)" : CUE_TYPE_COLORS[cue.cue_type]} />
            </span>
          </div>
        );

      case "pre_wait":
        if (editingCell === "pre_wait_ms") return inlineInput();
        return (
          <div
            onDoubleClick={(e) => { e.stopPropagation(); startEditMs("pre_wait_ms", cue.pre_wait_ms ?? 0); }}
            style={{ display: "flex", alignItems: "center", justifyContent: "flex-end", height: "100%", paddingRight: 8, cursor: "text", color: "var(--wc-text-secondary)", fontSize: 12 }}
          >
            {cue.pre_wait_ms ? `${(cue.pre_wait_ms / 1000).toFixed(1)}s` : ""}
          </div>
        );

      case "duration": {
        const canEdit = cue.cue_type === "wait" || cue.cue_type === "fade";
        if (editingCell === "duration_ms") return inlineInput();
        return (
          <div
            onDoubleClick={canEdit ? (e) => { e.stopPropagation(); startEditMs("duration_ms", cue.duration_ms ?? 0); } : undefined}
            style={{ display: "flex", alignItems: "center", justifyContent: "flex-end", height: "100%", paddingRight: 8, cursor: canEdit ? "text" : "default", color: cue.is_loading ? "#f59e0b" : "var(--wc-text-secondary)", fontSize: 12 }}
          >
            {cue.is_loading
              ? "Loading…"
              : cue.duration_ms != null
                ? `${(cue.duration_ms / 1000).toFixed(1)}s`
                : ""}
          </div>
        );
      }

      case "post_wait":
        if (editingCell === "post_wait_ms") return inlineInput();
        return (
          <div
            onDoubleClick={(e) => { e.stopPropagation(); startEditMs("post_wait_ms", cue.post_wait_ms ?? 0); }}
            style={{ display: "flex", alignItems: "center", justifyContent: "flex-end", height: "100%", paddingRight: 8, cursor: "text", color: "var(--wc-text-secondary)", fontSize: 12 }}
          >
            {cue.post_wait_ms ? `${(cue.post_wait_ms / 1000).toFixed(1)}s` : ""}
          </div>
        );

      case "waveform":
        if (cue.cue_type !== "audio" || !cue.file_path || cue.is_broken) return <span />;
        return (
          <div style={{ display: "flex", alignItems: "center", height: "100%", padding: "0 6px" }}>
            <MiniWaveform
              cueId={cue.id}
              filePath={cue.file_path}
              durationMs={cue.file_duration_ms}
              isLoading={cue.is_loading}
              isRunning={isRunning}
              color={isDisabled ? "var(--wc-text-faint)" : CUE_TYPE_COLORS.audio}
            />
          </div>
        );

      case "continue":
        return (
          <div style={{ display: "flex", alignItems: "center", justifyContent: "center", height: "100%", color: "var(--wc-text-secondary)" }}>
            <ContinueGlyph mode={cue.continue_mode} />
          </div>
        );

      case "notes":
        if (editingCell === "notes") return inlineInput("left");
        return (
          <div
            title={cue.notes || undefined}
            onDoubleClick={(e) => { e.stopPropagation(); startEditNotes(); }}
            style={{
              display: "flex", alignItems: "center",
              height: "100%", paddingLeft: 5,
              overflow: "hidden", cursor: "text",
              color: "var(--wc-text-muted)", fontSize: 12,
            }}
          >
            <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
              {cue.notes || ""}
            </span>
          </div>
        );

      default:
        return null;
    }
  };

  return (
    <div
      style={rowStyle}
      data-cue-id={cue.id}
      data-cue-index={cueIndex}
      data-is-group={isGroup ? "true" : undefined}
      data-cue-depth={depth}
      data-parent-group-id={parentGroupId ?? undefined}
      onMouseDown={(e) => onCueDragStart(cue.id, cueIndex, e)}
      onClick={(e) => onClick(cue.id, cueIndex, parentGroupId ?? null, e)}
      onDoubleClick={() => onDoubleClick(cue)}
      onContextMenu={(e) => onContextMenu(cue.id, parentGroupId ?? null, e)}
    >
      {/* Color indicator strip — shifts right with nesting depth (4 px per level).
          z-index 0 keeps it below column content (playhead indicator, etc.).
          Always drawn — "full row" adds a background tint on top of this, it
          doesn't replace it. */}
      <div
        style={{
          position: "absolute",
          left: depth * 4,
          top: 0,
          bottom: 0,
          width: 4,
          background: colorAccent,
          pointerEvents: "none",
          zIndex: 0,
        }}
      />
      {visibleDefs.map((col) => (
        <div
          key={col.id}
          className="cued-cell"
          style={col.stickyRight ? {
            position: "sticky",
            right: 0,
            zIndex: 2,
            background: stickyBg,
            boxShadow: "-4px 0 8px rgba(0,0,0,0.18)",
            alignSelf: "stretch",
          } : {
            minWidth: 0,
            overflow: "hidden",
            position: "relative",
            zIndex: 1,
            alignSelf: "stretch",
          }}
        >
          {renderCell(col.id)}
        </div>
      ))}
    </div>
  );
}

// Memoized: with stable props from CueListView (all callbacks + gridStyle are
// stable), a large cue list only re-renders the rows whose data actually
// changed, instead of all of them on every state/selection change.
/** Name tags of other people who have this cue selected (live collaboration). */
function PresenceTags({ cueId }: { cueId: string }) {
  const names = usePresenceStore((s) => namesOnCue(s.peers, cueId));
  if (!names) return null;
  return (
    <span style={{ display: "inline-flex", gap: 4, flexShrink: 0, marginLeft: "auto" }}>
      {names.split(", ").map((n) => (
        <span
          key={n}
          title={`${n} has this cue selected`}
          style={{
            fontSize: 10,
            lineHeight: "14px",
            padding: "0 5px",
            borderRadius: 7,
            color: "#0b1220",
            background: peerColor(n),
            maxWidth: 110,
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
          }}
        >
          {n}
        </span>
      ))}
    </span>
  );
}

export const CueRow = memo(CueRowImpl);

// Id → cue for the whole tree, built once per cue array (rows share it).
let indexFor: CueSummary[] | null = null;
let index = new Map<string, CueSummary>();

function cueIndex(cues: CueSummary[]): Map<string, CueSummary> {
  if (cues !== indexFor) {
    index = new Map();
    const walk = (list: CueSummary[]) => {
      for (const c of list) {
        index.set(c.id, c);
        if (c.children) walk(c.children);
      }
    };
    walk(cues);
    indexFor = cues;
  }
  return index;
}

/** What a Fade/Stop/Devamp/Command cue acts on, as QLab's Target column
 *  shows it: the target's number, or its name when it has none. */
export function targetLabel(cue: CueSummary, cues: CueSummary[]): string {
  const byId = cueIndex(cues);
  const parts = (cue.target_ids ?? []).map((id) => {
    const t = byId.get(id);
    if (!t) return "(missing cue)";
    return t.number ? t.number : t.name || "(unnamed cue)";
  });
  if (parts.length === 0) parts.push(...(cue.target_numbers ?? []));
  return parts.join(", ");
}
