import { describe, expect, it } from "vitest";
import { cleanNotes } from "../UpdateDialog";

describe("release notes in the update dialog", () => {
  it("drops tables and keeps link text", () => {
    const notes = [
      "**Cued 1.5.39** — show control",
      "> ⚠️ Rehearse first. See the [issue tracker](https://github.com/x/issues).",
      "",
      "### Downloads",
      "| Platform | File |",
      "|---|---|",
      "| Linux | `Cued.AppImage` |",
      "",
      "",
      "Use `sliderLevel 1`.",
    ].join("\r\n");
    expect(cleanNotes(notes)).toEqual([
      "**Cued 1.5.39** — show control",
      "⚠️ Rehearse first. See the issue tracker.",
      "",
      "### Downloads",
      "",
      "Use sliderLevel 1.",
    ]);
  });
});
