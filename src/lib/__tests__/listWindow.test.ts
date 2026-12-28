import { describe, it, expect } from "vitest";
import { rowAt, rowTops } from "../listWindow";

describe("list windowing", () => {
  it("places rows from measured heights, estimating the rest", () => {
    const ids = ["a", "b", "c", "d"];
    const tops = rowTops(ids, new Map([["a", 30], ["b", 26]]), 20);
    // Unmeasured rows take the average of measured ones (28).
    expect(Array.from(tops)).toEqual([0, 30, 56, 84, 112]);
    expect(Array.from(rowTops(ids, new Map(), 20))).toEqual([0, 20, 40, 60, 80]);
  });

  it("finds the row at a position", () => {
    const tops = rowTops(["a", "b", "c"], new Map(), 10); // 0,10,20,30
    expect(rowAt(tops, -5)).toBe(0);
    expect(rowAt(tops, 0)).toBe(0);
    expect(rowAt(tops, 9.9)).toBe(0);
    expect(rowAt(tops, 10)).toBe(1);
    expect(rowAt(tops, 29)).toBe(2);
    expect(rowAt(tops, 30)).toBe(3);
    expect(rowAt(tops, 1e9)).toBe(3);
    expect(rowAt(rowTops([], new Map(), 10), 5)).toBe(0);
  });
});
