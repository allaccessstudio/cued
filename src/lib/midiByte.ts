// MIDI trigger byte fields (QLab 5.6): an empty or invalid entry means "any"
// rather than 0, so clearing a field can't quietly start matching note 0.

/** A typed byte: its value (clamped to `min…max`), or `null` for "any"
 *  (empty, not a whole number). */
export function parseMidiByte(raw: string, min: number, max: number): number | null {
  const t = raw.trim();
  if (!/^-?\d+$/.test(t)) return null;
  return Math.min(max, Math.max(min, parseInt(t, 10)));
}
