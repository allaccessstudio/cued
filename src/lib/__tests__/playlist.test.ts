import { describe, expect, it } from "vitest";
import { computePlaylistNextIds } from "../playlist";
import type { CueSummary } from "../types";

const child = (id: string, extra: Partial<CueSummary> = {}) =>
  ({ id, cue_type: "audio", state: "standby", is_disabled: false, ...extra }) as CueSummary;
const playlist = (active: string, loop: boolean, kids: CueSummary[], state = "running") =>
  ({
    id: "g", cue_type: "group", group_mode: "playlist", state, playlist_loop: loop,
    active_child_id: active, children: kids, is_disabled: false,
  }) as unknown as CueSummary;

describe("computePlaylistNextIds", () => {
  const kids = [child("a"), child("b"), child("c")];
  it("marks the child after the playing one", () => {
    expect([...computePlaylistNextIds([playlist("a", false, kids)])]).toEqual(["b"]);
  });
  it("skips disabled children", () => {
    const k = [child("a"), child("b", { is_disabled: true }), child("c")];
    expect([...computePlaylistNextIds([playlist("a", false, k)])]).toEqual(["c"]);
  });
  it("wraps only when the playlist loops", () => {
    expect([...computePlaylistNextIds([playlist("c", false, kids)])]).toEqual([]);
    expect([...computePlaylistNextIds([playlist("c", true, kids)])]).toEqual(["a"]);
  });
  it("shows nothing while the playlist is stopped, or for other group modes", () => {
    expect(computePlaylistNextIds([playlist("a", false, kids, "standby")]).size).toBe(0);
    const seq = { ...playlist("a", false, kids), group_mode: "sequential" } as CueSummary;
    expect(computePlaylistNextIds([seq]).size).toBe(0);
  });
});
