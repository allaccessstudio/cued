import { describe, expect, it } from "vitest";
import { targetLabel } from "../CueRow";
import type { CueSummary } from "../../../lib/types";

function cue(id: string, number: string | null, name: string): CueSummary {
  return { id, number, name, cue_type: "audio" } as CueSummary;
}

describe("targetLabel", () => {
  const tone = cue("t", "1.1", "Tone");
  const group: CueSummary = { ...cue("g", "1", "Opening"), cue_type: "group", children: [tone] };
  const unnumbered = cue("u", null, "Wash");
  const cues = [group, unnumbered];

  it("shows the target's number, finding cues inside groups", () => {
    expect(targetLabel({ ...cue("f", "2", "Fade"), target_ids: ["g"] }, cues)).toBe("1");
    expect(targetLabel({ ...cue("f", "2", "Fade"), target_ids: ["t"] }, cues)).toBe("1.1");
  });

  it("falls back to the name for an unnumbered target and lists several", () => {
    expect(targetLabel({ ...cue("s", "3", "Stop"), target_ids: ["t", "u"] }, cues)).toBe("1.1, Wash");
  });

  it("says when a target no longer exists", () => {
    expect(targetLabel({ ...cue("s", "3", "Stop"), target_ids: ["gone"] }, cues)).toBe("(missing cue)");
  });

  it("uses the numbers when a target was given by number only", () => {
    expect(targetLabel({ ...cue("s", "3", "Stop"), target_numbers: ["7"] }, cues)).toBe("7");
  });

  it("sees a renumbered target in a new cue array", () => {
    const renumbered = [{ ...group, number: "10" }, unnumbered];
    expect(targetLabel({ ...cue("f", "2", "Fade"), target_ids: ["g"] }, renumbered)).toBe("10");
  });
});
