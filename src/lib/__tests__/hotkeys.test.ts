import { describe, expect, it } from "vitest";
import { comboFromEvent, isReservedCombo, normalizeCombo } from "../hotkeys";

const ev = (key: string, code: string, mods: Partial<Record<"alt" | "shift" | "ctrl" | "meta", boolean>> = {}) => ({
  key, code,
  altKey: !!mods.alt, shiftKey: !!mods.shift, ctrlKey: !!mods.ctrl, metaKey: !!mods.meta,
});

describe("hotkeys", () => {
  it("normalises letters, digits and function keys", () => {
    expect(comboFromEvent(ev("a", "KeyA"))).toBe("A");
    expect(comboFromEvent(ev("A", "KeyA", { shift: true }))).toBe("Shift+A");
    expect(comboFromEvent(ev("!", "Digit1", { shift: true }))).toBe("Shift+1");
    expect(comboFromEvent(ev("F1", "F1", { alt: true }))).toBe("Alt+F1");
  });

  it("never treats menu shortcuts or bare modifiers as hotkeys", () => {
    expect(comboFromEvent(ev("s", "KeyS", { ctrl: true }))).toBeNull();
    expect(comboFromEvent(ev("s", "KeyS", { meta: true }))).toBeNull();
    expect(comboFromEvent(ev("Shift", "ShiftLeft", { shift: true }))).toBeNull();
  });

  it("reserves the transport keys", () => {
    expect(isReservedCombo("Space")).toBe(true);
    expect(isReservedCombo("Escape")).toBe(true);
    expect(isReservedCombo("S")).toBe(true);
    expect(isReservedCombo("Shift+S")).toBe(false);
    expect(isReservedCombo("F1")).toBe(false);
  });

  it("canonicalises typed / imported combos", () => {
    expect(normalizeCombo("shift+alt+a")).toBe("Alt+Shift+A");
    expect(normalizeCombo("option+f2")).toBe("Alt+F2");
    expect(normalizeCombo("cmd+a")).toBeNull();
    expect(normalizeCombo("")).toBeNull();
  });
});
