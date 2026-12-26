import { afterEach, describe, expect, it } from "vitest";
import { loadColumnConfig } from "../columns";

// The suites run in Node: give the column config a minimal localStorage.
const store = new Map<string, string>();
(globalThis as { localStorage?: unknown }).localStorage = {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
  clear: () => store.clear(),
};

describe("Waveform column", () => {
  afterEach(() => localStorage.clear());

  it("is added next to Name for layouts saved before it existed", () => {
    localStorage.setItem(
      "cued_column_config_v2",
      JSON.stringify({
        widths: {}, hidden: {},
        order: ["playhead", "led", "type", "number", "name", "target", "pre_wait", "duration", "post_wait", "continue"],
      }),
    );
    const order = loadColumnConfig().order;
    expect(order[order.indexOf("name") + 1]).toBe("waveform");
    expect(order).toContain("notes");
  });

  it("keeps its place once saved", () => {
    localStorage.setItem(
      "cued_column_config_v2",
      JSON.stringify({ widths: {}, hidden: {}, order: ["playhead", "led", "name", "target", "waveform"] }),
    );
    const order = loadColumnConfig().order;
    expect(order.indexOf("waveform")).toBe(4);
  });
});
