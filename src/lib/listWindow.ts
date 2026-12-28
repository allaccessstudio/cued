// Windowing math for long lists (the cue list): each row's top, from the
// heights of rows already rendered and an estimate for the rest.

/** Tops of every row, plus the total height at the end (`length + 1`). */
export function rowTops(ids: readonly string[], known: ReadonlyMap<string, number>, fallback: number): Float64Array {
  let sum = 0;
  for (const h of known.values()) sum += h;
  const avg = known.size ? sum / known.size : fallback;
  const tops = new Float64Array(ids.length + 1);
  for (let i = 0; i < ids.length; i++) tops[i + 1] = tops[i] + (known.get(ids[i]) ?? avg);
  return tops;
}

/** Index of the first row whose bottom is below `y` (`length` past the end). */
export function rowAt(tops: Float64Array, y: number): number {
  let lo = 0, hi = tops.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (tops[mid + 1] <= y) lo = mid + 1; else hi = mid;
  }
  return lo;
}
