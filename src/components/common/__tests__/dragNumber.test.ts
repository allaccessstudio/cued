import { describe, expect, it } from "vitest";
import { isPartialNumber, shownWhileTyping } from "../DragNumber";

describe("DragNumber typing", () => {
  it("recognises half-typed numbers", () => {
    for (const t of ["-", "", "1.", "-0.", ".", "-12."]) expect(isPartialNumber(t)).toBe(true);
    for (const t of ["-6", "0", "12.5", "abc"]) expect(isPartialNumber(t)).toBe(false);
  });

  it("keeps the user's text while it means the same number", () => {
    // The caller parsed "-" as 0: keep showing "-" so "-6" can be typed.
    expect(shownWhileTyping("-", "0")).toBe("-");
    expect(shownWhileTyping("1.", "1")).toBe("1.");
    expect(shownWhileTyping("-6", "-6")).toBe("-6");
    expect(shownWhileTyping("06", "6")).toBe("06");
  });

  it("shows the caller's value when it changed the number", () => {
    expect(shownWhileTyping("200", "127")).toBe("127"); // clamped
    expect(shownWhileTyping("abc", "0")).toBe("0");
  });
});
