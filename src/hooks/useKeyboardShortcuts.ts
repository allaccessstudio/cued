// Global keyboard shortcut handler, mirroring QLab's key bindings.

import { useEffect, useRef } from "react";

const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
const cmdOrCtrl = (e: KeyboardEvent) => isMac ? e.metaKey : e.ctrlKey;
import {
  go,
  hardStopAll,
  stopAll,
  stopCue,
  pauseCue,
  resumeCue,
  addCue,
  setPlayhead,
  goCue,
  listHotkeyTriggers,
  moveCues,
} from "../lib/commands";
import { comboFromEvent } from "../lib/hotkeys";
import { listen } from "@tauri-apps/api/event";
// Edit operations are shared with the Edit / Action menus so a shortcut and
// its menu entry can never behave differently.
import {
  copySelection,
  deleteSelection,
  duplicateSelection,
  groupSelection,
  pasteAfterSelection,
  redoAction,
  selectAllCues,
  undoAction,
} from "../lib/cueOperations";
import { useWorkspaceStore } from "../stores/workspaceStore";
import { reportTransportError } from "../stores/noticeStore";

export function useKeyboardShortcuts(
  onRefresh: () => void,
  onOpenPreferences?: () => void,
  onSave?: () => void,
  onOpen?: () => void,
  onToggleInspector?: () => void,
  onGoto?: () => void,
  onToggleOutputWindow?: () => void,
  onToggleShowMode?: () => void,
  onToggleSearch?: () => void,
) {
  const lastEscapeRef = useRef<number>(0);
  const lastGoRef = useRef<number>(0);
  const { selectedCueId, generalPrefs } = useWorkspaceStore();
  const activeCueListId = useWorkspaceStore((s) => s.activeCueListId);
  // Per-cue hotkeys of the active Cue List: combo → cue ids. Kept in a ref so
  // the key handler reads it synchronously (a trigger must fire on keydown,
  // not after a round trip), refreshed whenever the list or workspace changes.
  const hotkeysRef = useRef<Map<string, string[]>>(new Map());

  useEffect(() => {
    let disposed = false;
    const refresh = () =>
      listHotkeyTriggers()
        .then((items) => {
          if (disposed) return;
          const map = new Map<string, string[]>();
          for (const { cue_id, key } of items) map.set(key, [...(map.get(key) ?? []), cue_id]);
          hotkeysRef.current = map;
        })
        .catch(() => { /* not in Tauri (tests / browser dev) */ });
    refresh();
    const unlisteners = ["workspace-modified", "cue-list-refresh", "cue-lists-changed"].map((ev) =>
      listen(ev, refresh).catch(() => () => {}),
    );
    return () => {
      disposed = true;
      unlisteners.forEach((p) => p.then((u) => u()).catch(() => {}));
    };
  }, [activeCueListId]);

  useEffect(() => {
    const handler = async (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;

      // Ctrl+F toggles the in-app search bar and overrides the WebView's native
      // find bar. Handled before the input guard so it works even while a text
      // field (including the search box itself) is focused.
      if ((e.key === "f" || e.key === "F") && (e.ctrlKey || e.metaKey)) {
        e.preventDefault();
        onToggleSearch?.();
        return;
      }

      // Ignore the remaining shortcuts when typing in an input / textarea.
      if (
        target.tagName === "INPUT" ||
        target.tagName === "TEXTAREA" ||
        target.isContentEditable
      ) {
        return;
      }

      // Hotkey triggers come before the built-in bindings — the Inspector
      // never lets a hotkey take a reserved key, so nothing is shadowed.
      if (!e.repeat) {
        const combo = comboFromEvent(e);
        const ids = combo ? hotkeysRef.current.get(combo) : undefined;
        if (ids && ids.length > 0) {
          e.preventDefault();
          for (const id of ids) await goCue(id).catch((e) => reportTransportError("GO", e));
          onRefresh();
          return;
        }
      }

      switch (e.key) {
        case " ": {
          // Space → GO (with double-GO protection)
          e.preventDefault();
          // A held key auto-repeats; with "Require key up" only the first press GOes.
          if (e.repeat && (generalPrefs.go_requires_key_up ?? true)) break;
          const now = Date.now();
          const protection = generalPrefs.double_go_protection_ms;
          if (protection > 0 && now - lastGoRef.current < protection) break;
          lastGoRef.current = now;
          await go().catch((e) => reportTransportError("GO", e));
          onRefresh();
          break;
        }
        case "Escape": {
          // Single Escape → Stop All; double Escape → Hard Stop All
          const now = Date.now();
          if (now - lastEscapeRef.current < 500) {
            await hardStopAll().catch((e) => reportTransportError("Stop all", e));
          } else {
            await stopAll().catch((e) => reportTransportError("Stop all", e));
          }
          lastEscapeRef.current = now;
          onRefresh();
          break;
        }
        case "s":
        case "S": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            onSave?.();
          } else if (selectedCueId) {
            await stopCue(selectedCueId).catch(console.error);
            onRefresh();
          }
          break;
        }
        case "o":
        case "O": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            onOpen?.();
          }
          break;
        }
        case "i":
        case "I": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            onToggleInspector?.();
          }
          break;
        }
        case "p":
        case "P":
        case "[": {
          if (!cmdOrCtrl(e) && selectedCueId) {
            await pauseCue(selectedCueId).catch(console.error);
            onRefresh();
          }
          break;
        }
        case "]": {
          if (selectedCueId) {
            await resumeCue(selectedCueId).catch(console.error);
            onRefresh();
          }
          break;
        }
        case ",": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            onOpenPreferences?.();
          }
          break;
        }
        case "ArrowUp": {
          if (e.altKey && !cmdOrCtrl(e)) {
            // Move the selected cues up one place (QLab 5.5).
            e.preventDefault();
            await moveSelectedCues(-1).catch(console.error);
            onRefresh();
            break;
          }
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            const { cues, playheadCueId } = useWorkspaceStore.getState();
            const idx = cues.findIndex((c) => c.id === playheadCueId);
            const prevCue = idx > 0 ? cues[idx - 1] : cues[0];
            if (prevCue) {
              await setPlayhead(prevCue.id).catch(console.error);
              onRefresh();
            }
          }
          break;
        }
        case "ArrowDown": {
          if (e.altKey && !cmdOrCtrl(e)) {
            // Move the selected cues down one place (QLab 5.5).
            e.preventDefault();
            await moveSelectedCues(1).catch(console.error);
            onRefresh();
            break;
          }
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            const { cues, playheadCueId } = useWorkspaceStore.getState();
            const idx = cues.findIndex((c) => c.id === playheadCueId);
            const nextCue = idx < cues.length - 1 ? cues[idx + 1] : cues[cues.length - 1];
            if (nextCue) {
              await setPlayhead(nextCue.id).catch(console.error);
              onRefresh();
            }
          }
          break;
        }
        case "a":
        case "A": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            selectAllCues();
          }
          break;
        }
        case "g":
        case "G": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            await groupSelection(onRefresh);
          } else if (!cmdOrCtrl(e) && !e.shiftKey && !e.altKey) {
            e.preventDefault();
            onGoto?.();
          }
          break;
        }
        case "n":
        case "N": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            await addCue("audio").catch(console.error);
            onRefresh();
          }
          break;
        }
        case "d":
        case "D": {
          if (cmdOrCtrl(e) && selectedCueId) {
            e.preventDefault();
            await duplicateSelection(onRefresh);
          }
          break;
        }
        case "z":
        case "Z": {
          if (cmdOrCtrl(e) && e.shiftKey) {
            // Ctrl+Shift+Z → Redo (alternative to Ctrl+Y)
            e.preventDefault();
            await redoAction(onRefresh);
          } else if (cmdOrCtrl(e)) {
            // Ctrl+Z → Undo
            e.preventDefault();
            await undoAction(onRefresh);
          }
          break;
        }
        case "y":
        case "Y": {
          if (cmdOrCtrl(e)) {
            e.preventDefault();
            await redoAction(onRefresh);
          }
          break;
        }
        case "c":
        case "C": {
          if (cmdOrCtrl(e) && selectedCueId) {
            e.preventDefault();
            await copySelection();
          }
          break;
        }
        case "v":
        case "V": {
          // Ctrl/Cmd+Alt+V is Paste Cue Properties (Edit menu), not Paste.
          if (cmdOrCtrl(e) && !e.altKey) {
            e.preventDefault();
            await pasteAfterSelection(onRefresh);
          }
          break;
        }
        case "Delete":
        case "Backspace": {
          if (selectedCueId && cmdOrCtrl(e) === false) {
            await deleteSelection(onRefresh, generalPrefs.confirm_before_delete);
          }
          break;
        }
        case "F5": {
          e.preventDefault();
          onToggleShowMode?.();
          break;
        }
        case "F9": {
          e.preventDefault();
          onToggleOutputWindow?.();
          break;
        }
        default:
          break;
      }
    };

    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [selectedCueId, generalPrefs, onRefresh, onOpenPreferences, onSave, onOpen, onToggleInspector, onGoto, onToggleOutputWindow, onToggleShowMode, onToggleSearch]);
}

/** Move the selected top-level cues one place up (-1) or down (+1),
 *  keeping their order. Cues inside groups are left alone. */
export async function moveSelectedCues(dir: -1 | 1) {
  const { cues, selectedCueIds, selectedCueId } = useWorkspaceStore.getState();
  const ids = selectedCueIds.length ? selectedCueIds : selectedCueId ? [selectedCueId] : [];
  const idx = cues.map((c, i) => (ids.includes(c.id) ? i : -1)).filter((i) => i >= 0);
  if (!idx.length || idx.length !== ids.length) return;
  const first = idx[0];
  const last = idx[idx.length - 1];
  const ordered = idx.map((i) => cues[i].id);
  if (dir < 0) {
    if (first === 0) return;
    await moveCues(ordered, cues[first - 1].id);
  } else {
    if (last >= cues.length - 1) return;
    await moveCues(ordered, cues[last + 2]?.id ?? null);
  }
}
