// Listening as *this window*. With several workspaces open, each in its own
// window, the backend sends a workspace's updates to its own window only
// (state/workspaces.rs `emit_to_slot`) — but it can only tell windows apart
// for listeners registered on a window. A plain `listen()` hears every
// window's updates, so a cue list tab or Playhead from another workspace
// would show up here. Updates sent to everyone still arrive either way.

import type { EventCallback, UnlistenFn } from "@tauri-apps/api/event";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";

/** `listen`, registered on the current window (falls back to a plain listen
 *  outside Tauri windows, e.g. tests). */
export function listenHere<T>(event: string, handler: EventCallback<T>): Promise<UnlistenFn> {
  try {
    return getCurrentWebviewWindow().listen<T>(event, handler);
  } catch {
    return listen<T>(event, handler);
  }
}
