// Preferences → Network → Phone remote: serve a web page phones and tablets on
// the show network can open for GO / Stop / Pause and the standby cue.
import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getRemoteConfig, getRemoteStatus, remoteUrls, setRemoteConfig, type RemoteConfig, type RemoteStatus } from "../../lib/commands";

const field: React.CSSProperties = {
  background: "var(--wc-bg-input)", border: "1px solid var(--wc-border-strong)", borderRadius: 6,
  color: "var(--wc-text)", fontSize: 12, padding: "5px 8px",
};
const row: React.CSSProperties = { display: "flex", alignItems: "center", gap: 10, marginBottom: 10 };
const label: React.CSSProperties = { width: 110, fontSize: 12, color: "var(--wc-text-secondary)", flexShrink: 0 };

export function RemoteSection() {
  const [cfg, setCfg] = useState<RemoteConfig | null>(null);
  const [saved, setSaved] = useState<RemoteConfig | null>(null);
  const [urls, setUrls] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [status, setStatus] = useState<RemoteStatus | null>(null);
  useEffect(() => {
    getRemoteStatus().then(setStatus).catch(() => {});
    const un = listen<RemoteStatus>("remote-status", (e) => setStatus(e.payload));
    return () => { void un.then((f) => f()); };
  }, []);

  useEffect(() => { getRemoteConfig().then((c) => { setCfg(c); setSaved(c); }).catch(console.error); }, []);
  useEffect(() => {
    if (saved?.enabled) remoteUrls(saved.port).then(setUrls).catch(() => setUrls([]));
    else setUrls([]);
  }, [saved]);

  if (!cfg) return null;
  const dirty = JSON.stringify(cfg) !== JSON.stringify(saved);
  const apply = async () => {
    setError(null);
    try { await setRemoteConfig(cfg); setSaved(cfg); } catch (e) { setError(String(e)); }
  };

  return (
    <div style={{ marginBottom: 24 }}>
      <div style={{ fontSize: 12, fontWeight: 600, color: "var(--wc-text-muted)", marginBottom: 10, paddingBottom: 5, borderBottom: "1px solid var(--wc-border)" }}>
        Phone remote
      </div>
      <p style={{ fontSize: 12, color: "var(--wc-text-secondary)", margin: "0 0 10px" }}>
        Any phone or tablet on this network can open a page with GO, Stop, Pause, the standby cue and its notes. No app needed.
      </p>
      <label style={row}>
        <span style={label}>Remote page</span>
        <input type="checkbox" checked={cfg.enabled} onChange={(e) => setCfg({ ...cfg, enabled: e.target.checked })} />
        <span style={{ fontSize: 12 }}>{cfg.enabled ? "On" : "Off"}</span>
      </label>
      <div style={row}>
        <span style={label}>Passcode</span>
        <input style={{ ...field, width: 200 }} type="password" value={cfg.passcode} placeholder="Required"
          aria-label="Remote passcode" onChange={(e) => setCfg({ ...cfg, passcode: e.target.value })} />
      </div>
      <div style={row}>
        <span style={label}>Port</span>
        <input style={{ ...field, width: 90 }} inputMode="numeric" value={cfg.port} aria-label="Remote port"
          onChange={(e) => setCfg({ ...cfg, port: Math.max(1, Math.min(65535, Number(e.target.value.replace(/\D/g, "")) || 0)) })} />
      </div>
      <div style={{ ...row, marginLeft: 120 }}>
        <button className="cued-add-btn" disabled={!dirty || (cfg.enabled && !cfg.passcode.trim())} onClick={() => void apply()}>Update remote</button>
        {cfg.enabled && !cfg.passcode.trim() && <span style={{ fontSize: 12, color: "var(--wc-text-muted)" }}>Set a passcode to turn it on.</span>}
      </div>
      {error && <p style={{ fontSize: 12, color: "var(--wc-error, #ff6b6b)", marginLeft: 120 }}>{error}</p>}
      {!error && saved?.enabled && status?.error && (
        <div style={{ ...row, marginLeft: 120 }}>
          <span style={{ fontSize: 12, color: "var(--wc-error, #ff6b6b)" }}>Not serving: {status.error}. Cued retries every 5 s.</span>
          <button className="cued-add-btn" onClick={() => void apply()}>Retry now</button>
        </div>
      )}
      {saved?.enabled && (
        <div style={{ marginLeft: 120, fontSize: 12 }}>
          <div style={{ color: "var(--wc-text-secondary)", marginBottom: 4 }}>Open on the phone:</div>
          {urls.length ? urls.map((u) => <div key={u} style={{ userSelect: "text", fontFamily: "var(--wc-font-mono, monospace)" }}>{u}</div>)
            : <div style={{ color: "var(--wc-text-muted)" }}>No network connection found.</div>}
          <div style={{ color: "var(--wc-text-muted)", marginTop: 6 }}>Plain HTTP: use it on the show network only.</div>
        </div>
      )}
    </div>
  );
}
