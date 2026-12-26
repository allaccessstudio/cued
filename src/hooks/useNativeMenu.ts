// Keeps the system menu bar in step with the app: installs it when its
// structure changes (labels, recent files), ticks / enables items in place
// otherwise, and runs the matching action when an item is clicked.

import { useEffect, useRef, useState } from "react";
import { listenHere as listen } from "../lib/windowEvents";
import { menuInstall, menuUpdate } from "../lib/commands";
import type { NativeMenuEntry, NativeTopMenu } from "../lib/types";

type Flat = Map<string, { checked?: boolean; enabled: boolean }>;

function flatten(menus: NativeTopMenu[]): Flat {
  const out: Flat = new Map();
  const walk = (items: NativeMenuEntry[]) => {
    for (const i of items) {
      if (i.kind === "item") out.set(i.id, { enabled: i.enabled ?? true });
      else if (i.kind === "check") out.set(i.id, { checked: i.checked, enabled: i.enabled ?? true });
      else if (i.kind === "submenu") walk(i.items);
    }
  };
  menus.forEach((m) => walk(m.items));
  return out;
}

/** The parts that need a rebuild when they change: what is there and its words. */
function structure(menus: NativeTopMenu[]): string {
  return JSON.stringify(menus, (k, v) => (k === "checked" || k === "enabled" ? undefined : v));
}

/** macOS has one menu bar for every window: the window in front owns it.
 *  Windows / Linux give each workspace window its own. */
const SHARED_MENU_BAR = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);

export function useNativeMenu(menus: NativeTopMenu[], actions: Record<string, () => void>) {
  const actionsRef = useRef(actions);
  actionsRef.current = actions;
  const installed = useRef<{ structure: string; flat: Flat } | null>(null);

  // With a shared bar, (re)install whenever this window comes to the front:
  // another workspace's window may have put its own menus there meanwhile.
  const [, setFronted] = useState(0);
  useEffect(() => {
    if (!SHARED_MENU_BAR) return;
    const onFocus = () => { installed.current = null; setFronted((n) => n + 1); };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  const shape = structure(menus);
  useEffect(() => {
    if (SHARED_MENU_BAR && !document.hasFocus()) {
      // Not in front: leave the bar to the window that is; reinstall on focus.
      installed.current = null;
      return;
    }
    const flat = flatten(menus);
    const prev = installed.current;
    if (!prev || prev.structure !== shape) {
      installed.current = { structure: shape, flat };
      void menuInstall(menus).catch((e) => console.warn("Menu bar:", e));
      return;
    }
    const changes = [...flat].flatMap(([id, now]) => {
      const was = prev.flat.get(id);
      if (was && was.checked === now.checked && was.enabled === now.enabled) return [];
      return [{ id, checked: now.checked, enabled: now.enabled }];
    });
    installed.current = { structure: shape, flat };
    if (changes.length) void menuUpdate(changes).catch((e) => console.warn("Menu bar:", e));
  });

  useEffect(() => {
    const un = listen<string>("menu-action", (e) => {
      const run = actionsRef.current[e.payload];
      if (run) run();
      else console.warn("No action for menu item", e.payload);
    });
    return () => { void un.then((u) => u()); };
  }, []);
}
