import type { CueSummary } from "./types";

/** For each running Playlist group, the child it plays after the current
 *  one: the next armed child, wrapping to the first when the playlist loops
 *  (QLab 5.5 shows the same). */
export function computePlaylistNextIds(cues: CueSummary[]): Set<string> {
  const result = new Set<string>();
  for (const cue of cues) {
    const kids = cue.children ?? [];
    if (cue.cue_type === "group" && cue.group_mode === "playlist" && cue.state === "running" && cue.active_child_id) {
      const at = kids.findIndex((c) => c.id === cue.active_child_id);
      if (at >= 0) {
        for (let step = 1; step < kids.length; step++) {
          const i = at + step;
          if (i >= kids.length && !cue.playlist_loop) break;
          const next = kids[i % kids.length];
          if (!next.is_disabled) {
            result.add(next.id);
            break;
          }
        }
      }
    }
    if (kids.length) computePlaylistNextIds(kids).forEach((id) => result.add(id));
  }
  return result;
}
