// "Start on the beat" for one cue, and the Cue List's tempo it uses: GO on
// this cue waits for the next beat or bar of the music (show/tempo.rs).

import { useEffect, useState } from "react";
import { getCueBeatSettings, setCueQuantize, setCueListTempo } from "../../lib/commands";
import type { BeatSettings, Quantize, TempoGrid } from "../../lib/types";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { flattenCues } from "../../lib/cueTree";
import { Select } from "../common/Select";

const field: React.CSSProperties = {
  padding: "3px 6px", borderRadius: 4, fontSize: 12,
  border: "1px solid var(--wc-border-strong)",
  background: "var(--wc-bg-app)", color: "var(--wc-text)",
};
const label: React.CSSProperties = { fontSize: 12, color: "var(--wc-text-secondary)", width: 92 };

export function BeatSection({ cueId, onSave }: { cueId: string; onSave?: () => void }) {
  const [settings, setSettings] = useState<BeatSettings | null>(null);
  const cues = flattenCues(useWorkspaceStore((s) => s.cues));

  const reload = () => getCueBeatSettings(cueId).then(setSettings).catch(() => setSettings(null));
  useEffect(() => { void reload(); }, [cueId]); // eslint-disable-line react-hooks/exhaustive-deps

  if (!settings) return null;
  const tempo: TempoGrid = settings.tempo ?? { bpm: 120, beats_per_bar: 4, anchor_cue: null };

  const saveQuantize = async (q: Quantize | null) => {
    await setCueQuantize(cueId, q).catch(console.error);
    // The first quantized cue gives the list a tempo to edit.
    if (q && !settings.tempo) await setCueListTempo(tempo).catch(console.error);
    await reload();
    onSave?.();
  };
  const saveTempo = async (t: TempoGrid) => {
    await setCueListTempo(t).catch(console.error);
    await reload();
    onSave?.();
  };

  return (
    <div style={{ marginTop: 18, paddingTop: 12, borderTop: "1px solid var(--wc-border)" }}>
      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 8 }}>
        <span style={{ fontSize: 13, color: "var(--wc-text)" }}>Start on the beat</span>
        <Select
          value={settings.quantize ?? "off"}
          onChange={(e) => void saveQuantize(e.target.value === "off" ? null : (e.target.value as Quantize))}
          style={{ ...field, width: 150 }}
        >
          <option value="off">Off — GO starts it at once</option>
          <option value="beat">On the next beat</option>
          <option value="bar">On the next bar</option>
        </Select>
      </div>
      {settings.quantize && (
        <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <div style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
            Tempo of this cue list (shared by every cue that starts on the beat):
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <span style={label}>Tempo</span>
            <input
              type="number" min={20} max={400} step={0.5}
              value={tempo.bpm}
              aria-label="Beats per minute"
              onChange={(e) => {
                const bpm = Number(e.target.value);
                if (Number.isFinite(bpm) && bpm >= 20 && bpm <= 400) void saveTempo({ ...tempo, bpm });
              }}
              style={{ ...field, width: 72 }}
            />
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>BPM</span>
            <input
              type="number" min={1} max={16} step={1}
              value={tempo.beats_per_bar}
              aria-label="Beats per bar"
              onChange={(e) => {
                const n = Math.round(Number(e.target.value));
                if (n >= 1 && n <= 16) void saveTempo({ ...tempo, beats_per_bar: n });
              }}
              style={{ ...field, width: 52, marginLeft: 8 }}
            />
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>beats a bar</span>
          </div>
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <span style={label}>Beat 1 is when</span>
            <Select
              value={tempo.anchor_cue ?? ""}
              onChange={(e) => void saveTempo({ ...tempo, anchor_cue: e.target.value || null })}
              style={{ ...field, flex: 1 }}
            >
              <option value="">Pick the music cue…</option>
              {cues
                .filter((c) => c.id !== cueId)
                .map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.number ? `${c.number} — ` : ""}{c.name || "(untitled)"} starts
                  </option>
                ))}
            </Select>
          </div>
          <div style={{ fontSize: 11, color: tempo.anchor_cue ? "var(--wc-text-faint)" : "#f87171" }}>
            {!tempo.anchor_cue
              ? "Pick the cue whose start is beat 1 (the backing track or click). Until then GO starts this cue at once."
              : settings.running
                ? "The music is playing: GO on this cue waits for the beat."
                : "While that cue isn't playing, GO starts this cue at once."}
          </div>
        </div>
      )}
    </div>
  );
}
