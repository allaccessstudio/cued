import { describe, expect, it, vi } from "vitest";
vi.mock("../../../lib/commands", () => ({ updateCues: vi.fn() }));
import { replaceAll } from "../FindReplaceDialog";

describe("find and replace", () => {
  it("replaces every match, case-insensitively by default", () => {
    expect(replaceAll("Scene 1 / scene 2", "scene", "Act", false)).toBe("Act 1 / Act 2");
  });
  it("respects match case and treats the search as plain text", () => {
    expect(replaceAll("Scene 1 / scene 2", "scene", "Act", true)).toBe("Scene 1 / Act 2");
    expect(replaceAll("a.b.c", ".", "-", true)).toBe("a-b-c");
    expect(replaceAll("cost $5", "$5", "$6", true)).toBe("cost $6");
  });
});
