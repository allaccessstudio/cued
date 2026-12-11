// Object audio: drag the sound around a plan of the speakers. Cued turns the
// position into the cue's level matrix (DBAP panning, any speaker layout), so
// it applies live while the cue plays and saves with the show.
import { useCallback, useEffect, useRef, useState } from "react";
import {
  objectAudioMatrix, objectAudioPlan, setOutputPatchSpeakers,
  type AudioObject, type ObjectAudioPlan,
} from "../../lib/commands";
import type { AudioCueData } from "../../lib/types";

const SIZE = 220;
const PAD = 16;
const toPx = (v: number) => PAD + ((v + 1) / 2) * (SIZE - 2 * PAD);
const toPxY = (v: number) => PAD + ((1 - v) / 2) * (SIZE - 2 * PAD);
const clamp = (v: number) => Math.max(-1, Math.min(1, v));
const DEFAULT_OBJECT: AudioObject = { x: 0, y: 0.5, spread: 0.2, width: 0.5 };

export function ObjectAudioPad({ cue, onSave }: {
  cue: AudioCueData;
  onSave: (p: Partial<AudioCueData>) => void;
}) {
  const [plan, setPlan] = useState<ObjectAudioPlan | null>(null);
  const [obj, setObj] = useState<AudioObject | null>(cue.object ?? null);
  const [editSpeakers, setEditSpeakers] = useState(false);
  const [speakers, setSpeakers] = useState<[number, number][]>([]);
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<{ kind: "object" } | { kind: "speaker"; index: number } | null>(null);
  const lastSend = useRef(0);

  const loadPlan = useCallback(() => {
    objectAudioPlan(cue.id).then((p) => { setPlan(p); setSpeakers(p.speakers); }).catch(console.error);
  }, [cue.id]);
  useEffect(loadPlan, [loadPlan]);
  useEffect(() => { setObj(cue.object ?? null); }, [cue.id, cue.object]);

  const commit = useCallback(async (o: AudioObject) => {
    try {
      const level_matrix = await objectAudioMatrix(cue.id, o);
      onSave({ object: o, level_matrix } as Partial<AudioCueData>);
    } catch (e) { console.error(e); }
  }, [cue.id, onSave]);

  const pointFrom = (e: React.PointerEvent): [number, number] => {
    const r = svg.current!.getBoundingClientRect();
    const sx = ((e.clientX - r.left) / r.width) * SIZE;
    const sy = ((e.clientY - r.top) / r.height) * SIZE;
    return [clamp(((sx - PAD) / (SIZE - 2 * PAD)) * 2 - 1), clamp(1 - ((sy - PAD) / (SIZE - 2 * PAD)) * 2)];
  };

  const onMove = (e: React.PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    const [x, y] = pointFrom(e);
    if (d.kind === "object" && obj) {
      const next = { ...obj, x, y };
      setObj(next);
      // Live while dragging, about 20 updates a second.
      const now = performance.now();
      if (now - lastSend.current > 50) { lastSend.current = now; void commit(next); }
    } else if (d.kind === "speaker") {
      setSpeakers((s) => s.map((p, i) => (i === d.index ? [x, y] : p)));
    }
  };

  const onUp = () => {
    const d = drag.current;
    drag.current = null;
    if (d?.kind === "object" && obj) void commit(obj);
    if (d?.kind === "speaker" && plan?.patch_id) {
      void setOutputPatchSpeakers(plan.patch_id, speakers).then(() => obj && commit(obj)).catch(console.error);
    }
  };

  if (!plan) return null;
  const enabled = obj !== null;
  const nudge = (dx: number, dy: number) => {
    if (!obj) return;
    const next = { ...obj, x: clamp(obj.x + dx), y: clamp(obj.y + dy) };
    setObj(next);
    void commit(next);
  };

  return (
    <div style={{ marginTop: 12, paddingTop: 10, borderTop: "1px solid var(--wc-border)" }}>
      <label style={{ display: "flex", gap: 6, alignItems: "center", fontSize: 12, fontWeight: 600, color: "var(--wc-text-secondary)" }}>
        <input type="checkbox" checked={enabled} onChange={(e) => {
          if (e.target.checked) { setObj(DEFAULT_OBJECT); void commit(DEFAULT_OBJECT); }
          else { setObj(null); onSave({ object: null, level_matrix: null } as Partial<AudioCueData>); }
        }} />
        Object audio: place the sound on the speaker plan
      </label>
      {enabled && (
        <div style={{ display: "flex", gap: 14, marginTop: 8, alignItems: "flex-start" }}>
          <svg
            ref={svg} viewBox={`0 0 ${SIZE} ${SIZE}`} width={SIZE} height={SIZE}
            style={{ background: "var(--wc-bg-app)", border: "1px solid var(--wc-border-strong)", borderRadius: 6, touchAction: "none", flexShrink: 0 }}
            onPointerMove={onMove} onPointerUp={onUp} onPointerLeave={onUp}
            onPointerDown={(e) => {
              if (editSpeakers || !obj) return;
              (e.target as Element).setPointerCapture?.(e.pointerId);
              drag.current = { kind: "object" };
              onMove(e);
            }}
            aria-label={`Speaker plan for ${plan.patch_name}`}
          >
            <text x={SIZE / 2} y={11} textAnchor="middle" fontSize={9} fill="var(--wc-text-muted)">STAGE</text>
            <text x={SIZE / 2} y={SIZE - 3} textAnchor="middle" fontSize={9} fill="var(--wc-text-muted)">HOUSE</text>
            <rect x={PAD} y={PAD} width={SIZE - 2 * PAD} height={SIZE - 2 * PAD} fill="none" stroke="var(--wc-border)" strokeDasharray="3 3" />
            {obj && (
              <circle cx={toPx(obj.x)} cy={toPxY(obj.y)} r={10 + obj.spread * 40} fill="#a855f7" opacity={0.12} pointerEvents="none" />
            )}
            {speakers.map(([x, y], i) => (
              <g key={i} transform={`translate(${toPx(x)} ${toPxY(y)})`}
                style={{ cursor: editSpeakers ? "grab" : "default" }}
                onPointerDown={(e) => {
                  if (!editSpeakers) return;
                  e.stopPropagation();
                  (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
                  drag.current = { kind: "speaker", index: i };
                }}>
                <rect x={-8} y={-8} width={16} height={16} rx={3}
                  fill={editSpeakers ? "var(--wc-accent)" : "var(--wc-bg-surface)"} stroke="var(--wc-border-strong)" />
                <text y={4} textAnchor="middle" fontSize={9} fill="var(--wc-text)">{plan.channel_numbers[i] ?? i + 1}</text>
              </g>
            ))}
            {obj && (
              <circle
                cx={toPx(obj.x)} cy={toPxY(obj.y)} r={7} fill="#c084fc" stroke="#fff" strokeWidth={1.5}
                tabIndex={0} role="slider" aria-label="Sound position (arrow keys move it)"
                aria-valuetext={`x ${obj.x.toFixed(2)}, y ${obj.y.toFixed(2)}`}
                onKeyDown={(e) => {
                  const step = e.shiftKey ? 0.2 : 0.05;
                  const moves: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
                  const m = moves[e.key];
                  if (m) { e.preventDefault(); e.stopPropagation(); nudge(m[0], m[1]); }
                }}
                style={{ cursor: editSpeakers ? "default" : "grab", outline: "none" }}
              />
            )}
          </svg>
          <div style={{ flex: 1, minWidth: 0, fontSize: 12 }}>
            <div style={{ color: "var(--wc-text-muted)", marginBottom: 8 }}>
              {plan.patch_name}: {speakers.length} speakers. Drag the dot, or use the arrow keys. It moves live while the cue plays.
            </div>
            {obj && (
              <>
                <label style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 6 }}>
                  <span style={{ width: 54, color: "var(--wc-text-secondary)" }}>Spread</span>
                  <input type="range" min={0} max={1} step={0.01} value={obj.spread} style={{ flex: 1 }}
                    onChange={(e) => setObj({ ...obj, spread: Number(e.target.value) })}
                    onPointerUp={() => void commit(obj)} onKeyUp={() => void commit(obj)} />
                </label>
                {plan.source_channels > 1 && (
                  <label style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 6 }}>
                    <span style={{ width: 54, color: "var(--wc-text-secondary)" }}>Width</span>
                    <input type="range" min={0} max={2} step={0.01} value={obj.width} style={{ flex: 1 }}
                      onChange={(e) => setObj({ ...obj, width: Number(e.target.value) })}
                      onPointerUp={() => void commit(obj)} onKeyUp={() => void commit(obj)} />
                  </label>
                )}
              </>
            )}
            {plan.patch_id ? (
              <div style={{ display: "flex", gap: 6, marginTop: 8 }}>
                <button className="cued-quick outlined" aria-pressed={editSpeakers} onClick={() => setEditSpeakers((v) => !v)}>
                  {editSpeakers ? "Done moving speakers" : "Move speakers"}
                </button>
                <button className="cued-quick outlined" onClick={() => void setOutputPatchSpeakers(plan.patch_id!, []).then(() => { loadPlan(); if (obj) void commit(obj); })}>
                  Reset layout
                </button>
              </div>
            ) : (
              <div style={{ color: "var(--wc-text-muted)", marginTop: 8 }}>
                Add an output patch (Preferences → Audio) to place your own speakers.
              </div>
            )}
            <div style={{ color: "var(--wc-text-muted)", marginTop: 8, fontSize: 11 }}>
              Speaker positions belong to the patch, so every cue on it shares them.
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
