import { describe, expect, it } from "vitest";
import { syncDetail, syncPillText, syncTone } from "./syncText";

describe("sync text for collaboration", () => {
  it("names editors on the main", () => {
    const s = { state: "serving" as const, backups: 1, editors: ["Sam", "Ana"] };
    expect(syncPillText(s)).toBe("Main · backup connected, 2 editors");
    expect(syncDetail(s)).toContain("Sam and Ana are editing the show with you.");
    expect(syncTone(s)).toBe("ok");
    expect(syncPillText({ state: "serving", backups: 0, editors: [] })).toBe("Main · waiting");
  });

  it("describes an editor", () => {
    const s = { state: "editing" as const, main: "FOH (10.0.0.2)", files_pending: 0, others: ["Sam"] };
    expect(syncPillText(s)).toBe("Editing · with 2 others");
    expect(syncDetail(s)).toContain("GO plays on this computer only");
    expect(syncTone({ state: "editor_offline", main: "FOH" })).toBe("warn");
  });
});
