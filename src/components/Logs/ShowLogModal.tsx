import { useCallback, useEffect, useRef, useState } from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { getShowLog, clearShowLog, saveShowLog } from "../../lib/commands";
import { listenHere } from "../../lib/windowEvents";
import type { ShowLogRow } from "../../lib/types";

const EVENT_COLOR: Record<string, string> = {
  Started: "#86efac",
  Ended: "var(--wc-text-muted)",
  Paused: "#fbbf24",
  Resumed: "#86efac",
  "Stop All": "#fbbf24",
  Panic: "#ef4444",
};

/** The show log: what fired when, in this workspace (event-driven, no poll). */
export function ShowLogModal({ onClose }: { onClose: () => void }) {
  const [rows, setRows] = useState<ShowLogRow[]>([]);
  const [follow, setFollow] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  const refresh = useCallback(async () => {
    try {
      setRows(await getShowLog());
    } catch (e) {
      console.error("get show log failed", e);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const unlisten = listenHere("show-log-updated", () => { void refresh(); });
    return () => { void unlisten.then((u) => u()).catch(console.error); };
  }, [refresh]);

  useEffect(() => {
    if (follow && scrollRef.current) scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [rows.length, follow]);

  const handleSave = async () => {
    setError(null);
    const stamp = new Date().toISOString().slice(0, 10);
    const path = await saveDialog({
      defaultPath: `Show log ${stamp}.csv`,
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
    if (!path) return;
    await saveShowLog(path).catch((e) => setError(String(e)));
  };

  return (
    <div
      style={{
        position: "fixed", inset: 0, zIndex: 99999,
        background: "rgba(0,0,0,0.6)",
        display: "flex", alignItems: "center", justifyContent: "center",
      }}
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
          borderRadius: 12, padding: "18px 20px", width: 720, height: "78vh",
          display: "flex", flexDirection: "column",
          boxShadow: "0 16px 48px rgba(0,0,0,0.8)",
        }}
      >
        <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 12 }}>
          <span style={{ fontSize: 16, fontWeight: 700, color: "var(--wc-text-bright)" }}>Show Log</span>
          <span style={{ fontSize: 11, color: "var(--wc-text-muted)" }}>
            What fired when, since this workspace opened
          </span>
          <div style={{ flex: 1 }} />
          <label style={{ display: "flex", alignItems: "center", gap: 5, fontSize: 11, color: "var(--wc-text-secondary)" }}>
            <input type="checkbox" checked={follow} onChange={(e) => setFollow(e.target.checked)} />
            Follow
          </label>
        </div>

        <div
          ref={scrollRef}
          style={{
            flex: 1, overflowY: "auto", background: "rgba(0,0,0,0.25)",
            border: "1px solid var(--wc-border)", borderRadius: 6, padding: "8px 10px",
            fontSize: 12, lineHeight: 1.6,
          }}
        >
          {rows.length === 0 ? (
            <div style={{ color: "var(--wc-text-faint)" }}>
              Nothing yet. Cues appear here as they start and end.
            </div>
          ) : (
            rows.map((r, i) => (
              <div key={i} style={{ display: "flex", gap: 10 }}>
                <span style={{ color: "var(--wc-text-faint)", fontVariantNumeric: "tabular-nums", flexShrink: 0 }}>
                  {r.at.slice(11)}
                </span>
                <span style={{ color: EVENT_COLOR[r.event] ?? "var(--wc-text)", width: 64, flexShrink: 0 }}>
                  {r.event}
                </span>
                <span style={{ color: "var(--wc-text-secondary)", width: 48, flexShrink: 0, textAlign: "right" }}>
                  {r.number}
                </span>
                <span style={{ color: "var(--wc-text)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {r.name}
                </span>
              </div>
            ))
          )}
        </div>

        <div style={{ display: "flex", alignItems: "center", gap: 10, marginTop: 12 }}>
          <span style={{ fontSize: 11, color: error ? "#ef4444" : "var(--wc-text-muted)" }}>
            {error ?? `${rows.length} entr${rows.length === 1 ? "y" : "ies"}`}
          </span>
          <div style={{ flex: 1 }} />
          <button onClick={() => void handleSave()} style={btn} disabled={rows.length === 0}>Save as CSV…</button>
          <button onClick={() => { void clearShowLog().then(refresh); }} style={btn}>Clear</button>
          <button onClick={onClose} style={{ ...btn, background: "var(--wc-bg-hover)", color: "var(--wc-text)" }}>Close</button>
        </div>
      </div>
    </div>
  );
}

const btn: React.CSSProperties = {
  background: "transparent", border: "1px solid var(--wc-border-strong)",
  borderRadius: 6, color: "var(--wc-text-secondary)", cursor: "pointer",
  fontSize: 12, padding: "5px 14px",
};
