// Timeline editor for a Simultaneous group: each child is a bar that starts
// at its pre-wait. Drag a bar to move when it starts (snaps to 0.1 s; hold
// Shift for fine moves). Double-click a bar to select that cue.

import { useEffect, useMemo, useRef, useState } from "react";
import type { CueSummary } from "../../lib/types";
import { updateCue } from "../../lib/commands";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import {
  draggedStart, formatTimelineMs, rulerStepMs, timelineBars, timelineSpanMs,
} from "../../lib/groupTimeline";

const ROW = 24;
const LABEL_W = 150;

function findChildren(cues: CueSummary[], id: string): CueSummary[] | null {
  for (const c of cues) {
    if (c.id === id) return c.children ?? [];
    if (c.children) {
      const hit = findChildren(c.children, id);
      if (hit) return hit;
    }
  }
  return null;
}

export function GroupTimeline({ groupId, onRefresh }: { groupId: string; onRefresh: () => void }) {
  const cues = useWorkspaceStore((s) => s.cues);
  const setSelected = useWorkspaceStore((s) => s.setSelectedCueId);
  const children = useMemo(() => findChildren(cues, groupId) ?? [], [cues, groupId]);
  const bars = useMemo(() => timelineBars(children), [children]);
  const [drag, setDrag] = useState<{ id: string; x0: number; start0: number; now: number } | null>(null);
  // Keep the span fixed while dragging so the bar follows the pointer.
  const spanRef = useRef(5000);
  const span = drag ? spanRef.current : timelineSpanMs(bars);
  if (!drag) spanRef.current = span;
  // Track width, for a ruler that never crowds its labels.
  const rulerRef = useRef<HTMLDivElement>(null);
  const [trackW, setTrackW] = useState(600);
  useEffect(() => {
    const el = rulerRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setTrackW(el.clientWidth));
    ro.observe(el);
    setTrackW(el.clientWidth);
    return () => ro.disconnect();
  }, [children.length]);
  const step = rulerStepMs(span, Math.floor(trackW / 56));

  if (children.length === 0) {
    return <div style={{ fontSize: 12, color: "var(--wc-text-faint)" }}>Add cues to this group to place them on its timeline.</div>;
  }

  const pct = (ms: number) => `${(ms / span) * 100}%`;
  const ticks: number[] = [];
  for (let t = 0; t <= span; t += step) ticks.push(t);

  const onPointerDown = (e: React.PointerEvent, id: string, start: number) => {
    if (e.button !== 0) return;
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    setDrag({ id, x0: e.clientX, start0: start, now: start });
  };
  const onPointerMove = (e: React.PointerEvent) => {
    if (!drag) return;
    const w = rulerRef.current?.clientWidth ?? 0;
    const now = draggedStart(drag.start0, e.clientX - drag.x0, w, span, e.shiftKey);
    if (now !== drag.now) setDrag({ ...drag, now });
  };
  const onPointerUp = async () => {
    if (!drag) return;
    const { id, now, start0 } = drag;
    setDrag(null);
    if (now !== start0) {
      await updateCue(id, { pre_wait_ms: now }).catch(console.error);
      onRefresh();
    }
  };

  return (
    <div style={{ fontSize: 11, userSelect: "none" }}>
      <div style={{ display: "flex" }}>
        <div style={{ width: LABEL_W, flexShrink: 0 }} />
        <div ref={rulerRef} style={{ position: "relative", flex: 1, height: 16, borderBottom: "1px solid var(--wc-border)" }}>
          {ticks.map((t) => (
            <span key={t} style={{ position: "absolute", left: pct(t), color: "var(--wc-text-faint)", transform: t === 0 ? "none" : t + step > span ? "translateX(-100%)" : "translateX(-50%)", whiteSpace: "nowrap" }}>
              {t === 0 ? "0" : formatTimelineMs(t)}
            </span>
          ))}
        </div>
      </div>
      {bars.map((b) => {
        const start = drag?.id === b.id ? drag.now : b.startMs;
        const len = b.lengthMs;
        return (
          <div key={b.id} style={{ display: "flex", height: ROW, alignItems: "center" }}>
            <div
              title={b.label}
              style={{
                width: LABEL_W, flexShrink: 0, paddingRight: 8, overflow: "hidden", textOverflow: "ellipsis",
                whiteSpace: "nowrap", color: b.disabled ? "var(--wc-text-faint)" : "var(--wc-text-secondary)",
                textDecoration: b.disabled ? "line-through" : "none",
              }}
            >
              {b.label}
            </div>
            <div style={{ position: "relative", flex: 1, height: "100%" }}>
              {ticks.map((t) => (
                <div key={t} style={{ position: "absolute", left: pct(t), top: 0, bottom: 0, width: 1, background: "var(--wc-border)" }} />
              ))}
              <div
                role="slider"
                aria-label={`${b.label} start time`}
                aria-valuemin={0}
                aria-valuenow={start}
                aria-valuetext={formatTimelineMs(start)}
                title={`Starts at ${formatTimelineMs(start)}${len ? ` · runs ${formatTimelineMs(len)}` : " · length unknown or open-ended"} — drag to move (Shift = fine)`}
                onPointerDown={(e) => onPointerDown(e, b.id, b.startMs)}
                onPointerMove={onPointerMove}
                onPointerUp={() => void onPointerUp()}
                onDoubleClick={() => setSelected(b.id)}
                style={{
                  position: "absolute", top: 4, bottom: 4, left: pct(start),
                  width: len ? pct(len) : 40, minWidth: 6,
                  background: b.disabled ? "var(--wc-bg-hover)" : len ? "var(--wc-accent)" : "transparent",
                  opacity: drag?.id === b.id ? 0.8 : 1,
                  border: len ? "none" : "1px dashed var(--wc-accent)",
                  borderRadius: 3, cursor: "ew-resize", touchAction: "none",
                  color: len ? "var(--wc-accent-fg)" : "var(--wc-accent)", paddingLeft: 4, overflow: "hidden", whiteSpace: "nowrap", lineHeight: "16px",
                }}
              >
                {formatTimelineMs(start)}
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}
