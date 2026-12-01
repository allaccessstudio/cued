// The one audition playing now (Audition plays one cue at a time, like
// pressing play on a preview). Tiny external store shared by the context menu
// and the pill.
import { useSyncExternalStore } from "react";
import { auditionCue, stopPreview } from "../../lib/commands";

export interface Audition { cueId: string; label: string; voiceId: string }

let current: Audition | null = null;
let error: string | null = null;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export function useAudition(): { current: Audition | null; error: string | null } {
  const c = useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => current);
  const e = useSyncExternalStore((l) => { listeners.add(l); return () => listeners.delete(l); }, () => error);
  return { current: c, error: e };
}

let endTimer: ReturnType<typeof setTimeout> | null = null;

export async function startAudition(cueId: string, label: string, durationMs?: number | null) {
  await stopAudition();
  try {
    const voiceId = await auditionCue(cueId);
    current = { cueId, label, voiceId };
    error = null;
    // The voice ends by itself; drop the pill when it does.
    if (durationMs && durationMs > 0) {
      endTimer = setTimeout(() => {
        if (current?.voiceId === voiceId) { current = null; emit(); }
      }, durationMs + 250);
    }
  } catch (e) {
    error = String(e);
  }
  emit();
}

export async function stopAudition() {
  if (endTimer) { clearTimeout(endTimer); endTimer = null; }
  const c = current;
  current = null;
  error = null;
  emit();
  if (c) await stopPreview(c.voiceId).catch(() => {});
}

export function dismissAuditionError() {
  error = null;
  emit();
}
