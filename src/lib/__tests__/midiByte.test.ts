import { describe, expect, it } from "vitest";
import { parseMidiByte } from "../midiByte";

describe("parseMidiByte", () => {
  it("reads whole numbers and clamps them", () => {
    expect(parseMidiByte("60", 0, 127)).toBe(60);
    expect(parseMidiByte(" 7 ", 0, 127)).toBe(7);
    expect(parseMidiByte("200", 0, 127)).toBe(127);
    expect(parseMidiByte("-3", 0, 16)).toBe(0);
  });
  it("treats empty or invalid entries as any", () => {
    for (const raw of ["", "  ", "abc", "6.5", "any", "1e2"]) expect(parseMidiByte(raw, 0, 127)).toBeNull();
  });
});
