import { describe, expect, it } from "vitest";
import { DEVICE_LIBRARY, applyPreset, deviceForPatch } from "../deviceLibrary";

describe("device library", () => {
  it("has unique ids and valid ports", () => {
    expect(new Set(DEVICE_LIBRARY.map((d) => d.id)).size).toBe(DEVICE_LIBRARY.length);
    for (const d of DEVICE_LIBRARY) {
      expect(d.port).toBeGreaterThan(0);
      expect(d.port).toBeLessThan(65536);
      for (const p of d.presets) {
        if (p.message.kind === "osc") expect(p.message.address).toMatch(/^\//);
        else expect(p.message.payload).toBeTruthy();
      }
    }
  });
  it("matches patches named after a device and keeps the destination", () => {
    expect(deviceForPatch("ETC Eos 2")?.id).toBe("eos");
    expect(deviceForPatch("Sound desk")).toBeUndefined();
    const msg = { patch_id: "p1", address: "/old", args: [], kind: "osc" as const, fade: { duration_ms: 1, rate_hz: 30, end_args: [], curve: "linear" as const } };
    const out = applyPreset(msg, DEVICE_LIBRARY[0].presets[0]);
    expect(out).toMatchObject({ patch_id: "p1", address: "/go", fade: null });
  });
});
