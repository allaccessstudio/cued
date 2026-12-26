import { describe, it, expect } from "vitest";
import { dbFraction, peakDb, stepChannel, SILENT, HOLD_MS, CLIP_MS } from "../meter";

describe("live meter ballistics", () => {
  it("maps levels onto the scale", () => {
    expect(peakDb(1)).toBe(0);
    expect(dbFraction(0)).toBe(1);
    expect(dbFraction(-60)).toBe(0);
    expect(dbFraction(-30)).toBeCloseTo(0.5);
    expect(dbFraction(-Infinity)).toBe(0);
    expect(dbFraction(6)).toBe(1);
  });

  it("rises at once and falls slowly", () => {
    let c = stepChannel(SILENT, 0.5, 0, 16);
    expect(c.db).toBeCloseTo(-6.02, 1);
    c = stepChannel(c, undefined, 500, 500);
    expect(c.db).toBeCloseTo(-18.02, 1);
    expect(c.holdDb).toBeCloseTo(-6.02, 1);
    c = stepChannel(c, 0, 4000, 3000);
    expect(c.db).toBe(-Infinity);
  });

  it("holds the peak, then lets it fall", () => {
    let c = stepChannel(SILENT, 1, 0, 16);
    expect(c.clipUntil).toBe(CLIP_MS);
    c = stepChannel(c, 0.01, HOLD_MS - 1, 16);
    expect(c.holdDb).toBe(0);
    c = stepChannel(c, 0.01, HOLD_MS + 500, 500);
    expect(c.holdDb).toBeLessThan(0);
  });
});
