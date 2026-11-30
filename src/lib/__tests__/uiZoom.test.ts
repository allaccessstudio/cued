import { describe, expect, it } from "vitest";
import { sanitizeZoom, stepZoom, ZOOM_STEPS } from "../uiZoom";

describe("uiZoom", () => {
  it("steps up and down through the ladder", () => {
    expect(stepZoom(1, 1)).toBe(1.1);
    expect(stepZoom(1, -1)).toBe(0.9);
    expect(stepZoom(1.05, 1)).toBe(1.1);
    expect(stepZoom(1.05, -1)).toBe(1);
  });

  it("stops at the ends", () => {
    expect(stepZoom(ZOOM_STEPS[ZOOM_STEPS.length - 1], 1)).toBe(3);
    expect(stepZoom(ZOOM_STEPS[0], -1)).toBe(0.5);
  });

  it("sanitizes stored values", () => {
    expect(sanitizeZoom(null)).toBe(1);
    expect(sanitizeZoom("garbage")).toBe(1);
    expect(sanitizeZoom("1.25")).toBe(1.25);
    expect(sanitizeZoom(99)).toBe(3);
    expect(sanitizeZoom(0.01)).toBe(0.5);
  });
});
