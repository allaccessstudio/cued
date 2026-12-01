// Live collaboration: who else is editing, and which cue each has selected.
import { create } from "zustand";
import type { CollabPeer } from "../lib/types";

interface PresenceState {
  peers: CollabPeer[];
  setPeers: (peers: CollabPeer[]) => void;
}

export const usePresenceStore = create<PresenceState>((set) => ({
  peers: [],
  setPeers: (peers) => set({ peers }),
}));

const PEER_COLORS = ["#38bdf8", "#f472b6", "#a3e635", "#fbbf24", "#c084fc", "#2dd4bf"];

/** A stable colour for a person's name tag. */
export function peerColor(name: string): string {
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) >>> 0;
  return PEER_COLORS[h % PEER_COLORS.length];
}

/** Names of the people with `cueId` selected, joined with commas ("" if none). */
export function namesOnCue(peers: CollabPeer[], cueId: string): string {
  return peers.filter((p) => p.cue === cueId).map((p) => p.name).join(", ");
}
