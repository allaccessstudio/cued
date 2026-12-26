// Meter ballistics shared by the live cue meters: instant attack, smooth
// release, a peak-hold needle, and a clip light. Pure, so it can be tested.

/** Lowest dB the meter shows; quieter reads as empty. */
export const METER_FLOOR_DB = -60;
/** Release: dB per second the bar falls. */
export const RELEASE_DB_PER_S = 24;
/** How long the peak needle holds before falling (ms). */
export const HOLD_MS = 900;
/** How long the clip light stays on after a peak at or over 0 dBFS (ms). */
export const CLIP_MS = 2000;

/** Linear peak → dBFS (−Infinity for silence). */
export function peakDb(peak: number): number {
  return peak > 0 ? 20 * Math.log10(peak) : -Infinity;
}

/** dBFS → bar fraction 0…1 on the meter's scale (0 dBFS = full). */
export function dbFraction(db: number): number {
  if (!Number.isFinite(db)) return 0;
  return Math.min(Math.max((db - METER_FLOOR_DB) / -METER_FLOOR_DB, 0), 1);
}

export interface MeterChannel {
  /** Displayed level, dBFS. */
  db: number;
  /** Peak-hold needle, dBFS, and when it starts to fall. */
  holdDb: number;
  holdUntil: number;
  /** Clip light lit until this time. */
  clipUntil: number;
}

export const SILENT: MeterChannel = { db: -Infinity, holdDb: -Infinity, holdUntil: 0, clipUntil: 0 };

/** Advance one channel to `now` (ms), with `peak` (linear) read since the
 *  last step (`undefined`: nothing new). */
export function stepChannel(c: MeterChannel, peak: number | undefined, now: number, dtMs: number): MeterChannel {
  const fallen = Number.isFinite(c.db) ? c.db - (RELEASE_DB_PER_S * dtMs) / 1000 : c.db;
  const inDb = peak === undefined ? -Infinity : peakDb(peak);
  let db = Math.max(fallen, inDb);
  if (db < METER_FLOOR_DB) db = -Infinity;
  let { holdDb, holdUntil, clipUntil } = c;
  if (inDb >= holdDb || now >= holdUntil) {
    if (inDb >= holdDb) {
      holdDb = inDb;
      holdUntil = now + HOLD_MS;
    } else {
      holdDb = Math.max(db, holdDb - (RELEASE_DB_PER_S * dtMs) / 1000);
      if (holdDb < METER_FLOOR_DB) holdDb = -Infinity;
    }
  }
  if (peak !== undefined && peak >= 1) clipUntil = now + CLIP_MS;
  return { db, holdDb, holdUntil, clipUntil };
}
