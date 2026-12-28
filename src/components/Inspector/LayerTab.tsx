// Layer tab for visual cues (Video / Image / Camera): which output the cue
// plays on and how it composites with the other layers there — stacking
// order, opacity, blend mode.

import type { BlendMode, ColorAdjust, KeyMode, CameraCueData, ImageCueData, LayerStyle, VideoCueData } from "../../lib/types";
import { DEFAULT_COLOR_ADJUST, DEFAULT_LAYER_STYLE } from "../../lib/types";
import { NumberInput, Section, SliderRow, ToggleRow, inputStyle } from "./Field";
import { Select } from "../common/Select";
import { OutputPicker } from "./OutputPicker";

export const BLEND_MODES: { value: BlendMode; label: string }[] = [
  { value: "normal", label: "Normal" },
  { value: "add", label: "Add" },
  { value: "multiply", label: "Multiply" },
  { value: "screen", label: "Screen" },
  { value: "overlay", label: "Overlay" },
  { value: "soft_light", label: "Soft Light" },
  { value: "hard_light", label: "Hard Light" },
  { value: "darken", label: "Darken" },
  { value: "lighten", label: "Lighten" },
  { value: "color_dodge", label: "Color Dodge" },
  { value: "color_burn", label: "Color Burn" },
  { value: "difference", label: "Difference" },
  { value: "exclusion", label: "Exclusion" },
  { value: "subtract", label: "Subtract" },
];

export function LayerTab({
  cue,
  onSave,
}: {
  cue: VideoCueData | ImageCueData | CameraCueData;
  onSave: (p: Partial<VideoCueData | ImageCueData | CameraCueData>) => void;
}) {
  const layerStyle: LayerStyle = cue.layer_style ?? DEFAULT_LAYER_STYLE;
  const patch = (partial: Partial<LayerStyle>) =>
    onSave({ layer_style: { ...layerStyle, ...partial } });
  const color: ColorAdjust = { ...DEFAULT_COLOR_ADJUST, ...layerStyle.color };
  const patchColor = (partial: Partial<ColorAdjust>) => patch({ color: { ...color, ...partial } });
  const colorChanged = JSON.stringify(color) !== JSON.stringify(DEFAULT_COLOR_ADJUST);

  return (
    <>
    <Section
      title="Compositing"
      hint="Visual cues stack as layers on the output; changes apply live."
    >
      <OutputPicker value={cue.output_id ?? null} onChange={(output_id) => onSave({ output_id })} />
      <ToggleRow
        label="Automatic layer order (newest on top)"
        checked={layerStyle.layer === null}
        onToggle={(v) => patch({ layer: v ? null : 500 })}
      />
      {layerStyle.layer !== null && (
        <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 10, paddingLeft: 23 }}>
          <span style={{ fontSize: 12, color: "var(--wc-text-secondary)" }}>Layer (1–1000, higher = in front)</span>
          <NumberInput
            value={layerStyle.layer}
            step={1}
            min={1}
            max={1000}
            width={80}
            onCommit={(v) => patch({ layer: Math.round(v) })}
          />
        </div>
      )}
      <SliderRow
        label="Opacity"
        value={layerStyle.opacity}
        min={0}
        max={1}
        step={0.01}
        format={(v) => `${Math.round(v * 100)}%`}
        onChange={(v) => patch({ opacity: v })}
      />
      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 10 }}>
        <label style={{ width: 100, color: "var(--wc-text-secondary)", flexShrink: 0, fontSize: 12 }}>
          Blend Mode
        </label>
        <Select
          style={{ ...inputStyle, cursor: "pointer" }}
          value={layerStyle.blend_mode}
          onChange={(e) => patch({ blend_mode: e.target.value as BlendMode })}
        >
          {BLEND_MODES.map((m) => (
            <option key={m.value} value={m.value}>{m.label}</option>
          ))}
        </Select>
      </div>
    </Section>
    <Section title="Effects" hint="Applied to this layer on the output before blending; changes apply live.">
      <EffectsControls color={color} patchColor={patchColor} />
      <button className="cued-quick outlined" disabled={!colorChanged} onClick={() => patch({ color: undefined })}>
        Reset effects
      </button>
    </Section>
    </>
  );
}

/** The effect sliders, keying included (also used by the Fade cue). */
export function EffectsControls({
  color,
  patchColor,
}: {
  color: ColorAdjust;
  patchColor: (partial: Partial<ColorAdjust>) => void;
}) {
  return (
    <>
      <SliderRow label="Brightness" value={color.brightness} min={-1} max={1} step={0.01}
        format={(v) => `${v > 0 ? "+" : ""}${Math.round(v * 100)}`} onChange={(v) => patchColor({ brightness: v })} />
      <SliderRow label="Contrast" value={color.contrast} min={0} max={2} step={0.01}
        format={(v) => `${Math.round(v * 100)}%`} onChange={(v) => patchColor({ contrast: v })} />
      <SliderRow label="Saturation" value={color.saturation} min={0} max={2} step={0.01}
        format={(v) => `${Math.round(v * 100)}%`} onChange={(v) => patchColor({ saturation: v })} />
      <SliderRow label="Hue" value={color.hue} min={-180} max={180} step={1}
        format={(v) => `${Math.round(v)}°`} onChange={(v) => patchColor({ hue: v })} />
      <SliderRow label="Gamma" value={color.gamma} min={0.2} max={5} step={0.01}
        format={(v) => v.toFixed(2)} onChange={(v) => patchColor({ gamma: v })} />
      <SliderRow label="Blur" value={color.blur} min={0} max={64} step={0.5}
        format={(v) => `${v.toFixed(1)} px`} onChange={(v) => patchColor({ blur: v })} />
      <SliderRow label="Sepia" value={color.sepia ?? 0} min={0} max={1} step={0.01}
        format={(v) => `${Math.round(v * 100)}%`} onChange={(v) => patchColor({ sepia: v })} />
      <SliderRow label="Posterize" value={color.posterize ?? 0} min={0} max={32} step={1}
        format={(v) => (v < 2 ? "Off" : `${Math.round(v)} levels`)} onChange={(v) => patchColor({ posterize: v < 2 ? 0 : v })} />
      <SliderRow label="Pixelate" value={color.pixelate ?? 0} min={0} max={128} step={1}
        format={(v) => (v < 1 ? "Off" : `${Math.round(v)} px`)} onChange={(v) => patchColor({ pixelate: v })} />
      <SliderRow label="Vignette" value={color.vignette ?? 0} min={0} max={1} step={0.01}
        format={(v) => `${Math.round(v * 100)}%`} onChange={(v) => patchColor({ vignette: v })} />
      <ToggleRow label="Invert" checked={color.invert} onToggle={(v) => patchColor({ invert: v })} />
      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 10 }}>
        <label style={{ width: 100, color: "var(--wc-text-secondary)", flexShrink: 0, fontSize: 12 }}>
          Key
        </label>
        <Select
          style={{ ...inputStyle, cursor: "pointer" }}
          value={color.key}
          onChange={(e) => patchColor({ key: e.target.value as KeyMode })}
        >
          <option value="none">None</option>
          <option value="chroma">Chroma key (colour)</option>
          <option value="luma">Luma key (cut dark areas)</option>
        </Select>
        {color.key === "chroma" && (
          <input
            type="color"
            aria-label="Key colour"
            value={rgbToHex(color.key_color)}
            onChange={(e) => patchColor({ key_color: hexToRgb(e.target.value) })}
            style={{ width: 32, height: 24, padding: 0, border: "none", background: "none", cursor: "pointer" }}
          />
        )}
      </div>
      {color.key !== "none" && (
        <>
          <SliderRow label="Threshold" value={color.key_threshold} min={0} max={1} step={0.01}
            format={(v) => `${Math.round(v * 100)}%`} onChange={(v) => patchColor({ key_threshold: v })} />
          <SliderRow label="Softness" value={color.key_softness} min={0} max={1} step={0.01}
            format={(v) => `${Math.round(v * 100)}%`} onChange={(v) => patchColor({ key_softness: v })} />
        </>
      )}
    </>
  );
}

export function rgbToHex(c: [number, number, number]): string {
  return "#" + c.map((v) => Math.round(Math.min(1, Math.max(0, v)) * 255).toString(16).padStart(2, "0")).join("");
}

export function hexToRgb(hex: string): [number, number, number] {
  const n = parseInt(hex.replace("#", ""), 16);
  return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
}
