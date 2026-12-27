// Sound-level trigger for one cue: start it when an input gets loud (a door
// slam, a clap, a line). Fired by the backend event loop, which also sends
// the live level shown here so the threshold can be set by ear.

import { useEffect, useState } from "react";
import {
  getCueLevelTrigger,
  setCueLevelTrigger,
  listInputPatches,
  levelTriggerInputUnavailable,
} from "../../lib/commands";
import { listenHere } from "../../lib/windowEvents";
import type { InputPatch, LevelTrigger } from "../../lib/types";
import { Select } from "../common/Select";

const field: React.CSSProperties = {
  padding: "3px 6px", borderRadius: 4, fontSize: 12,
  border: "1px solid var(--wc-border-strong)",
  background: "var(--wc-bg-app)", color: "var(--wc-text)",
};

/** dBFS → 0…1 across the meter (−60…0 dB). */
const meterFraction = (db: number) => Math.max(0, Math.min(1, (db + 60) / 60));

export function LevelTriggerSection({ cueId, onSave }: { cueId: string; onSave?: () => void }) {
  const [trigger, setTrigger] = useState<LevelTrigger | null>(null);
  const [patches, setPatches] = useState<InputPatch[]>([]);
  const [level, setLevel] = useState<number | null>(null);
  const [unavailable, setUnavailable] = useState(false);

  useEffect(() => {
    getCueLevelTrigger(cueId).then(setTrigger).catch(() => setTrigger(null));
    listInputPatches().then(setPatches).catch(() => setPatches([]));
  }, [cueId]);

  useEffect(() => {
    if (!trigger) {
      setLevel(null);
      return;
    }
    const unlisten = listenHere<{ levels: Record<string, number> }>("level-trigger-meters", (e) => {
      const db = e.payload.levels[cueId];
      if (db !== undefined) setLevel(db);
    });
    // The device may fail to open; ask again shortly after a change.
    const t = setTimeout(() => {
      levelTriggerInputUnavailable(trigger.input_patch_id).then(setUnavailable).catch(() => {});
    }, 1500);
    return () => {
      clearTimeout(t);
      void unlisten.then((u) => u());
    };
  }, [cueId, trigger]);

  const save = async (t: LevelTrigger | null) => {
    setTrigger(t);
    await setCueLevelTrigger(cueId, t).catch(console.error);
    onSave?.();
  };

  const patch = trigger ? patches.find((p) => p.id === trigger.input_patch_id) : undefined;

  return (
    <div style={{ marginTop: 18, paddingTop: 12, borderTop: "1px solid var(--wc-border)" }}>
      <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 13, color: "var(--wc-text)", marginBottom: 8, cursor: patches.length ? "pointer" : "default" }}>
        <input
          type="checkbox"
          checked={trigger !== null}
          disabled={!trigger && patches.length === 0}
          onChange={(e) =>
            void save(
              e.target.checked && patches[0]
                ? { input_patch_id: patches[0].id, channel: null, threshold_db: -20, rearm_ms: 1000 }
                : null,
            )
          }
          style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
        />
        Sound level trigger
      </label>
      {!trigger && patches.length === 0 && (
        <div style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
          Add an Input Patch in Preferences → Audio to start this cue from a sound.
        </div>
      )}
      {trigger && (
        <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <span style={{ fontSize: 12, color: "var(--wc-text-secondary)", width: 64 }}>Listen to</span>
            <Select
              value={trigger.input_patch_id}
              onChange={(e) => void save({ ...trigger, input_patch_id: e.target.value, channel: null })}
              style={{ ...field, flex: 1 }}
            >
              {patches.map((p) => (
                <option key={p.id} value={p.id}>{p.name}</option>
              ))}
              {!patch && <option value={trigger.input_patch_id}>(deleted patch)</option>}
            </Select>
            <Select
              value={trigger.channel === null ? "any" : String(trigger.channel)}
              onChange={(e) =>
                void save({ ...trigger, channel: e.target.value === "any" ? null : Number(e.target.value) })
              }
              style={{ ...field, width: 96 }}
            >
              <option value="any">Any channel</option>
              {(patch?.channels ?? []).map((c, i) => (
                <option key={i} value={i}>Channel {c + 1}</option>
              ))}
            </Select>
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <span style={{ fontSize: 12, color: "var(--wc-text-secondary)", width: 64 }}>Fires at</span>
            <input
              type="range"
              min={-60}
              max={0}
              step={1}
              value={trigger.threshold_db}
              aria-label="Threshold (dB)"
              onChange={(e) => setTrigger({ ...trigger, threshold_db: Number(e.target.value) })}
              onPointerUp={() => void save(trigger)}
              onKeyUp={() => void save(trigger)}
              style={{ flex: 1, accentColor: "var(--wc-accent)" }}
            />
            <span style={{ fontSize: 12, fontFamily: "monospace", width: 52, textAlign: "right", color: "var(--wc-text)" }}>
              {trigger.threshold_db.toFixed(0)} dB
            </span>
          </div>
          {/* Live level against the threshold mark, so it can be set by ear. */}
          <div
            aria-label="Input level"
            style={{ position: "relative", height: 8, marginLeft: 72, marginRight: 60, borderRadius: 2, background: "var(--wc-bg-deepest)", overflow: "hidden" }}
          >
            <div
              style={{
                position: "absolute", inset: 0, right: "auto",
                width: `${meterFraction(level ?? -120) * 100}%`,
                background: (level ?? -120) >= trigger.threshold_db ? "var(--wc-warn-fg, #f5d90a)" : "var(--wc-accent)",
              }}
            />
            <div
              style={{
                position: "absolute", top: 0, bottom: 0, width: 2,
                left: `calc(${meterFraction(trigger.threshold_db) * 100}% - 1px)`,
                background: "var(--wc-text-bright)",
              }}
            />
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <span style={{ fontSize: 12, color: "var(--wc-text-secondary)", width: 64 }}>Re-arm</span>
            <input
              type="number"
              min={0}
              max={60}
              step={0.1}
              value={trigger.rearm_ms / 1000}
              aria-label="Re-arm after quiet (seconds)"
              onChange={(e) => {
                const s = Number(e.target.value);
                if (Number.isFinite(s) && s >= 0) void save({ ...trigger, rearm_ms: Math.round(s * 1000) });
              }}
              style={{ ...field, width: 64 }}
            />
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>s of quiet before it can fire again</span>
          </div>
          {unavailable && (
            <div style={{ fontSize: 11, color: "#f87171" }}>
              Can't listen to this input right now — check that the device is connected.
            </div>
          )}
        </div>
      )}
    </div>
  );
}
