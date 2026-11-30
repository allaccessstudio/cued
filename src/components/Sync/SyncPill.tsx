// Header pill: Main/Backup sync status, with Take control / Follow again.
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getSyncStatus, syncFollowAgain, syncTakeControl } from "../../lib/commands";
import type { SyncStatus } from "../../lib/types";
import { syncDetail, syncPillText, syncTone } from "./syncText";

const TONE: Record<string, string> = {
  ok: "#22c55e",
  warn: "#f59e0b",
  error: "#ef4444",
  idle: "var(--wc-text-faint)",
};

export function SyncPill() {
  const [status, setStatus] = useState<SyncStatus>({ state: "off" });
  const [open, setOpen] = useState(false);

  useEffect(() => {
    getSyncStatus().then(setStatus).catch(() => {});
    const un = listen<SyncStatus>("sync-status", (e) => setStatus(e.payload));
    return () => { void un.then((f) => f()); };
  }, []);

  const text = syncPillText(status);
  if (!text) return null;
  const isBackup = ["connecting", "following", "main_lost", "in_control"].includes(status.state);

  return (
    <div style={{ position: "relative" }}>
      <button
        className="cued-quick"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        title={open ? undefined : syncDetail(status)}
      >
        <span className="dot" aria-hidden style={{ background: TONE[syncTone(status)] }} />
        {text}
      </button>
      {open && (
        <>
          <div style={{ position: "fixed", inset: 0, zIndex: 9990 }} onClick={() => setOpen(false)} />
          <div className="cued-palette" style={{ width: 320, gap: 10 }} role="dialog" aria-label="Backup sync">
            <div style={{ fontSize: 13, color: "var(--wc-text)", lineHeight: 1.5 }}>{syncDetail(status)}</div>
            {isBackup && (
              <div style={{ display: "flex", gap: 8 }}>
                {status.state === "in_control" ? (
                  <button className="cued-add-btn" onClick={() => { void syncFollowAgain(); setOpen(false); }}>
                    Follow the main again
                  </button>
                ) : (
                  <button className="cued-add-btn" onClick={() => { void syncTakeControl(); setOpen(false); }}>
                    Take control
                  </button>
                )}
              </div>
            )}
            <div style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>Set up in Preferences → Network → Backup machine.</div>
          </div>
        </>
      )}
    </div>
  );
}
