// Plain-language text for the Main/Backup sync status.
import type { SyncStatus } from "../../lib/types";

/** Short label for the header pill; null = nothing to show. */
export function syncPillText(s: SyncStatus): string | null {
  switch (s.state) {
    case "off":
      return null;
    case "serving":
      return s.backups === 0 ? "Main · waiting for backup" : s.backups === 1 ? "Main · backup connected" : `Main · ${s.backups} backups`;
    case "connecting":
      return "Backup · connecting…";
    case "following":
      return s.files_pending > 0 ? `Backup · copying ${s.files_pending} file${s.files_pending === 1 ? "" : "s"}` : "Backup · in sync";
    case "main_lost":
      return "Backup · main lost";
    case "in_control":
      return "Backup · in control";
    case "error":
      return "Sync problem";
  }
}

/** Tone for the pill. */
export function syncTone(s: SyncStatus): "ok" | "warn" | "error" | "idle" {
  switch (s.state) {
    case "following":
      return s.files_pending > 0 ? "warn" : "ok";
    case "serving":
      return s.backups > 0 ? "ok" : "idle";
    case "main_lost":
    case "error":
      return "error";
    case "connecting":
    case "in_control":
      return "warn";
    default:
      return "idle";
  }
}

/** One-sentence explanation for tooltips and Preferences. */
export function syncDetail(s: SyncStatus): string {
  switch (s.state) {
    case "off":
      return "This computer runs on its own.";
    case "serving":
      return s.backups === 0
        ? "This is the main. No backup is connected yet."
        : `This is the main. ${s.backups} backup${s.backups === 1 ? " is" : "s are"} following every edit and GO.`;
    case "connecting":
      return `Trying to reach the main at ${s.main}.`;
    case "following":
      return `Following ${s.main}: edits, GOs and the playhead arrive instantly. This computer's own GO is off; Stop still works.${s.files_pending > 0 ? ` Copying ${s.files_pending} media file(s).` : ""}`;
    case "main_lost":
      return `Lost contact with ${s.main}. This backup is running the show on its own and will follow again when the main is back.`;
    case "in_control":
      return "You took control: this backup runs the show on its own and ignores the main.";
    case "error":
      return s.message;
  }
}
