// UI zoom (#9): Ctrl/Cmd + mouse wheel and Ctrl/Cmd + "+" / "-" / "0" scale the
// whole interface, on every OS.
//
// Tauri's own `zoomHotkeysEnabled` only covers the keys (and only natively on
// Windows — Linux/macOS get a key polyfill with no wheel support), so it is
// turned off in tauri.conf.json and this module owns zoom everywhere, with one
// level per window that survives restarts.

import { getCurrentWebview } from "@tauri-apps/api/webview";

/** Steps a browser uses — familiar, and they land on round percentages. */
export const ZOOM_STEPS = [0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3];

/** Next zoom step from `current` in `direction` (+1 bigger, -1 smaller). */
export function stepZoom(current: number, direction: 1 | -1): number {
  if (direction > 0) {
    return ZOOM_STEPS.find((s) => s > current + 1e-3) ?? ZOOM_STEPS[ZOOM_STEPS.length - 1];
  }
  for (let i = ZOOM_STEPS.length - 1; i >= 0; i--) {
    if (ZOOM_STEPS[i] < current - 1e-3) return ZOOM_STEPS[i];
  }
  return ZOOM_STEPS[0];
}

/** Clamp a stored value back into the supported range (bad storage → 1). */
export function sanitizeZoom(value: unknown): number {
  const n = typeof value === "string" ? parseFloat(value) : typeof value === "number" ? value : NaN;
  if (!Number.isFinite(n)) return 1;
  return Math.min(ZOOM_STEPS[ZOOM_STEPS.length - 1], Math.max(ZOOM_STEPS[0], n));
}

function readStored(key: string): number {
  try {
    return sanitizeZoom(localStorage.getItem(key));
  } catch {
    return 1;
  }
}

function store(key: string, value: number) {
  try {
    localStorage.setItem(key, String(value));
  } catch {
    /* storage unavailable — zoom still applies for this session */
  }
}

/**
 * Install wheel + key zoom handlers for this window. Returns an uninstaller.
 * `windowLabel` keys the stored level so each window remembers its own.
 */
export function installUiZoom(windowLabel: string): () => void {
  const key = `cued.uiZoom.${windowLabel}`;
  let level = readStored(key);
  let wheelAccum = 0;

  const apply = (next: number) => {
    level = sanitizeZoom(next);
    store(key, level);
    getCurrentWebview().setZoom(level).catch((e) => console.warn("UI zoom failed:", e));
  };

  // Restore the saved level on startup.
  if (level !== 1) apply(level);

  const onWheel = (e: WheelEvent) => {
    // A canvas that handles its own wheel (waveform / timeline zoom) already
    // called preventDefault — leave that gesture alone.
    if (!(e.ctrlKey || e.metaKey) || e.defaultPrevented) return;
    e.preventDefault();
    // Trackpads send many small deltas; step once per ~100 px of travel.
    wheelAccum += e.deltaY;
    if (Math.abs(wheelAccum) < 50) return;
    const dir: 1 | -1 = wheelAccum < 0 ? 1 : -1;
    wheelAccum = 0;
    apply(stepZoom(level, dir));
  };

  const onKey = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    if (e.key === "=" || e.key === "+" || e.code === "NumpadAdd") {
      e.preventDefault();
      apply(stepZoom(level, 1));
    } else if (e.key === "-" || e.key === "_" || e.code === "NumpadSubtract") {
      e.preventDefault();
      apply(stepZoom(level, -1));
    } else if (e.key === "0" || e.code === "Numpad0") {
      e.preventDefault();
      apply(1);
    }
  };

  // Bubble phase for the wheel so element handlers run first; passive:false
  // so preventDefault stops the page from scrolling while zooming.
  window.addEventListener("wheel", onWheel, { passive: false });
  window.addEventListener("keydown", onKey);
  return () => {
    window.removeEventListener("wheel", onWheel);
    window.removeEventListener("keydown", onKey);
  };
}
