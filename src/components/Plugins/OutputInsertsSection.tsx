// Preferences → Audio → Output plug-ins: CLAP / VST3 effects on the main output.
// Plug-ins run in a separate helper process, so a crashing plug-in can't stop
// the show: the output plays on dry and this section offers a restart.
import { useCallback, useEffect, useRef, useState } from "react";
import {
  getInserts, openInsertEditor, restartPlugins, scanPlugins, setInsertBypass, setInsertParam, setInserts,
  type InsertSpec, type InsertTarget, type OutputInserts, type PluginInfo,
} from "../../lib/commands";
import { Select } from "../common/Select";

const muted: React.CSSProperties = { fontSize: 11, color: "var(--wc-text-muted)" };

const OUTPUT: InsertTarget = { kind: "output" };

/** The main output's chain (Preferences → Audio). */
export function OutputInsertsSection({ selectStyle }: { selectStyle: React.CSSProperties }) {
  return (
    <InsertsEditor target={OUTPUT} selectStyle={selectStyle}
      intro="Effects on outputs 1–2 of the main audio device, before the master fader." />
  );
}

/** A plug-in chain for the main output, an output patch or a cue. Plug-ins
 *  run in a separate process: if one crashes, the sound carries on without
 *  the effect and this offers a restart. */
export function InsertsEditor({ target, selectStyle, intro }: {
  target: InsertTarget;
  selectStyle: React.CSSProperties;
  intro: string;
}) {
  const [data, setData] = useState<OutputInserts | null>(null);
  const [known, setKnown] = useState<PluginInfo[]>([]);
  const [scanning, setScanning] = useState(false);
  const [scanNote, setScanNote] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const paramTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const refresh = useCallback(() => {
    getInserts(target).then((d) => { setData(d); if (d.known.length) setKnown(d.known); }).catch((e) => setError(String(e)));
  }, [target.kind, (target as { id?: string }).id]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    refresh();
    const t = setInterval(refresh, 3000); // crash / late-block status
    return () => clearInterval(t);
  }, [refresh]);

  const scan = async () => {
    setScanning(true);
    setScanNote(null);
    try {
      const r = await scanPlugins();
      setKnown(r.plugins);
      setScanNote(
        `${r.plugins.length} plug-in${r.plugins.length === 1 ? "" : "s"} found in ${r.dirs.join(", ")}` +
          (r.problems.length ? `. Skipped ${r.problems.length}: ${r.problems.map(([f, e]) => `${f.split(/[\\/]/).pop()} (${e})`).join("; ")}` : "."),
      );
    } catch (e) {
      setScanNote(String(e));
    } finally {
      setScanning(false);
    }
  };

  const save = async (chain: InsertSpec[]) => {
    setBusy(true);
    setError(null);
    try {
      await setInserts(target, chain);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
      refresh();
    }
  };

  if (!data) return null;
  const chain = data.inserts;
  const crashed = data.started && !data.running && chain.length > 0;

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      <div style={muted}>
        {intro} Plug-ins run in one separate process: if one crashes, the show keeps playing without effects until you restart them.
        Adds one audio buffer of delay.
      </div>

      {crashed && (
        <div role="alert" style={{ fontSize: 12, padding: "6px 10px", borderRadius: 6, background: "color-mix(in srgb, #ef4444 15%, transparent)", display: "flex", gap: 10, alignItems: "center" }}>
          The plug-in process stopped. The output is playing without effects.
          <button className="cued-quick outlined" disabled={busy} onClick={() => { setBusy(true); void restartPlugins().finally(() => { setBusy(false); refresh(); }); }}>
            Restart plug-ins
          </button>
        </div>
      )}
      {data.running && data.late_blocks > 0 && (
        <div style={muted}>{data.late_blocks} buffer{data.late_blocks === 1 ? "" : "s"} played without effects because a plug-in was too slow. Try a larger buffer size.</div>
      )}

      {chain.map((ins, i) => {
        const params = data.params[i] ?? [];
        const err = data.errors[i];
        return (
          <div key={`${ins.id}-${i}`} style={{ border: "1px solid var(--wc-border)", borderRadius: 6, padding: "8px 10px" }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <strong style={{ fontSize: 12, flex: 1, minWidth: 0, overflow: "hidden", textOverflow: "ellipsis" }}>{i + 1}. {ins.name || ins.id}</strong>
              <button className="cued-quick outlined" disabled={!!err || busy || !data.running}
                onClick={() => void openInsertEditor(target, i).catch((e) => setError(String(e)))}>
                Open editor
              </button>
              <label style={{ fontSize: 12, display: "flex", gap: 4, alignItems: "center" }}>
                <input type="checkbox" checked={ins.bypass} onChange={(e) => void setInsertBypass(target, i, e.target.checked).then(refresh)} />
                Bypass
              </label>
              <button className="cued-quick outlined" aria-label={`Move ${ins.name} up`} disabled={i === 0 || busy}
                onClick={() => { const c = [...chain]; [c[i - 1], c[i]] = [c[i], c[i - 1]]; void save(c); }}>↑</button>
              <button className="cued-quick outlined" aria-label={`Move ${ins.name} down`} disabled={i === chain.length - 1 || busy}
                onClick={() => { const c = [...chain]; [c[i + 1], c[i]] = [c[i], c[i + 1]]; void save(c); }}>↓</button>
              <button className="cued-quick outlined" disabled={busy} onClick={() => void save(chain.filter((_, j) => j !== i))}>Remove</button>
            </div>
            {err && <div style={{ fontSize: 12, color: "#f87171", marginTop: 6 }}>Not loaded: {err}</div>}
            {params.map((p) => (
              <label key={p.id} style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12, marginTop: 6 }}>
                <span style={{ width: 120, overflow: "hidden", textOverflow: "ellipsis", color: "var(--wc-text-secondary)" }}>{p.name}</span>
                <input type="range" style={{ flex: 1 }} min={p.min} max={p.max} step={(p.max - p.min) / 200 || 0.01}
                  value={ins.params[p.id] ?? p.value}
                  aria-label={`${ins.name} ${p.name}`}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    setData((d) => d && {
                      ...d,
                      inserts: d.inserts.map((x, j) => (j === i ? { ...x, params: { ...x.params, [p.id]: v } } : x)),
                    });
                    if (paramTimer.current) clearTimeout(paramTimer.current);
                    paramTimer.current = setTimeout(() => void setInsertParam(target, i, p.id, v), 30);
                  }} />
                <span style={{ width: 52, textAlign: "right", fontVariantNumeric: "tabular-nums" }}>{(ins.params[p.id] ?? p.value).toFixed(2)}</span>
              </label>
            ))}
          </div>
        );
      })}

      <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
        <Select style={{ ...selectStyle, width: 260 }} value="" disabled={busy || known.length === 0}
          aria-label="Add a plug-in to the output"
          onChange={(e) => {
            const p = known.find((k) => `${k.path}|${k.id}` === e.target.value);
            if (p) void save([...chain, { path: p.path, id: p.id, name: p.name, params: {}, bypass: false }]);
          }}>
          <option value="">{known.length ? "+ Add plug-in…" : "Scan to find plug-ins"}</option>
          {known.map((k) => <option key={`${k.path}|${k.id}`} value={`${k.path}|${k.id}`}>{k.name}{k.vendor ? ` — ${k.vendor}` : ""} ({k.format})</option>)}
        </Select>
        <button className="cued-quick outlined" disabled={scanning} onClick={() => void scan()}>{scanning ? "Scanning…" : "Scan for plug-ins"}</button>
        {busy && <span style={muted}>Loading…</span>}
      </div>
      {scanNote && <div style={muted}>{scanNote}</div>}
      {error && <div style={{ fontSize: 12, color: "#f87171" }}>{error}</div>}
      <div style={muted}>CLAP and VST3 effects. Install them in your system’s plug-in folders; shows load plug-ins only from there. VST3 parameters show 0–1.</div>
    </div>
  );
}
