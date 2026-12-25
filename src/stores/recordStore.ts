// Record Cue Sequence state, mirrored from the backend's
// `sequence-recording` event (show/recorder.rs).

import { create } from "zustand";

interface RecordState {
  recording: boolean;
  /** GOs recorded so far. */
  count: number;
  apply: (recording: boolean, count: number | null) => void;
}

export const useRecordStore = create<RecordState>((set) => ({
  recording: false,
  count: 0,
  apply: (recording, count) => set({ recording, count: count ?? 0 }),
}));
