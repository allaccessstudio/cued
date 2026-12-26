// What is wrong with a cue, in words — the reason behind the list's warning
// triangle, the footer's "N problems" and the Inspector's notice.

import type { CueSummary } from "./types";

/** The cue's problem in a short sentence, or null when it has none. */
export function problemText(c: CueSummary): string | null {
  if (c.is_broken) {
    const file = c.file_path ? c.file_path.split(/[\\/]/).pop() : null;
    return file ? `Media file missing: ${file}` : "Media file missing";
  }
  if (c.is_warning) return c.warning_message ?? "Needs attention";
  return null;
}
