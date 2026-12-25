import { describe, expect, it } from "vitest";
import { targetsOfSelection } from "../cueOperations";
import type { CueSummary } from "../types";

const cue = (id: string, extra: Partial<CueSummary> = {}) => ({ id, ...extra }) as CueSummary;

describe("Jump to selected cues' targets", () => {
  it("selects the targets of the selected cues in list order, including inside groups", () => {
    const cues = [
      cue("a"),
      cue("g", { children: [cue("b"), cue("fade", { target_ids: ["c", "b"] })] }),
      cue("c"),
      cue("stop", { target_ids: ["a"] }),
    ];
    expect(targetsOfSelection(cues, ["fade", "stop"])).toEqual(["a", "b", "c"]);
    expect(targetsOfSelection(cues, ["a"])).toEqual([]);
    expect(targetsOfSelection(cues, ["stop"])).toEqual(["a"]);
  });
});

import { relatedCues } from "../cueOperations";

describe("Highlight related cues", () => {
  it("marks what the selection targets and what targets the selection", () => {
    const cues = [
      cue("audio"),
      cue("g", { children: [cue("fadeA", { target_ids: ["audio"] })] }),
      cue("stopAll", { target_ids: ["audio", "video"] }),
      cue("video"),
    ];
    expect([...relatedCues(cues, ["audio"])].sort()).toEqual(["fadeA", "stopAll"]);
    expect([...relatedCues(cues, ["stopAll"])].sort()).toEqual(["audio", "video"]);
    expect(relatedCues(cues, ["g"]).size).toBe(0);
    expect([...relatedCues(cues, ["audio", "fadeA"])]).toEqual(["stopAll"]);
  });
});
