// Hotkey trigger for one cue (QLab's "Hotkey" trigger): press "Record", then
// the key. Cmd/Ctrl combos and the transport keys (Space, Escape, …) are
// refused so a cue can never take over GO or Panic.

import { useEffect, useState } from "react";
import { getCueHotkey, setCueHotkey } from "../../lib/commands";
import { comboFromEvent, comboLabel, isReservedCombo } from "../../lib/hotkeys";

const btn: React.CSSProperties = {
  padding: "3px 10px",
  background: "var(--wc-bg-surface)",
  border: "1px solid var(--wc-border-strong)",
  borderRadius: 4,
  color: "var(--wc-text-secondary)",
  fontSize: 12,
  cursor: "pointer",
};

export function HotkeyTriggerSection({ cueId, onSave }: { cueId: string; onSave?: () => void }) {
  const [hotkey, setHotkey] = useState<string | null>(null);
  const [recording, setRecording] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setRecording(false);
    setError(null);
    getCueHotkey(cueId).then(setHotkey).catch(() => setHotkey(null));
  }, [cueId]);

  useEffect(() => {
    if (!recording) return;
    const onKey = async (e: KeyboardEvent) => {
      // Capture phase + stopPropagation: the key being recorded must not
      // also fire GO or another cue's hotkey.
      e.preventDefault();
      e.stopPropagation();
      if (e.key === "Escape" && !e.shiftKey && !e.altKey) {
        setRecording(false);
        return;
      }
      const combo = comboFromEvent(e);
      if (!combo) {
        if (e.ctrlKey || e.metaKey) setError("Cmd/Ctrl shortcuts belong to the menus — pick another key.");
        return; // a bare modifier: wait for the real key
      }
      if (isReservedCombo(combo)) {
        setError(`${combo} is used by Cued itself (GO, Stop, Pause…). Add Shift or Alt, or pick another key.`);
        return;
      }
      setRecording(false);
      setError(null);
      try {
        await setCueHotkey(cueId, combo);
        setHotkey(combo);
        onSave?.();
      } catch (err) {
        setError(String(err));
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [recording, cueId, onSave]);

  const clear = async () => {
    await setCueHotkey(cueId, null).catch(console.error);
    setHotkey(null);
    onSave?.();
  };

  return (
    <div style={{ marginTop: 18, paddingTop: 12, borderTop: "1px solid var(--wc-border)" }}>
      <div style={{ fontSize: 12, fontWeight: 600, color: "var(--wc-text)", marginBottom: 8 }}>
        Hotkey Trigger
      </div>
      <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
        <span
          style={{
            minWidth: 90, padding: "3px 8px", borderRadius: 4, fontSize: 12, fontFamily: "monospace",
            border: "1px solid var(--wc-border-strong)",
            color: hotkey ? "var(--wc-text)" : "var(--wc-text-faint)",
            background: recording ? "rgba(251,191,36,0.12)" : "var(--wc-bg-app)",
          }}
        >
          {recording ? "Press a key…" : hotkey ? comboLabel(hotkey) : "None"}
        </span>
        <button style={btn} onClick={() => { setError(null); setRecording((r) => !r); }}>
          {recording ? "Cancel" : "Record"}
        </button>
        {hotkey && !recording && (
          <button style={{ ...btn, color: "#ef4444" }} onClick={() => void clear()}>Clear</button>
        )}
      </div>
      {error && <div style={{ fontSize: 11, color: "#f87171", marginTop: 6 }}>{error}</div>}
      <p style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 6 }}>
        Pressing the key starts this cue, like a MIDI trigger. Works while the main window has focus
        and no text field is being edited.
      </p>
    </div>
  );
}
