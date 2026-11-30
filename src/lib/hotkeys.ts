// Per-cue hotkey triggers (QLab "Hotkey" trigger).
//
// A combo is written "Mod+Mod+Key" with modifiers in a fixed order
// (Alt, Shift) and the key normalised so it does not depend on Shift or the
// keyboard layout's shifted symbols: letters upper-case, digits from the
// physical key, function keys by name.  Cmd/Ctrl combos are never hotkeys —
// they belong to the menus — and the transport keys stay reserved so a cue
// can never steal GO or Panic.

/** Modifier order used in every stored combo. */
const MOD_ORDER = ["Alt", "Shift"] as const;

/** Keys the app itself uses without a modifier (see useKeyboardShortcuts). */
const RESERVED = new Set([
  " ", "Space", "Escape", "Enter", "Tab", "Backspace", "Delete",
  "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight",
  "S", "P", "[", "]", "F5", "F9",
]);

/** Keys that are only modifiers — pressing one alone is not a combo yet. */
const MODIFIER_KEYS = new Set(["Shift", "Alt", "Control", "Meta", "AltGraph", "CapsLock", "Fn"]);

interface KeyLike {
  key: string;
  code?: string;
  altKey: boolean;
  shiftKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
}

/** The base key of an event, independent of Shift and layout symbols. */
function baseKey(e: KeyLike): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const code = e.code ?? "";
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^Numpad\d$/.test(code)) return "Num" + code.slice(6);
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (e.key === " ") return "Space";
  if (e.key.length === 1) return e.key.toUpperCase();
  return e.key; // F1…F24, Home, PageUp, …
}

/**
 * The combo string for a keyboard event, or `null` when the event can never
 * be a hotkey (a bare modifier, or a Cmd/Ctrl menu shortcut).
 */
export function comboFromEvent(e: KeyLike): string | null {
  if (e.ctrlKey || e.metaKey) return null;
  const key = baseKey(e);
  if (!key) return null;
  const mods: string[] = [];
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  return [...mods, key].join("+");
}

/** Canonical form of a combo typed or imported from elsewhere ("shift+a"). */
export function normalizeCombo(combo: string): string | null {
  const parts = combo.split("+").map((p) => p.trim()).filter(Boolean);
  if (parts.length === 0) return null;
  const rawKey = parts[parts.length - 1];
  const mods = new Set(parts.slice(0, -1).map((m) => m.toLowerCase()));
  if (mods.has("ctrl") || mods.has("control") || mods.has("cmd") || mods.has("meta") || mods.has("command")) {
    return null;
  }
  const key = rawKey.length === 1 || /^f\d{1,2}$/i.test(rawKey) ? rawKey.toUpperCase() : rawKey;
  const ordered = MOD_ORDER.filter((m) => mods.has(m.toLowerCase()) || (m === "Alt" && mods.has("option")));
  return [...ordered, key].join("+");
}

/** Whether a combo would shadow one of the app's own unmodified shortcuts. */
export function isReservedCombo(combo: string): boolean {
  return !combo.includes("+") && RESERVED.has(combo);
}

/** Human-readable label for a combo (macOS shows ⌥ ⇧). */
export function comboLabel(combo: string, mac = navigator.platform.toLowerCase().includes("mac")): string {
  if (!mac) return combo;
  return combo.replace("Alt+", "⌥").replace("Shift+", "⇧");
}
