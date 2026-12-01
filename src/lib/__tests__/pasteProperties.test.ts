import { describe, expect, it, vi } from "vitest";
vi.mock("../commands", () => ({ getCue: vi.fn(), updateCues: vi.fn() }));
import { availableGroups, patchFor } from "../pasteProperties";

const audio = { id: "a", cue_type: "audio", volume_db: -6, pan: 0.2, fade_in_ms: 500, pre_wait_ms: 1000, color: "red", notes: "x" };
const memo = { id: "m", cue_type: "memo", pre_wait_ms: 0, color: "none", notes: "" };
const audio2 = { id: "b", cue_type: "audio", volume_db: 0, pan: 0, fade_in_ms: 0, pre_wait_ms: 0, color: "none", notes: "" };

describe("paste cue properties", () => {
  it("only offers groups the source has", () => {
    const ids = availableGroups(memo).map((g) => g.id);
    expect(ids).toContain("timing");
    expect(ids).not.toContain("levels");
  });
  it("copies chosen groups onto keys the target has", () => {
    expect(patchFor(audio, audio2, ["levels", "timing"])).toEqual({ volume_db: -6, pan: 0.2, pre_wait_ms: 1000 });
  });
  it("never adds keys a target type does not have", () => {
    expect(patchFor(audio, memo, ["levels", "color"])).toEqual({ color: "red" });
  });
});
