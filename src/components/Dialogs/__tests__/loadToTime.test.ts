import { describe, expect, it, vi } from "vitest";
vi.mock("../../../lib/commands", () => ({ loadCueToTime: vi.fn() }));
import { formatTime, parseTime } from "../LoadToTimeDialog";

describe("load to time parsing", () => {
  it("accepts seconds and m:s and h:m:s with fractions", () => {
    expect(parseTime("83")).toBe(83_000);
    expect(parseTime("1:23")).toBe(83_000);
    expect(parseTime("1:23.5")).toBe(83_500);
    expect(parseTime("0:01:23")).toBe(83_000);
  });
  it("rejects nonsense and out-of-range parts", () => {
    expect(parseTime("")).toBeNull();
    expect(parseTime("1:75")).toBeNull();
    expect(parseTime("abc")).toBeNull();
  });
  it("formats back", () => {
    expect(formatTime(83_500)).toBe("1:23.5");
  });
});
