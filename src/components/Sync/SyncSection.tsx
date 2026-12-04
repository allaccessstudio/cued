// Preferences → Network → Backup machine: Main/Backup redundancy settings.
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getSyncConfig, getSyncStatus, setSyncConfig } from "../../lib/commands";
import type { SyncConfig, SyncRole, SyncStatus } from "../../lib/types";
import { syncDetail } from "./syncText";
import { Select } from "../common/Select";

const field: React.CSSProperties = {
  background: "var(--wc-bg-input)", border: "1px solid var(--wc-border-strong)", borderRadius: 6,
  color: "var(--wc-text)", fontSize: 12, padding: "5px 8px",
};
const row: React.CSSProperties = { display: "flex", alignItems: "center", gap: 10, marginBottom: 10 };
const label: React.CSSProperties = { width: 110, fontSize: 12, color: "var(--wc-text-secondary)", flexShrink: 0 };

export function SyncSection() {
  const [cfg, setCfg] = useState<SyncConfig | null>(null);
  const [saved, setSaved] = useState<SyncConfig | null>(null);
  const [status, setStatus] = useState<SyncStatus>({ state: "off" });
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    getSyncConfig().then((c) => { setCfg(c); setSaved(c); }).catch(console.error);
    getSyncStatus().then(setStatus).catch(() => {});
    const un = listen<SyncStatus>("sync-status", (e) => setStatus(e.payload));
    return () => { void un.then((f) => f()); };
  }, []);

  if (!cfg) return null;
  const dirty = JSON.stringify(cfg) !== JSON.stringify(saved);
  const apply = async () => {
    setError(null);
    try {
      await setSyncConfig(cfg);
      setSaved(cfg);
    } catch (e) {
      setError(String(e));
    }
  };

  return (
    <div style={{ marginBottom: 24 }}>
      <div style={{ fontSize: 12, fontWeight: 600, color: "var(--wc-text-muted)", marginBottom: 10, paddingBottom: 5, borderBottom: "1px solid var(--wc-border)" }}>
        Backup and collaboration
      </div>
      <div style={row}>
        <span style={label}>This computer is</span>
        <Select
          style={{ ...field, width: 200 }}
          value={cfg.role}
          onChange={(e) => setCfg({ ...cfg, role: e.target.value as SyncRole })}
        >
          <option value="off">On its own</option>
          <option value="main">The main</option>
          <option value="backup">A backup</option>
          <option value="editor">Editing with the main</option>
        </Select>
      </div>
      {(cfg.role === "backup" || cfg.role === "editor") && (
        <div style={row}>
          <span style={label}>Main’s address</span>
          <input
            style={{ ...field, width: 180 }}
            placeholder="192.168.1.20"
            spellCheck={false}
            value={cfg.main_host}
            onChange={(e) => setCfg({ ...cfg, main_host: e.target.value })}
          />
        </div>
      )}
      {cfg.role !== "off" && (
        <>
          <div style={row}>
            <span style={label}>Port</span>
            <input
              type="number"
              min={1024}
              max={65535}
              style={{ ...field, width: 90 }}
              value={cfg.port}
              onChange={(e) => setCfg({ ...cfg, port: Math.max(1, Math.min(65535, Number(e.target.value) || 53110)) })}
            />
          </div>
          <div style={row}>
            <span style={label}>Passcode</span>
            <input
              style={{ ...field, width: 180 }}
              autoComplete="off"
              spellCheck={false}
              placeholder="Same on both computers"
              value={cfg.passcode}
              onChange={(e) => setCfg({ ...cfg, passcode: e.target.value })}
            />
          </div>
        </>
      )}
      <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
        <button className="cued-add-btn" disabled={!dirty} style={{ opacity: dirty ? 1 : 0.5 }} onClick={() => void apply()}>
          Switch now
        </button>
        <span style={{ fontSize: 12, color: "var(--wc-text-secondary)" }}>{syncDetail(status)}</span>
      </div>
      {error && <div style={{ fontSize: 11, color: "#f87171", marginTop: 6 }}>{error}</div>}
      <p style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 8, lineHeight: 1.5 }}>
        A backup keeps a live copy of the main’s show — every edit, every GO and the playhead — and
        copies the media it needs. If the main stops answering, the backup carries on by itself. Use
        the same Cued version on both, ideally identical hardware, and a wired network.
      </p>
      <p style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 4, lineHeight: 1.5 }}>
        Editing with the main lets other people build the show at the same time from their own
        computers. Each editor opens the main’s show (in place of whatever it had open) with its media, and every change, from anyone, reaches
        everyone within a moment. Cues you add with your own files are copied to the main, beside
        its show. Two people can work on different cues freely; if both change the same cue, the
        later change wins. An editor’s GO plays on that editor only, and a cue that is playing
        takes in other people’s changes when it stops.
      </p>
    </div>
  );
}
