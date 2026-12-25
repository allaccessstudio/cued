// Per-machine view toggles that aren't workspace settings (kept in
// localStorage, like QLab keeps Tools-menu toggles per app).

import { create } from "zustand";

const KEY = "cued.view.highlightRelated";
const LAYOUT_KEY = "cued.view.layout";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return false;
  }
}

/** Main-window layout: "modern" (Standby sidebar, the default) or "classic" (Standby across the top). */
export type Layout = "modern" | "classic";

function readLayout(): Layout {
  try {
    return localStorage.getItem(LAYOUT_KEY) === "classic" ? "classic" : "modern";
  } catch {
    return "modern";
  }
}

interface ViewPrefs {
  /** QLab's Tools → "Highlight related cues". */
  highlightRelated: boolean;
  setHighlightRelated: (on: boolean) => void;
  layout: Layout;
  setLayout: (layout: Layout) => void;
}

export const useViewPrefsStore = create<ViewPrefs>((set) => ({
  highlightRelated: read(),
  setHighlightRelated: (on) => {
    try {
      localStorage.setItem(KEY, on ? "on" : "off");
    } catch {
      /* storage unavailable: lasts this session */
    }
    set({ highlightRelated: on });
  },
  layout: readLayout(),
  setLayout: (layout) => {
    try {
      localStorage.setItem(LAYOUT_KEY, layout);
    } catch {
      /* storage unavailable: lasts this session */
    }
    set({ layout });
  },
}));
