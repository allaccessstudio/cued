// Plain-language text for the Main/Backup/Editor sync status.
import type { SyncStatus } from "../../lib/types";

function people(names: string[]): string {
  if (names.length === 0) return "";
  if (names.length === 1) return names[0];
  if (names.length === 2) return `${names[0]} and ${names[1]}`;
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

function mainPill(backups: number, editors: number): string {
  const parts: string[] = [];
  if (backups > 0) parts.push(backups === 1 ? "backup connected" : `${backups} backups`);
  if (editors > 0) parts.push(editors === 1 ? "1 editor" : `${editors} editors`);
  return parts.length === 0 ? "Main · waiting" : `Main · ${parts.join(", ")}`;
}

/** Short label for the header pill; null = nothing to show. */
export function syncPillText(s: SyncStatus): string | null {
  switch (s.state) {
    case "off":
      return null;
    case "serving":
      return mainPill(s.backups, s.editors.length);
    case "connecting":
      return "Backup · connecting…";
    case "following":
      return s.files_pending > 0 ? `Backup · copying ${s.files_pending} file${s.files_pending === 1 ? "" : "s"}` : "Backup · in sync";
    case "main_lost":
      return "Backup · main lost";
    case "in_control":
      return "Backup · in control";
    case "editing":
      if (s.files_pending > 0) return `Editing · copying ${s.files_pending} file${s.files_pending === 1 ? "" : "s"}`;
      return s.others.length === 0 ? "Editing · with the main" : `Editing · with ${s.others.length + 1} others`;
    case "editor_offline":
      return "Editing · offline";
    case "error":
      return "Sync problem";
  }
}

/** Tone for the pill. */
export function syncTone(s: SyncStatus): "ok" | "warn" | "error" | "idle" {
  switch (s.state) {
    case "following":
    case "editing":
      return s.files_pending > 0 ? "warn" : "ok";
    case "serving":
      return s.backups > 0 || s.editors.length > 0 ? "ok" : "idle";
    case "editor_offline":
      return "warn";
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
    case "serving": {
      const b = s.backups === 0 ? "No backup is connected." : `${s.backups} backup${s.backups === 1 ? " is" : "s are"} following every edit and GO.`;
      const e = s.editors.length === 0 ? "" : ` ${people(s.editors)} ${s.editors.length === 1 ? "is" : "are"} editing the show with you.`;
      return `This is the main. ${b}${e}`;
    }
    case "connecting":
      return `Trying to reach the main at ${s.main}.`;
    case "following":
      return `Following ${s.main}: edits, GOs and the playhead arrive instantly. This computer's own GO is off; Stop still works.${s.files_pending > 0 ? ` Copying ${s.files_pending} media file(s).` : ""}`;
    case "main_lost":
      return `Lost contact with ${s.main}. This backup is running the show on its own and will follow again when the main is back.`;
    case "in_control":
      return "You took control: this backup runs the show on its own and ignores the main.";
    case "editing": {
      const who = s.others.length === 0 ? "" : ` ${people(s.others)} ${s.others.length === 1 ? "is" : "are"} editing too.`;
      const files = s.files_pending > 0 ? ` Copying ${s.files_pending} media file(s).` : "";
      return `Editing the show on ${s.main}. Your changes reach everyone within a moment; GO plays on this computer only.${who}${files}`;
    }
    case "editor_offline":
      return `Lost contact with ${s.main}. Keep working: your changes are sent when it is back. If someone changed the same cue meanwhile, the later change wins.`;
    case "error":
      return s.message;
  }
}
