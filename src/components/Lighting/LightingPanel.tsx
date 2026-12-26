// Floating DMX lighting panel (M1 dev surface): configure universe outputs
// (sACN / Art-Net), poke a channel, toggle blackout, and watch the live values
// streamed from the backend `dmx-monitor` event.

import { useEffect, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  dmxGetBlackout,
  dmxGetOutputs,
  dmxSetBlackout,
  dmxSetChannel,
  dmxSetOutputs,
} from "../../lib/commands";
import type { DmxUniverseSnapshot, OutputProtocol, UniverseOutput } from "../../lib/types";
import { FixturePatch } from "./FixturePatch";
import { FixtureDashboard } from "./FixtureDashboard";
import { GroupManager } from "./GroupManager";
import { DragNumber } from "../common/DragNumber";
import { Select } from "../common/Select";

export function LightingPanel({ onClose }: { onClose: () => void }) {
  const [outputs, setOutputs] = useState<UniverseOutput[]>([]);
  const [blackout, setBlackout] = useState(false);
  const [snapshot, setSnapshot] = useState<DmxUniverseSnapshot[]>([]);
  // Bumped when the fixture patch changes: groups and the dashboard reload.
  const [patchRev, setPatchRev] = useState(0);
  const [testUniverse, setTestUniverse] = useState(1);
  const [testAddress, setTestAddress] = useState(1);
  const [testValue, setTestValue] = useState(0);

  // Load the workspace's stored outputs (the backend already bound them to the
  // engine on workspace load), and pull the current blackout state.
  useEffect(() => {
    dmxGetOutputs().then(setOutputs).catch(console.error);
    dmxGetBlackout().then(setBlackout).catch(console.error);
  }, []);

  // Live monitor feed.
  useEffect(() => {
    const unlisten = listen<DmxUniverseSnapshot[]>("dmx-monitor", (e) => setSnapshot(e.payload));
    return () => { void unlisten.then((u) => u()).catch(console.error); };
  }, []);

  // Persist + push outputs through the workspace-backed command.
  const pushOutputs = (next: UniverseOutput[]) => {
    setOutputs(next);
    dmxSetOutputs(next).catch(console.error);
  };

  const updateOutput = (i: number, patch: Partial<UniverseOutput>) =>
    pushOutputs(outputs.map((o, j) => (j === i ? { ...o, ...patch } : o)));

  const addOutput = () =>
    pushOutputs([...outputs, { universe: outputs.length + 1, protocol: "Sacn", destination: null, enabled: true }]);
  // Art-Net counts universes from 0, Cued from 1: switching an output to
  // Art-Net sends Cued universe N to Art-Net universe N-1 unless set.

  const removeOutput = (i: number) => pushOutputs(outputs.filter((_, j) => j !== i));

  const toggleBlackout = () => {
    const next = !blackout;
    setBlackout(next);
    dmxSetBlackout(next).catch(console.error);
  };

  const poke = (universe: number, address: number, value: number) => {
    setTestUniverse(universe);
    setTestAddress(address);
    setTestValue(value);
    dmxSetChannel(universe, address, value).catch(console.error);
  };

  return (
    <div style={panelStyle} onClick={(e) => e.stopPropagation()}>
      {/* Header */}
      <div style={headerStyle}>
        <span style={{ color: blackout ? "#ef4444" : "#a855f7", fontSize: 10 }}>●</span>
        <span style={{ color: "var(--wc-text-secondary)", fontWeight: 600, fontSize: 12, flex: 1 }}>Lighting (DMX)</span>
        <button onClick={toggleBlackout} style={blackout ? blackoutOnBtn : blackoutOffBtn}>
          {blackout ? "BLACKOUT ON" : "Blackout"}
        </button>
        <button onClick={onClose} style={closeBtn}>✕</button>
      </div>

      <div style={{ overflowY: "auto", flex: 1, padding: "8px 10px", display: "flex", flexDirection: "column", gap: 12 }}>
        {/* Outputs */}
        <Section title="Universe outputs">
          {outputs.map((o, i) => (
            <div key={i} style={{ display: "flex", gap: 6, alignItems: "center" }}>
              <input
                type="checkbox"
                checked={o.enabled}
                onChange={(e) => updateOutput(i, { enabled: e.target.checked })}
                title="Enabled"
              />
              <label style={lblStyle}>U</label>
              <DragNumber min={1} max={63999} value={o.universe}
                onChange={(e) => updateOutput(i, { universe: Number(e.target.value) })}
                style={{ ...numStyle, width: 56, flexShrink: 0 }}
              />
              <Select
                value={o.protocol}
                onChange={(e) => {
                  const protocol = e.target.value as OutputProtocol;
                  updateOutput(i, protocol === "ArtNet" && o.artnet_universe == null
                    ? { protocol, artnet_universe: Math.max(0, o.universe - 1) }
                    : { protocol });
                }}
                style={{ ...selStyle, flex: "0 1 auto", minWidth: 0 }}
              >
                <option value="Sacn">sACN</option>
                <option value="ArtNet">Art-Net</option>
              </Select>
              {o.protocol === "ArtNet" && (
                <>
                  <label style={{ ...lblStyle, whiteSpace: "nowrap" }} title="Art-Net universe this is sent to (Art-Net counts from 0)">→ AN</label>
                  <DragNumber min={0} max={32767} value={o.artnet_universe ?? o.universe}
                    onChange={(e) => updateOutput(i, { artnet_universe: Number(e.target.value) })}
                    style={{ ...numStyle, width: 56, flexShrink: 0 }}
                    title="Art-Net universe (port-address). A node's first universe is 0."
                  />
                </>
              )}
              <input
                type="text"
                placeholder={o.protocol === "Sacn" ? "multicast" : "dest IP (required)"}
                value={o.destination ?? ""}
                onChange={(e) => updateOutput(i, { destination: e.target.value.trim() || null })}
                style={{ ...txtStyle, flex: 1, minWidth: 70 }}
              />
              <button onClick={() => removeOutput(i)} style={smallBtn} title="Remove">✕</button>
            </div>
          ))}
          <button onClick={addOutput} style={addBtn}>+ universe</button>
        </Section>

        {/* Fixtures */}
        <Section title="Fixtures (patch)">
          <FixturePatch onChanged={() => setPatchRev((n) => n + 1)} />
        </Section>

        {/* Groups */}
        <Section title="Groups">
          <GroupManager key={patchRev} />
        </Section>

        {/* Live dashboard */}
        <Section title="Dashboard (live)">
          <FixtureDashboard key={patchRev} snapshot={snapshot} />
        </Section>

        {/* Test channel */}
        <Section title="Test channel (no fade)">
          <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
            <label style={lblStyle}>U</label>
            <DragNumber min={1} value={testUniverse}
              onChange={(e) => poke(Number(e.target.value), testAddress, testValue)}
              style={{ ...numStyle, width: 48 }} />
            <label style={lblStyle}>ch</label>
            <DragNumber min={1} max={512} value={testAddress}
              onChange={(e) => poke(testUniverse, Number(e.target.value), testValue)}
              style={{ ...numStyle, width: 56 }} />
            <input type="range" min={0} max={255} value={testValue}
              onChange={(e) => poke(testUniverse, testAddress, Number(e.target.value))}
              style={{ flex: 1 }} />
            <span style={{ color: "var(--wc-text)", width: 30, textAlign: "right" }}>{testValue}</span>
          </div>
        </Section>

        {/* Monitor */}
        <Section title="Live output">
          {snapshot.length === 0 ? (
            <div style={{ color: "var(--wc-text-faint)", fontSize: 12 }}>No active universe yet — set a channel.</div>
          ) : (
            snapshot.map((u) => {
              const active = u.channels
                .map((v, idx) => ({ addr: idx + 1, v }))
                .filter((c) => c.v > 0);
              return (
                <div key={u.universe} style={{ marginBottom: 4 }}>
                  <span style={{ color: "#a855f7", fontWeight: 600 }}>U{u.universe}</span>
                  {active.length === 0 ? (
                    <span style={{ color: "var(--wc-text-faint)", marginLeft: 8 }}>all zero</span>
                  ) : (
                    <span style={{ marginLeft: 8, display: "inline-flex", flexWrap: "wrap", gap: 6 }}>
                      {active.map((c) => (
                        <span key={c.addr} style={chipStyle}>
                          <span style={{ color: "var(--wc-text-muted)" }}>{c.addr}</span>:
                          <span style={{ color: "var(--wc-text)" }}>{c.v}</span>
                        </span>
                      ))}
                    </span>
                  )}
                </div>
              );
            })
          )}
        </Section>
      </div>

      <div style={footerStyle}>
        Loopback test: point QLC+ / sACNView / OLA at this universe. sACN → multicast 239.255.0.U.
      </div>
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
      <div style={{ color: "var(--wc-text-muted)", fontSize: 10,  }}>{title}</div>
      {children}
    </div>
  );
}

const panelStyle: CSSProperties = {
  position: "fixed", bottom: 104, right: 16, width: 560, maxHeight: 560,
  background: "var(--wc-bg-deepest)", border: "1px solid var(--wc-border-strong)", borderRadius: 8,
  boxShadow: "0 8px 32px rgba(0,0,0,0.7)", zIndex: 9999,
  display: "flex", flexDirection: "column", fontFamily: "monospace", fontSize: 12,
};
const headerStyle: CSSProperties = {
  display: "flex", alignItems: "center", padding: "6px 10px",
  borderBottom: "1px solid var(--wc-border)", gap: 8, flexShrink: 0,
};
const footerStyle: CSSProperties = {
  padding: "4px 12px", borderTop: "1px solid var(--wc-border)", fontSize: 10, color: "var(--wc-text-faint)", flexShrink: 0,
};
const lblStyle: CSSProperties = { color: "var(--wc-text-muted)", fontSize: 11 };
const numStyle: CSSProperties = {
  background: "var(--wc-bg-app)", border: "1px solid var(--wc-border-strong)", borderRadius: 4, color: "var(--wc-text)", padding: "2px 4px", fontSize: 12,
};
const txtStyle: CSSProperties = { ...numStyle };
const selStyle: CSSProperties = { ...numStyle, cursor: "pointer" };
const chipStyle: CSSProperties = {
  background: "var(--wc-bg-app)", border: "1px solid var(--wc-border)", borderRadius: 4, padding: "0 5px", fontSize: 11,
};
const smallBtn: CSSProperties = {
  background: "none", border: "1px solid var(--wc-border-strong)", borderRadius: 4, color: "var(--wc-text-muted)", fontSize: 11, padding: "1px 6px", cursor: "pointer",
};
const addBtn: CSSProperties = { ...smallBtn, alignSelf: "flex-start", color: "#a855f7" };
const closeBtn: CSSProperties = {
  background: "none", border: "none", color: "var(--wc-text-muted)", fontSize: 16, cursor: "pointer", lineHeight: 1, padding: "0 2px",
};
const blackoutOffBtn: CSSProperties = {
  background: "none", border: "1px solid var(--wc-border-strong)", borderRadius: 4, color: "var(--wc-text-secondary)", fontSize: 11, padding: "1px 8px", cursor: "pointer",
};
const blackoutOnBtn: CSSProperties = {
  background: "#7f1d1d", border: "1px solid #ef4444", borderRadius: 4, color: "#fecaca", fontSize: 11, padding: "1px 8px", cursor: "pointer", fontWeight: 700,
};
