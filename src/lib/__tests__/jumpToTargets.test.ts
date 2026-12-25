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
