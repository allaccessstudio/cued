// Paste Cue Properties: copy a cue (Ctrl+C), select others, and paste only
// the groups of properties you pick — timing, colour, levels, fades… Only keys
// that the target cue type actually has are written, so pasting an Audio
// cue's levels onto a Memo does nothing rather than corrupting it.

import { getCue, updateCues, type CueEdit } from "./commands";

/** The cue last copied with Copy (full JSON), for Paste Cue Properties. */
let copied: Record<string, unknown> | null = null;

export function rememberCopiedCue(json: Record<string, unknown> | null) {
  copied = json;
}
export function copiedCue() {
  return copied;
}

/** A pasteable group of properties. */
export interface PropertyGroup {
  id: string;
  label: string;
  keys: string[];
  /** Only between cues of these types (when a key means different things
   *  on different cue types, like a Fade cue's `geometry`). */
  types?: string[];
  /** Never for these cue types. */
  notTypes?: string[];
}

function typeOf(cue: Record<string, unknown>): string {
  return String(cue.cue_type ?? cue.type ?? "");
}

function groupFits(g: PropertyGroup, cue: Record<string, unknown>): boolean {
  const t = typeOf(cue);
  return (!g.types || g.types.includes(t)) && !(g.notTypes ?? []).includes(t);
}

export const PROPERTY_GROUPS: PropertyGroup[] = [
  { id: "timing", label: "Pre-wait, post-wait and continue mode", keys: ["pre_wait_ms", "post_wait_ms", "continue_mode"] },
  { id: "color", label: "Colour", keys: ["color"] },
  { id: "notes", label: "Notes", keys: ["notes"] },
  { id: "levels", label: "Level, pan and level matrix", keys: ["volume_db", "pan", "level_matrix", "level_gangs"] },
  { id: "fades", label: "Fade in / out and curves", keys: ["fade_in_ms", "fade_out_ms", "fade_in_curve", "fade_out_curve", "video_fade_in_ms", "video_fade_out_ms", "video_fade_in_curve", "video_fade_out_curve"] },
  { id: "time", label: "Start / end time, rate and loops", keys: ["start_time_ms", "end_time_ms", "rate", "loop_count", "slices"] },
  { id: "output", label: "Output patch / output", keys: ["output_patch_id", "output_id"] },
  { id: "stage", label: "Picture geometry, layer style and effects", keys: ["geometry", "layer_style", "hold_last_frame"], notTypes: ["fade"] },
  // QLab 5.6: paste a fade path (its points, smoothing, looping) between Fade cues.
  { id: "fadepath", label: "Geometry fade / fade path", keys: ["geometry"], types: ["fade"] },
  { id: "textlook", label: "Text font, colour, outline and shadow", keys: ["font", "font_size", "text_color", "look", "position"] },
];

/** Groups the copied cue has at least one property of. */
export function availableGroups(source: Record<string, unknown>): PropertyGroup[] {
  return PROPERTY_GROUPS.filter((g) => groupFits(g, source) && g.keys.some((k) => k in source));
}

/** Properties to write onto `target` for the chosen groups. */
export function patchFor(
  source: Record<string, unknown>,
  target: Record<string, unknown>,
  groupIds: string[],
): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const g of PROPERTY_GROUPS) {
    if (!groupIds.includes(g.id) || !groupFits(g, source) || !groupFits(g, target)) continue;
    for (const k of g.keys) {
      if (k in source && k in target) out[k] = source[k];
    }
  }
  return out;
}

/** Apply the chosen groups to every target cue as one undoable edit. Returns
 *  how many cues changed. */
export async function pasteProperties(targetIds: string[], groupIds: string[]): Promise<number> {
  if (!copied) return 0;
  const source = copied;
  const edits: CueEdit[] = [];
  for (const id of targetIds) {
    if (id === source.id) continue;
    const target = (await getCue(id)) as unknown as Record<string, unknown>;
    const properties = patchFor(source, target, groupIds);
    if (Object.keys(properties).length > 0) edits.push({ cue_id: id, properties: properties as CueEdit["properties"] });
  }
  if (edits.length > 0) await updateCues(edits);
  return edits.length;
}
