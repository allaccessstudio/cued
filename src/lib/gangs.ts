// Ganged level-matrix columns (QLab gangs): columns that share a letter move
// together, by the same number of dB, when one of their crosspoints changes.

export const SILENT_DB = -60;
export const MAX_DB = 12;

/** Set `matrix[input][output]` to `db` and move the other columns of that
 *  row in the same gang by the same amount. Returns the new matrix and the
 *  cells that changed (for live updates). */
export function applyGangedEdit(
  matrix: number[][],
  gangs: string[],
  input: number,
  output: number,
  db: number,
): { matrix: number[][]; changed: [number, number, number][] } {
  const next = matrix.map((r) => [...r]);
  const row = next[input];
  if (!row || output >= row.length || !Number.isFinite(db)) return { matrix: next, changed: [] };
  const clamp = (v: number) => Math.min(MAX_DB, Math.max(SILENT_DB, v));
  const old = row[output];
  const target = clamp(db);
  const delta = target - old;
  row[output] = target;
  const changed: [number, number, number][] = [[input, output, target]];
  const gang = gangOf(gangs, output);
  if (gang && delta !== 0) {
    for (let c = 0; c < row.length; c++) {
      // A silent crosspoint stays silent, as an -inf fader does in a gang.
      if (c === output || gangOf(gangs, c) !== gang || row[c] <= SILENT_DB) continue;
      const v = clamp(row[c] + delta);
      if (v !== row[c]) {
        row[c] = v;
        changed.push([input, c, v]);
      }
    }
  }
  return { matrix: next, changed };
}

/** The gang letter of a column ("" = none), normalised to one capital. */
export function gangOf(gangs: string[], column: number): string {
  return normaliseGang(gangs[column] ?? "");
}

export function normaliseGang(s: string): string {
  const ch = s.trim().slice(-1).toUpperCase();
  return /^[A-Z]$/.test(ch) ? ch : "";
}

/** Gangs padded/trimmed to `columns`, trailing blanks dropped. */
export function setGang(gangs: string[], column: number, letter: string, columns: number): string[] {
  const out = Array.from({ length: columns }, (_, c) => gangOf(gangs, c));
  out[column] = normaliseGang(letter);
  while (out.length && out[out.length - 1] === "") out.pop();
  return out;
}
