import { describe, expect, it } from "vitest";
import { applyGangedEdit, setGang } from "../gangs";

describe("ganged matrix columns", () => {
  const m = [[0, -6, -10, 0], [-60, 0, 0, -3]];
  it("moves the other ganged columns of the row by the same amount", () => {
    const { matrix, changed } = applyGangedEdit(m, ["A", "A", "", "A"], 0, 0, -4);
    expect(matrix[0]).toEqual([-4, -10, -10, -4]);
    expect(matrix[1]).toEqual(m[1]);
    expect(changed).toEqual([[0, 0, -4], [0, 1, -10], [0, 3, -4]]);
  });
  it("leaves other gangs and ungrouped columns alone and clamps", () => {
    const { matrix } = applyGangedEdit(m, ["A", "B", "B", ""], 1, 1, 10);
    expect(matrix[1]).toEqual([-60, 10, 10, -3]);
    expect(applyGangedEdit([[0, -60]], ["A", "A"], 0, 0, 6).matrix[0]).toEqual([6, -60]);
    const up = applyGangedEdit([[10, 0]], ["A", "a"], 0, 1, 6).matrix;
    expect(up[0]).toEqual([12, 6]);
  });
  it("without gangs only the edited cell changes", () => {
    expect(applyGangedEdit(m, [], 0, 2, -1).matrix[0]).toEqual([0, -6, -1, 0]);
  });
  it("normalises gang letters", () => {
    expect(setGang([], 2, "b", 4)).toEqual(["", "", "B"]);
    expect(setGang(["A", "", "B"], 2, "", 4)).toEqual(["A"]);
    expect(setGang(["A"], 1, "1", 2)).toEqual(["A"]);
  });
});
