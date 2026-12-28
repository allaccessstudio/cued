// Zustand store: workspace data, cue list, selection, and playhead.

import { create } from "zustand";
import { shareUnchanged } from "../lib/structuralShare";
import type { CueId, CueListSummary, CueSummary, CueValidation, DisplayPreferences, GeneralPreferences, HealthAlert, VideoOutputInfo, WorkspaceInfo } from "../lib/types";
import { DEFAULT_DISPLAY_PREFS, DEFAULT_GENERAL_PREFS } from "../lib/types";
import { checkWorkspace, getAllCues, getCueLists, getHealthAlerts, getPlayhead, getPreferences, getWorkspaceInfo, listVideoOutputs, listFlaggedCues } from "../lib/commands";

interface WorkspaceState {
  cues: CueSummary[];
  cueLists: CueListSummary[];
  /** Flagged cues in the active list (QLab's yellow flag). */
  flaggedIds: Set<string>;
  activeCueListId: string | null;
  selectedCueId: CueId | null;
  /** All cues currently highlighted (multi-selection). Always includes selectedCueId when non-null. */
  selectedCueIds: CueId[];
  playheadCueId: CueId | null;
  workspaceInfo: WorkspaceInfo | null;
  generalPrefs: GeneralPreferences;
  displayPrefs: DisplayPreferences;
  /** Latest preflight results (one entry per cue with problems). */
  validation: CueValidation[];
  /** IDs of cues with at least one error-severity problem (drives the row badge). */
  brokenCueIds: Set<CueId>;
  /** Active runtime health alerts (device/network faults) shown in the banner. */
  healthAlerts: HealthAlert[];
  /** Video outputs of the show: the main output first, then the extras. */
  videoOutputs: VideoOutputInfo[];

  // Actions
  refreshCues: () => Promise<void>;
  refreshValidation: () => Promise<void>;
  refreshHealth: () => Promise<void>;
  refreshVideoOutputs: () => Promise<void>;
  refreshCueLists: () => Promise<void>;
  setCueLists: (lists: CueListSummary[], activeId: string) => void;
  refreshWorkspaceInfo: () => Promise<void>;
  setSelectedCueId: (id: CueId | null) => void;
  setSelectedCueIds: (ids: CueId[]) => void;
  setPlayheadCueId: (id: CueId | null) => void;
  updateCueState: (cueId: CueId, state: CueSummary["state"]) => void;
  /** GO carried the Playhead off the end of the list (so every cue has been
   *  played). False for a list that has never run. */
  playheadPastEnd: boolean;
  loadGeneralPrefs: () => Promise<void>;
  setGeneralPrefs: (p: GeneralPreferences) => void;
  loadDisplayPrefs: () => Promise<void>;
  setDisplayPrefs: (p: DisplayPreferences) => void;
}

// State changes from `cue-state-changed`, numbered as they arrive. A refresh
// that was asked for before a change must not undo it: right after GO the
// frontend reloads the list, and a cue that finishes at once (an empty Group,
// a Memo) would otherwise come back as "running" from the older snapshot and
// stay that way.
let stateSeq = 0;
const stateEvents = new Map<CueId, { seq: number; state: CueSummary["state"] }>();

/** Set one cue's state, wherever it sits in the tree (Group children too). */
function withState(cues: CueSummary[], cueId: CueId, state: CueSummary["state"]): CueSummary[] {
  let changed = false;
  const out = cues.map((c) => {
    if (c.id === cueId) {
      if (c.state === state) return c;
      changed = true;
      return { ...c, state };
    }
    if (c.children?.length) {
      const kids = withState(c.children, cueId, state);
      if (kids !== c.children) { changed = true; return { ...c, children: kids }; }
    }
    return c;
  });
  return changed ? out : cues;
}

/** Re-apply state changes that arrived after a snapshot was asked for. */
function sameSet<T>(a: Set<T>, b: Set<T>): boolean {
  if (a.size !== b.size) return false;
  for (const x of a) if (!b.has(x)) return false;
  return true;
}

function applyNewerStates(cues: CueSummary[], since: number): CueSummary[] {
  let out = cues;
  for (const [id, ev] of stateEvents) {
    if (ev.seq > since) out = withState(out, id, ev.state);
  }
  return out;
}

export const useWorkspaceStore = create<WorkspaceState>((set, _get) => ({
  cues: [],
  cueLists: [],
  flaggedIds: new Set<string>(),
  activeCueListId: null,
  selectedCueId: null,
  selectedCueIds: [],
  playheadCueId: null,
  playheadPastEnd: false,
  workspaceInfo: null,
  validation: [],
  brokenCueIds: new Set<CueId>(),
  healthAlerts: [],
  videoOutputs: [],
  generalPrefs: DEFAULT_GENERAL_PREFS,
  displayPrefs: { ...DEFAULT_DISPLAY_PREFS, output_screen: null, show_output_timer: false, timer_floating: false, timer_count_down: false, timer_font: "DSEG7 Classic", timer_font_size: 120, timer_position: "center" as const, timer_show_ms: false, timer_margin: 50, theme: "dark" as const },

  refreshCues: async () => {
    try {
      const since = stateSeq;
      const cues = applyNewerStates(await getAllCues(), since);
      const playheadCueId = await getPlayhead();
      const flaggedIds = new Set(await listFlaggedCues().catch(() => [] as string[]));
      // Reuse unchanged cue objects so only changed rows re-render.
      set((prev) => ({
        cues: shareUnchanged(prev.cues, cues),
        playheadCueId,
        // Same flags: keep the same Set, so nothing re-renders for it.
        flaggedIds: sameSet(prev.flaggedIds, flaggedIds) ? prev.flaggedIds : flaggedIds,
      }));
    } catch (e) {
      console.error("Failed to refresh cues:", e);
    }
  },

  refreshValidation: async () => {
    try {
      const validation = await checkWorkspace();
      const brokenCueIds = new Set<CueId>(
        validation
          .filter((v) => v.issues.some((i) => i.severity === "error"))
          .map((v) => v.cue_id),
      );
      set({ validation, brokenCueIds });
    } catch (e) {
      console.error("Failed to validate workspace:", e);
    }
  },

  refreshVideoOutputs: async () => {
    try {
      set({ videoOutputs: await listVideoOutputs() });
    } catch (e) {
      console.error("Failed to list video outputs:", e);
    }
  },

  refreshHealth: async () => {
    try {
      set({ healthAlerts: await getHealthAlerts() });
    } catch (e) {
      console.error("Failed to fetch health alerts:", e);
    }
  },

  refreshCueLists: async () => {
    try {
      const cueLists = await getCueLists();
      set((prev) => {
        // Keep the active ID only if it still exists in the new list.
        const validId = cueLists.some((cl) => cl.id === prev.activeCueListId)
          ? prev.activeCueListId
          : (cueLists[0]?.id ?? null);
        return { cueLists, activeCueListId: validId };
      });
    } catch (e) {
      console.error("Failed to refresh cue lists:", e);
    }
  },

  setCueLists: (lists, activeId) => set({ cueLists: lists, activeCueListId: activeId }),

  refreshWorkspaceInfo: async () => {
    try {
      const info = await getWorkspaceInfo();
      set({ workspaceInfo: info });
    } catch (e) {
      console.error("Failed to refresh workspace info:", e);
    }
  },

  setSelectedCueId: (id) => set({ selectedCueId: id }),

  setSelectedCueIds: (ids) => set({ selectedCueIds: ids }),

  setPlayheadCueId: (id) => set({ playheadCueId: id }),

  updateCueState: (cueId, state) => {
    stateEvents.set(cueId, { seq: ++stateSeq, state });
    // Keep the map small: only changes newer than any refresh in flight matter.
    if (stateEvents.size > 512) {
      const cutoff = stateSeq - 256;
      for (const [id, ev] of stateEvents) if (ev.seq < cutoff) stateEvents.delete(id);
    }
    set((prev) => ({ cues: withState(prev.cues, cueId, state) }));
  },

  loadGeneralPrefs: async () => {
    try {
      const prefs = await getPreferences();
      set({ generalPrefs: { ...DEFAULT_GENERAL_PREFS, ...prefs.general } });
    } catch (e) {
      console.error("Failed to load general preferences:", e);
    }
  },

  setGeneralPrefs: (p) => set({ generalPrefs: p }),

  loadDisplayPrefs: async () => {
    try {
      const prefs = await getPreferences();
      set({ displayPrefs: { ...DEFAULT_DISPLAY_PREFS, ...prefs.display } });
    } catch (e) {
      console.error("Failed to load display preferences:", e);
    }
  },

  setDisplayPrefs: (p) => set({ displayPrefs: p }),
}));

// Track "past the end": the Playhead went from a cue to none.
useWorkspaceStore.subscribe((s, prev) => {
  if (s.playheadCueId === prev.playheadCueId) return;
  const past = s.playheadCueId ? false : prev.playheadCueId ? true : s.playheadPastEnd;
  if (past !== s.playheadPastEnd) useWorkspaceStore.setState({ playheadPastEnd: past });
});
