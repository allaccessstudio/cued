/**
 * Structural sharing for data that is re-fetched whole from the backend.
 *
 * After every GO, edit or state change the frontend re-reads the cue list.
 * Each read produces brand-new objects, so every memoised row re-rendered —
 * with a few thousand cues that made the standby display lag by up to a
 * second. `shareUnchanged` keeps the previous object for every value that is
 * deeply equal to the new one, so only rows that actually changed re-render.
 */

/** Deep equality for JSON-shaped values (objects, arrays, primitives). */
export function jsonEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) {
    return Number.isNaN(a) && Number.isNaN(b);
  }
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  if (Array.isArray(a)) {
    const bb = b as unknown[];
    if (a.length !== bb.length) return false;
    for (let i = 0; i < a.length; i++) if (!jsonEqual(a[i], bb[i])) return false;
    return true;
  }
  const ak = Object.keys(a as object);
  const bo = b as Record<string, unknown>;
  if (ak.length !== Object.keys(bo).length) return false;
  for (const k of ak) {
    if (!Object.prototype.hasOwnProperty.call(bo, k)) return false;
    if (!jsonEqual((a as Record<string, unknown>)[k], bo[k])) return false;
  }
  return true;
}

/**
 * Return `next`, reusing items of `prev` (matched by `id`) that are deeply
 * equal to their new version. If nothing changed at all, `prev` itself is
 * returned, so a store update is a no-op for subscribers.
 */
export function shareUnchanged<T extends { id: string }>(prev: readonly T[], next: T[]): T[] {
  if (prev.length === 0) return next;
  const old = new Map<string, T>();
  for (const item of prev) old.set(item.id, item);
  let allSame = prev.length === next.length;
  const out = next.map((item, i) => {
    const before = old.get(item.id);
    if (before !== undefined && jsonEqual(before, item)) {
      if (prev[i] !== before) allSame = false;
      return before;
    }
    allSame = false;
    return item;
  });
  return allSame ? (prev as T[]) : out;
}
