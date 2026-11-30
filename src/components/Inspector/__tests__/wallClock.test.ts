import { describe, expect, it, vi } from "vitest";

vi.mock("../../../lib/commands", () => ({
  getCueWallclockTrigger: vi.fn(),
  setCueWallclockTrigger: vi.fn(),
}));

import { secondsToTime, timeToSeconds } from "../WallClockTriggerSection";

describe("wall clock time conversion", () => {
  it("round-trips HH:MM:SS", () => {
    expect(secondsToTime(19 * 3600 + 30 * 60 + 5)).toBe("19:30:05");
    expect(timeToSeconds("19:30:05")).toBe(19 * 3600 + 30 * 60 + 5);
    expect(timeToSeconds("07:05")).toBe(7 * 3600 + 5 * 60);
  });
  it("clamps and rejects nonsense", () => {
    expect(secondsToTime(-5)).toBe("00:00:00");
    expect(secondsToTime(999999)).toBe("23:59:59");
    expect(timeToSeconds("24:00")).toBeNull();
    expect(timeToSeconds("12:60")).toBeNull();
    expect(timeToSeconds("noon")).toBeNull();
  });
});
