import { describe, expect, it } from "vitest";
import { namesOnCue, peerColor } from "./presenceStore";

describe("presence", () => {
  it("lists who is on a cue", () => {
    const peers = [
      { name: "FOH", cue: "a" },
      { name: "Sam", cue: "a" },
      { name: "Ana", cue: null },
    ];
    expect(namesOnCue(peers, "a")).toBe("FOH, Sam");
    expect(namesOnCue(peers, "b")).toBe("");
  });
  it("gives each name a stable colour", () => {
    expect(peerColor("Sam")).toBe(peerColor("Sam"));
  });
});
