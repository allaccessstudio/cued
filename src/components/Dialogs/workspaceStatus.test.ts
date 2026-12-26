import { describe, expect, it } from "vitest";
import { patchLines, worstLevel } from "./WorkspaceStatusDialog";

describe("Workspace Status", () => {
  it("flags a patch whose device is gone", () => {
    const lines = patchLines(
      [{ name: "Mains", device_id: "dev-a" }, { name: "Foldback", device_id: "dev-b" }],
      [{ id: "dev-a", name: "Focusrite" }],
    );
    expect(lines[0]).toMatchObject({ level: "ok", detail: "Focusrite" });
    expect(lines[1].level).toBe("error");
    expect(lines[1].detail).toContain("dev-b");
  });
  it("matches a device by name too", () => {
    expect(patchLines([{ name: "M", device_id: "Focusrite" }], [{ id: "x", name: "Focusrite" }])[0].level).toBe("ok");
  });
  it("says so when there are no patches", () => {
    expect(patchLines([], [])[0].level).toBe("ok");
  });
  it("rolls a section up to its worst line", () => {
    expect(worstLevel([{ level: "ok", text: "" }, { level: "warn", text: "" }])).toBe("warn");
    expect(worstLevel([{ level: "warn", text: "" }, { level: "error", text: "" }])).toBe("error");
    expect(worstLevel([{ level: "off", text: "" }])).toBe("off");
  });
});
