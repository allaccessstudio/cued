// Override Controls state (QLab's Window → Override Controls). The backend
// owns the switches (engine/overrides.rs); this mirrors them for the panel
// and the warning banner, updated from `overrides-changed`.

import { create } from "zustand";
import { getOverrides, setOverride as setOverrideCmd } from "../lib/commands";
import type { OverrideChannel, OverrideState } from "../lib/types";

interface OverrideStore {
  overrides: OverrideState[];
  panelOpen: boolean;
  load: () => Promise<void>;
  apply: (states: OverrideState[]) => void;
  set: (channel: OverrideChannel, enabled: boolean) => Promise<void>;
  setPanelOpen: (open: boolean) => void;
}

export const useOverrideStore = create<OverrideStore>((set) => ({
  overrides: [],
  panelOpen: false,
  load: async () => {
    try {
      set({ overrides: await getOverrides() });
    } catch {
      /* not in Tauri (tests / browser dev) */
    }
  },
  apply: (overrides) => set({ overrides }),
  set: async (channel, enabled) => {
    // Optimistic, so the switch moves at once; the event confirms it.
    set((s) => ({
      overrides: s.overrides.map((o) => (o.channel === channel ? { ...o, enabled } : o)),
    }));
    await setOverrideCmd(channel, enabled).catch(console.error);
  },
  setPanelOpen: (panelOpen) => set({ panelOpen }),
}));

/** Display names, QLab's wording. */
export const OVERRIDE_LABELS: Record<OverrideChannel, string> = {
  midi_in: "MIDI input",
  osc_in: "OSC input",
  timecode_in: "Timecode input",
  midi_out: "MIDI output",
  network_out: "Network output",
  light_out: "Light output",
  timecode_out: "Timecode output",
};

/** What each switch covers, for the panel. */
export const OVERRIDE_HINTS: Record<OverrideChannel, string> = {
  midi_in: "MIDI triggers, MSC and MMC",
  osc_in: "OSC commands from consoles and apps",
  timecode_in: "Cues fired by incoming timecode",
  midi_out: "MIDI Cues and MIDI File Cues",
  network_out: "Network Cues: OSC, UDP, TCP, PJLink",
  light_out: "Light Cues: Art-Net and sACN",
  timecode_out: "Timecode Cues: MTC and LTC",
};
