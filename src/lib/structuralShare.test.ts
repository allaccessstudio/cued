import { describe, expect, it } from "vitest";
import { jsonEqual, shareUnchanged } from "./structuralShare";

describe("jsonEqual", () => {
  it("compares JSON-shaped values deeply", () => {
    expect(jsonEqual({ a: [1, { b: null }] }, { a: [1, { b: null }] })).toBe(true);
    expect(jsonEqual({ a: 1 }, { a: 1, b: undefined })).toBe(false);
    expect(jsonEqual([1, 2], [2, 1])).toBe(false);
    expect(jsonEqual({ a: [] }, { a: {} })).toBe(false);
    expect(jsonEqual(null, {})).toBe(false);
    expect(jsonEqual("1", 1)).toBe(false);
  });
});

describe("shareUnchanged", () => {
  const cue = (id: string, state = "idle", children?: unknown[]) => ({ id, state, children });

  it("keeps unchanged items by identity and replaces changed ones", () => {
    const prev = [cue("a"), cue("b"), cue("c")];
    const next = [cue("a"), cue("b", "running"), cue("c")];
    const out = shareUnchanged(prev, next);
    expect(out[0]).toBe(prev[0]);
    expect(out[1]).toBe(next[1]);
    expect(out[2]).toBe(prev[2]);
    expect(out).not.toBe(prev);
  });

  it("returns the previous array when nothing changed", () => {
    const prev = [cue("a"), cue("b", "idle", [cue("b1")])];
    const next = [cue("a"), cue("b", "idle", [cue("b1")])];
    expect(shareUnchanged(prev, next)).toBe(prev);
  });

  it("notices reordering, additions and removals", () => {
    const prev = [cue("a"), cue("b")];
    const reordered = shareUnchanged(prev, [cue("b"), cue("a")]);
    expect(reordered).not.toBe(prev);
    expect(reordered[0]).toBe(prev[1]);
    expect(shareUnchanged(prev, [cue("a")])).not.toBe(prev);
    expect(shareUnchanged(prev, [cue("a"), cue("b"), cue("c")])).toHaveLength(3);
  });

  it("a change inside a group's children replaces the group", () => {
    const prev = [cue("g", "idle", [cue("x")])];
    const out = shareUnchanged(prev, [cue("g", "idle", [cue("x", "running")])]);
    expect(out[0]).not.toBe(prev[0]);
  });
});
