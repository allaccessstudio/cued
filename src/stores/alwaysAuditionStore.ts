// Tools → Always Audition: every cue's sound on the audition output instead
// of the show's (engine/audition.rs). Mirrors the backend switch, updated
// from `always-audition-changed`.

import { create } from "zustand";
import { getAlwaysAudition, setAlwaysAudition as setCmd } from "../lib/commands";

interface AlwaysAuditionStore {
  on: boolean;
  error: string | null;
  load: () => Promise<void>;
  apply: (on: boolean) => void;
  set: (on: boolean) => Promise<void>;
  clearError: () => void;
}

export const useAlwaysAuditionStore = create<AlwaysAuditionStore>((set) => ({
  on: false,
  error: null,
  load: async () => {
    try { set({ on: (await getAlwaysAudition()).on }); } catch { /* not in Tauri */ }
  },
  apply: (on) => set({ on }),
  set: async (on) => {
    try {
      const now = await setCmd(on);
      set({ on: now.on, error: null });
    } catch (e) {
      set({ error: String(e) });
    }
  },
  clearError: () => set({ error: null }),
}));
