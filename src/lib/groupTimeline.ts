// Maths for the Group timeline editor: where each child of a Simultaneous
// group starts (its pre-wait) and how long it runs.

import type { CueSummary } from "./types";

export interface TimelineBar {
  id: string;
  label: string;
  startMs: number;
  /** null = unknown or open-ended (shown as a short dashed bar). */
  lengthMs: number | null;
  disabled: boolean;
}

/** One bar per direct child of the group. */
export function timelineBars(children: CueSummary[]): TimelineBar[] {
  return children.map((c) => {
    const len = c.duration_ms ?? c.file_duration_ms ?? null;
    return {
      id: c.id,
      label: [c.number, c.name].filter(Boolean).join("  "),
      startMs: Math.max(0, c.pre_wait_ms ?? 0),
      lengthMs: len != null && Number.isFinite(len) && len > 0 ? len : null,
      disabled: c.is_disabled,
    };
  });
}

/** Total span the ruler shows: the last end plus some room, at least 5 s,
 *  rounded up to a whole second. */
export function timelineSpanMs(bars: TimelineBar[]): number {
  const end = Math.max(0, ...bars.map((b) => b.startMs + (b.lengthMs ?? 1000)));
  return Math.max(5000, Math.ceil((end * 1.15) / 1000) * 1000);
}

/** A ruler step (ms) giving at most `maxTicks` ticks over the span. */
export function rulerStepMs(spanMs: number, maxTicks = 12): number {
  for (const s of [100, 250, 500, 1000, 2000, 5000, 10000, 15000, 30000, 60000, 120000, 300000, 600000]) {
    if (spanMs / s <= Math.max(2, maxTicks)) return s;
  }
  return 1800000;
}

/** The new start time after dragging a bar by `dxPx` on a track `widthPx`
 *  wide. Snaps to 100 ms unless `fine`; never below zero. */
export function draggedStart(startMs: number, dxPx: number, widthPx: number, spanMs: number, fine: boolean): number {
  if (widthPx <= 0) return startMs;
  const raw = startMs + (dxPx / widthPx) * spanMs;
  const snapped = fine ? Math.round(raw) : Math.round(raw / 100) * 100;
  return Math.max(0, snapped);
}

/** "1:05.3" / "12.5s" style label. */
export function formatTimelineMs(ms: number): string {
  const s = ms / 1000;
  if (s < 60) return `${Number.isInteger(s) ? s : s.toFixed(1)}s`;
  const m = Math.floor(s / 60);
  const rest = s - m * 60;
  return `${m}:${rest < 10 ? "0" : ""}${rest.toFixed(1)}`;
}
