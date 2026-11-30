import { useEffect, useState } from "react";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { restoreAudioDevice } from "../../lib/commands";
import type { HealthAlert, HealthLevel } from "../../lib/types";

// Colors come from theme tokens in styles/chrome.css (readable on light too).
const LEVEL_ICON: Record<HealthLevel, string> = { error: "●", warning: "⚠", info: "ℹ" };

/** Maps a backend action id to the command that resolves it. */
const ACTIONS: Record<string, () => Promise<void>> = {
  restore_audio_device: () => restoreAudioDevice(),
};

/** Stable signature of an alert's *content* — a dismiss only hides this exact
 *  message, so a changed/recurring alert (e.g. "device is back") shows again. */
const sig = (a: HealthAlert) => `${a.key}|${a.message}`;

/** Non-blocking banner stack for runtime device/network faults. */
export function HealthBanner() {
  const alerts = useWorkspaceStore((s) => s.healthAlerts);
  const refreshHealth = useWorkspaceStore((s) => s.refreshHealth);
  const [dismissed, setDismissed] = useState<Set<string>>(new Set());

  // Prune dismissals whose alert is gone, so an identical fault later re-shows.
  useEffect(() => {
    const live = new Set(alerts.map(sig));
    setDismissed((prev) => {
      const next = new Set([...prev].filter((s) => live.has(s)));
      return next.size === prev.size ? prev : next;
    });
  }, [alerts]);

  const visible = alerts.filter((a) => !dismissed.has(sig(a)));
  if (visible.length === 0) return null;

  const runAction = async (alert: HealthAlert) => {
    const fn = alert.action ? ACTIONS[alert.action] : undefined;
    if (!fn) return;
    try {
      await fn();
      await refreshHealth();
    } catch (e) {
      console.error("health action failed", e);
    }
  };

  return (
    <div style={{ display: "flex", flexDirection: "column", flexShrink: 0 }} role="status">
      {visible.map((a) => (
        <div key={a.key} className="cued-health" data-level={a.level}>
          <span aria-hidden style={{ flexShrink: 0, fontSize: 10 }}>{LEVEL_ICON[a.level]}</span>
          <span className="msg" title={a.message}>{a.message}</span>
          {a.action && a.action_label && (
            <button onClick={() => void runAction(a)}>{a.action_label}</button>
          )}
          <button
            className="x"
            onClick={() => setDismissed((prev) => new Set(prev).add(sig(a)))}
            title="Dismiss"
            aria-label="Dismiss"
          >
            ×
          </button>
        </div>
      ))}
    </div>
  );
}
