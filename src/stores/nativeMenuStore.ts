// Menus that components still define in React (Edit, Action) publish their
// items here; App folds them into the native menu bar and routes clicks back
// to each item's own onClick (see MenuBarMenu, useNativeMenu).

import { create } from "zustand";
import type { MenuBarItem } from "../components/MenuBar/MenuBarMenu";

interface NativeMenuState {
  sections: Record<string, MenuBarItem[]>;
  setSection: (label: string, items: MenuBarItem[]) => void;
}

/** What the native menu shows of an item (labels, state) — not its handler. */
function signature(items: MenuBarItem[]): string {
  return items
    .map((i) => (i.type === "separator" ? "-" : `${i.label}|${i.disabled ? 0 : 1}|${i.checked ?? ""}`))
    .join("\n");
}

const latest: Record<string, MenuBarItem[]> = {};

export const useNativeMenuStore = create<NativeMenuState>((set, get) => ({
  sections: {},
  setSection: (label, items) => {
    // Keep the newest handlers for clicks, but only re-render (and touch the
    // native menu) when something visible changed.
    latest[label] = items;
    const prev = get().sections[label];
    if (prev && signature(prev) === signature(items)) return;
    set((s) => ({ sections: { ...s.sections, [label]: items } }));
  },
}));

/** Run the newest onClick of the item labelled `itemLabel` in section `section`. */
export function clickSectionItem(section: string, itemLabel: string) {
  const item = (latest[section] ?? []).find((i) => i.type === "item" && i.label === itemLabel);
  if (item && item.type === "item" && !item.disabled) item.onClick();
}
