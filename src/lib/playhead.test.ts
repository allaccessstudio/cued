import { describe, expect, it } from "vitest";
import { playheadStepTarget } from "./playhead";
import type { CueSummary } from "./types";

const cue = (id: string, children?: CueSummary[]) => ({ id, children } as unknown as CueSummary);
const list = [cue("a", [cue("a1"), cue("a2")]), cue("b"), cue("c")];

describe("playheadStepTarget", () => {
  it("steps up and down", () => {
    expect(playheadStepTarget(list, "b", 1)?.id).toBe("c");
    expect(playheadStepTarget(list, "b", -1)?.id).toBe("a");
  });
  it("stays put at the ends", () => {
    expect(playheadStepTarget(list, "a", -1)).toBeNull();
    expect(playheadStepTarget(list, "c", 1)).toBeNull();
  });
  it("goes back to the last cue from the end of the list", () => {
    expect(playheadStepTarget(list, null, -1)?.id).toBe("c");
    expect(playheadStepTarget(list, null, 1)).toBeNull();
  });
  it("treats a Playhead inside a Group as on the Group", () => {
    expect(playheadStepTarget(list, "a2", 1)?.id).toBe("b");
  });
  it("does nothing on an empty list", () => {
    expect(playheadStepTarget([], null, -1)).toBeNull();
  });
});
