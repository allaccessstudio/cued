// Update state — one store so the startup check, File → Check for Updates,
// the About dialog and the update dialog all share the same state machine:
//   idle → checking → available → downloading → installing (→ restart)
//                   ↘ up-to-date / error                   ↘ opened
//
// Two ways to update, picked at build time (lib/channel.ts):
//   signed — tauri-plugin-updater with Cued's own signing key (SELF_UPDATE).
//   github — builds without that key ask GitHub for the latest release,
//            download the file for this computer to Downloads, check it
//            against the release's SHA256SUMS.txt and install it
//            (commands/update_cmds.rs).
// Microsoft Store builds do neither: the Store updates them.

import { create } from "zustand";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { listen } from "@tauri-apps/api/event";
import { DISTRIBUTION_CHANNEL, SELF_UPDATE } from "../lib/channel";
import { checkLatestRelease, downloadUpdate, installUpdate } from "../lib/commands";
import type { LatestRelease } from "../lib/types";

export type UpdateStatus =
  | "idle"
  | "checking"
  | "up-to-date"
  | "available"
  | "downloading"
  | "installing"
  /** The system installer was opened (.deb / .rpm / .dmg); Cued keeps running. */
  | "opened"
  | "error";

/** Whether this build can look for updates at all. */
export const CAN_CHECK_FOR_UPDATES = DISTRIBUTION_CHANNEL === "direct";

const AUTO_CHECK_KEY = "cued.update.autoCheck";

function readAutoCheck(): boolean {
  try {
    return localStorage.getItem(AUTO_CHECK_KEY) !== "off";
  } catch {
    return true;
  }
}

interface UpdateState {
  status: UpdateStatus;
  version: string | null;
  notes: string | null;
  /** Download progress 0–1, or null while the total size is unknown. */
  progress: number | null;
  error: string | null;
  /** True once the user dismissed the dialog for this session. */
  dismissed: boolean;
  /** The release page, for "View release" and manual downloads. */
  pageUrl: string | null;
  /** File that will be installed (github mode), shown in the dialog. */
  fileName: string | null;
  /** False when there is no verified download for this computer. */
  canInstall: boolean;
  /** Check automatically when Cued starts. */
  autoCheck: boolean;

  checkForUpdates: (opts?: { silent?: boolean }) => Promise<void>;
  downloadAndInstall: () => Promise<void>;
  dismiss: () => void;
  setAutoCheck: (on: boolean) => void;
}

let pendingSigned: Update | null = null;
let pendingRelease: LatestRelease | null = null;
/** Whether the last successful check came from the signed feed. */
let usingSigned = false;

export const useUpdateStore = create<UpdateState>((set, get) => ({
  status: "idle",
  version: null,
  notes: null,
  progress: null,
  error: null,
  dismissed: false,
  pageUrl: null,
  fileName: null,
  canInstall: false,
  autoCheck: readAutoCheck(),

  checkForUpdates: async ({ silent = false } = {}) => {
    if (!CAN_CHECK_FOR_UPDATES) return;
    const { status } = get();
    if (status === "checking" || status === "downloading" || status === "installing") return;
    set({ status: "checking", error: null });
    try {
      if (SELF_UPDATE) {
        // A release without latest.json (signing key missing that time, or
        // a feed that failed to upload) is a 404 here: fall back to the
        // GitHub release check below rather than failing.
        let update: Update | null | undefined;
        try {
          update = await check();
        } catch (e) {
          console.warn("Signed update feed unavailable, checking GitHub releases:", e);
        }
        if (update !== undefined) {
          pendingSigned = update;
          usingSigned = true;
          if (update) {
            set({
              status: "available", version: update.version, notes: update.body ?? null,
              dismissed: false, canInstall: true, fileName: null, pageUrl: null,
            });
          } else {
            set({ status: "up-to-date" });
          }
          return;
        }
      }
      usingSigned = false;
      const rel = await checkLatestRelease();
      pendingRelease = rel;
      if (!rel.newer) {
        set({ status: "up-to-date", version: rel.version });
        return;
      }
      set({
        status: "available",
        version: rel.version,
        notes: rel.notes,
        pageUrl: rel.page_url,
        fileName: rel.asset?.name ?? null,
        canInstall: !!rel.asset?.sha256,
        dismissed: false,
      });
    } catch (e) {
      // The silent startup check must never surface an error dialog — no
      // network backstage is a normal situation for a show machine.
      if (silent) {
        console.warn("Update check failed:", e);
        set({ status: "idle" });
      } else {
        set({ status: "error", error: String(e), version: null });
      }
    }
  },

  downloadAndInstall: async () => {
    set({ status: "downloading", progress: null, error: null });
    try {
      if (usingSigned) {
        if (!pendingSigned) return;
        let total: number | null = null;
        let received = 0;
        await pendingSigned.downloadAndInstall((event) => {
          switch (event.event) {
            case "Started":
              total = event.data.contentLength ?? null;
              received = 0;
              set({ progress: total ? 0 : null });
              break;
            case "Progress":
              received += event.data.chunkLength;
              if (total) set({ progress: Math.min(received / total, 1) });
              break;
            case "Finished":
              set({ status: "installing", progress: 1 });
              break;
          }
        });
        await relaunch();
        return;
      }

      const asset = pendingRelease?.asset;
      if (!asset?.sha256) throw new Error("No verified download for this computer.");
      const unlisten = await listen<{ received: number; total: number | null }>(
        "update-download-progress",
        (e) => {
          const total = e.payload.total ?? asset.size;
          set({ progress: total ? Math.min(e.payload.received / total, 1) : null });
        },
      );
      let path: string;
      try {
        path = await downloadUpdate(asset.url, asset.name, asset.sha256);
      } finally {
        unlisten();
      }
      set({ status: "installing", progress: 1 });
      const outcome = await installUpdate(path);
      // "restarting": Cued is quitting now. "opened": the system installer
      // takes over and Cued keeps running until the user quits it.
      if (outcome === "opened") set({ status: "opened" });
    } catch (e) {
      set({ status: "error", error: String(e) });
    }
  },

  dismiss: () => set({ dismissed: true }),

  setAutoCheck: (on) => {
    try {
      localStorage.setItem(AUTO_CHECK_KEY, on ? "on" : "off");
    } catch {
      /* private storage unavailable: the setting lasts this session */
    }
    set({ autoCheck: on });
  },
}));
