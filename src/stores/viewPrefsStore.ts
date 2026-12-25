// Per-machine view toggles that aren't workspace settings (kept in
// localStorage, like QLab keeps Tools-menu toggles per app).

import { create } from "zustand";

const KEY = "cued.view.highlightRelated";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "on";
  } catch {
    return false;
  }
}

interface ViewPrefs {
  /** QLab's Tools → "Highlight related cues". */
  highlightRelated: boolean;
  setHighlightRelated: (on: boolean) => void;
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
}));
