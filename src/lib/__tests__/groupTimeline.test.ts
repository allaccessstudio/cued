import { describe, expect, it } from "vitest";
import { draggedStart, formatTimelineMs, rulerStepMs, timelineBars, timelineSpanMs } from "../groupTimeline";
import type { CueSummary } from "../types";

const cue = (id: string, pre: number, dur: number | null, extra: Partial<CueSummary> = {}) =>
  ({ id, number: id, name: `Cue ${id}`, pre_wait_ms: pre, duration_ms: dur, file_duration_ms: null, is_disabled: false, ...extra }) as CueSummary;

describe("timeline", () => {
  it("builds bars from pre-waits and durations", () => {
    const bars = timelineBars([cue("1", 0, 4000), cue("2", 2500, null, { file_duration_ms: 3000 }), cue("3", 1000, null)]);
    expect(bars.map((b) => [b.startMs, b.lengthMs])).toEqual([[0, 4000], [2500, 3000], [1000, null]]);
    expect(bars[0].label).toBe("1  Cue 1");
  });
  it("spans past the last end, at least five seconds", () => {
    expect(timelineSpanMs([])).toBe(5000);
    expect(timelineSpanMs(timelineBars([cue("1", 10000, 10000)]))).toBe(23000);
  });
  it("picks a sensible ruler step", () => {
    expect(rulerStepMs(5000)).toBe(500);
    expect(rulerStepMs(60000)).toBe(5000);
    expect(rulerStepMs(5000, 4)).toBe(2000);
  });
  it("drags with 100 ms snapping, never before zero", () => {
    expect(draggedStart(1000, 50, 500, 10000, false)).toBe(2000);
    expect(draggedStart(1000, 3.3, 500, 10000, false)).toBe(1100);
    expect(draggedStart(1000, 3.3, 500, 10000, true)).toBe(1066);
    expect(draggedStart(1000, -400, 500, 10000, false)).toBe(0);
  });
  it("formats times", () => {
    expect(formatTimelineMs(2500)).toBe("2.5s");
    expect(formatTimelineMs(65300)).toBe("1:05.3");
  });
});
