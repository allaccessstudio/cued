// Override Controls (QLab's Window → Override Controls): one switch per kind
// of show-control traffic. Switches start on at every launch and are not
// saved — see engine/overrides.rs.

import { useEffect } from "react";
import { useAlwaysAuditionStore } from "../../stores/alwaysAuditionStore";
import {
  OVERRIDE_HINTS,
  OVERRIDE_LABELS,
  useOverrideStore,
} from "../../stores/overrideStore";
import type { OverrideState } from "../../lib/types";

const INPUTS = new Set(["midi_in", "osc_in", "timecode_in"]);

function Switch({ o, onToggle }: { o: OverrideState; onToggle: (on: boolean) => void }) {
  return (
    <label
      style={{
        display: "grid", gridTemplateColumns: "auto 1fr", columnGap: 10, alignItems: "start",
        padding: "6px 0", cursor: "pointer",
      }}
    >
      <input
        type="checkbox"
        checked={o.enabled}
        onChange={(e) => onToggle(e.target.checked)}
        aria-label={OVERRIDE_LABELS[o.channel]}
        style={{ accentColor: "var(--wc-accent)", width: 14, height: 14, marginTop: 2 }}
      />
      <span>
        <span style={{ fontSize: 12, color: o.enabled ? "var(--wc-text)" : "var(--wc-danger, #e5484d)", fontWeight: o.enabled ? 400 : 600 }}>
          {OVERRIDE_LABELS[o.channel]}{o.enabled ? "" : " — off"}
        </span>
        <span style={{ display: "block", fontSize: 11, color: "var(--wc-text-faint)" }}>
          {OVERRIDE_HINTS[o.channel]}
        </span>
      </span>
    </label>
  );
}

/** Floating, non-modal panel: the show keeps running and stays clickable. */
export function OverridesPanel() {
  const { overrides, panelOpen, load, set, setPanelOpen } = useOverrideStore();
  useEffect(() => {
    if (panelOpen) void load();
  }, [panelOpen, load]);
  if (!panelOpen) return null;

  const inputs = overrides.filter((o) => INPUTS.has(o.channel));
  const outputs = overrides.filter((o) => !INPUTS.has(o.channel));
  const anyOff = overrides.some((o) => !o.enabled);
  const heading = { fontSize: 11, color: "var(--wc-text-muted)", margin: "8px 0 2px" } as const;

  return (
    <div
      role="dialog"
      aria-label="Override Controls"
      style={{
        position: "fixed", right: 16, bottom: 48, zIndex: 9000, width: 300,
        background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
        borderRadius: 8, boxShadow: "0 8px 24px rgba(0,0,0,0.5)", padding: "10px 14px 12px",
      }}
    >
      <div style={{ display: "flex", alignItems: "center", marginBottom: 2 }}>
        <span style={{ fontSize: 13, fontWeight: 600, color: "var(--wc-text)" }}>Override Controls</span>
        <button
          onClick={() => setPanelOpen(false)}
          aria-label="Close Override Controls"
          style={{ marginLeft: "auto", background: "transparent", border: "none", color: "var(--wc-text-muted)", cursor: "pointer", fontSize: 14 }}
        >
          ×
        </button>
      </div>
      <div style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
        Untick to stop that traffic without editing cues. Everything is back on next time Cued starts.
      </div>
      <div style={heading}>Inputs</div>
      {inputs.map((o) => <Switch key={o.channel} o={o} onToggle={(on) => void set(o.channel, on)} />)}
      <div style={heading}>Outputs</div>
      {outputs.map((o) => <Switch key={o.channel} o={o} onToggle={(on) => void set(o.channel, on)} />)}
      {anyOff && (
        <button
          onClick={() => overrides.filter((o) => !o.enabled).forEach((o) => void set(o.channel, true))}
          style={{
            marginTop: 8, width: "100%", background: "transparent",
            border: "1px solid var(--wc-border-strong)", borderRadius: 6,
            color: "var(--wc-text-secondary)", cursor: "pointer", fontSize: 12, padding: "5px 0",
          }}
        >
          Turn everything back on
        </button>
      )}
    </div>
  );
}

/** Banner while any override is off, so a blocked output is never a surprise. */
export function OverridesBanner() {
  const overrides = useOverrideStore((s) => s.overrides);
  const setPanelOpen = useOverrideStore((s) => s.setPanelOpen);
  const off = overrides.filter((o) => !o.enabled);
  if (off.length === 0) return null;
  const names = off.map((o) => OVERRIDE_LABELS[o.channel]);
  return (
    <div className="cued-health" data-level="warning" role="status">
      <span aria-hidden style={{ flexShrink: 0, fontSize: 10 }}>⚠</span>
      <span className="msg">
        Overridden off: {names.join(", ")}.
      </span>
      <button onClick={() => setPanelOpen(true)}>Override Controls</button>
    </div>
  );
}

/** While Always Audition is on: say so, and offer the way back. */
export function AlwaysAuditionBanner() {
  const on = useAlwaysAuditionStore((s) => s.on);
  const error = useAlwaysAuditionStore((s) => s.error);
  const setOn = useAlwaysAuditionStore((s) => s.set);
  const clearError = useAlwaysAuditionStore((s) => s.clearError);
  if (error) {
    return (
      <div className="cued-health" data-level="warning" role="alert">
        <span aria-hidden style={{ flexShrink: 0, fontSize: 10 }}>⚠</span>
        <span className="msg">Always Audition couldn't start: {error}</span>
        <button onClick={clearError}>Dismiss</button>
      </div>
    );
  }
  if (!on) return null;
  return (
    <div className="cued-health" data-level="warning" role="status">
      <span aria-hidden style={{ flexShrink: 0, fontSize: 10 }}>🎧</span>
      <span className="msg">
        Always Audition is on: cue sound plays on the audition output only, not the show outputs.
        Pictures, lights and network still go out.
      </span>
      <button onClick={() => void setOn(false)}>Turn off</button>
    </div>
  );
}
