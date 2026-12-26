// Move the Playhead one cue up or down the active Cue List (⌘↑ / ⌘↓,
// View → Move Playhead, ↑ / ↓ in Show mode).

import { useWorkspaceStore } from "../stores/workspaceStore";
import { setPlayhead } from "./commands";
import type { CueSummary } from "./types";

function contains(c: CueSummary, id: string): boolean {
  return c.id === id || (c.children ?? []).some((k) => contains(k, id));
}

/** Which top-level cue `step` moves to, or null to stay put.
 *  At the end of the list (no Playhead) "previous" is the last cue; a Playhead
 *  inside a Group counts as being on that Group. */
export function playheadStepTarget(cues: CueSummary[], playheadId: string | null, dir: 1 | -1): CueSummary | null {
  if (cues.length === 0) return null;
  const idx = playheadId ? cues.findIndex((c) => contains(c, playheadId)) : -1;
  if (idx < 0) return dir < 0 ? cues[cues.length - 1] : null;
  const next = idx + dir;
  if (next < 0 || next >= cues.length) return null;
  return cues[next];
}

/** Move the Playhead; resolves once the backend has it. */
export async function stepPlayhead(dir: 1 | -1): Promise<void> {
  const { cues, playheadCueId } = useWorkspaceStore.getState();
  const target = playheadStepTarget(cues, playheadCueId, dir);
  if (target) await setPlayhead(target.id).catch(console.error);
}
