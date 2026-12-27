import { useState, useEffect, useRef } from "react";
import type { TextCueData, TextLook, TextPosition } from "../../lib/types";
import { DEFAULT_TEXT_LOOK } from "../../lib/types";
import { listSystemFonts } from "../../lib/commands";
import { Field, inputStyle } from "./Field";
import { DragNumber } from "../common/DragNumber";
import { OutputPicker } from "./OutputPicker";
import { Select } from "../common/Select";

const POSITION_GRID: { value: TextPosition; label: string }[] = [
  { value: "top_left",      label: "↖" },
  { value: "top_center",    label: "↑" },
  { value: "top_right",     label: "↗" },
  { value: "middle_left",   label: "←" },
  { value: "center",        label: "●" },
  { value: "middle_right",  label: "→" },
  { value: "bottom_left",   label: "↙" },
  { value: "bottom_center", label: "↓" },
  { value: "bottom_right",  label: "↘" },
];

/** Live tokens (filled in while the cue shows — see `text_tokens.rs`). */
const LIVE_TOKENS: { token: string; label: string }[] = [
  { token: "{time}", label: "Clock (19:30:05)" },
  { token: "{time:hm}", label: "Clock, no seconds (19:30)" },
  { token: "{time12}", label: "12-hour clock (7:30:05 PM)" },
  { token: "{date}", label: "Date (Sun 27 Dec 2026)" },
  { token: "{countdown:5:00}", label: "Countdown from 5:00" },
  { token: "{until:19:30}", label: "Countdown to 19:30" },
  { token: "{remaining}", label: "Time left of the display duration" },
  { token: "{elapsed}", label: "Time since the cue started" },
];

export function TextTab({
  cue,
  onSave,
}: {
  cue: TextCueData;
  onSave: (p: Partial<TextCueData>) => Promise<void>;
}) {
  const [fonts, setFonts] = useState<string[]>([]);
  const textRef = useRef<HTMLTextAreaElement>(null);

  /** Put a live token at the cursor (or the end). */
  const insertToken = (token: string) => {
    const el = textRef.current;
    const at = el ? el.selectionStart : cue.text.length;
    const end = el ? el.selectionEnd : at;
    const text = cue.text.slice(0, at) + token + cue.text.slice(end);
    void onSave({ text });
    requestAnimationFrame(() => {
      el?.focus();
      el?.setSelectionRange(at + token.length, at + token.length);
    });
  };

  useEffect(() => {
    listSystemFonts().then(setFonts).catch(console.error);
  }, []);

  return (
    <div style={{ display: "flex", flexDirection: "column" }}>
      <Field label="Text">
        <textarea
          ref={textRef}
          value={cue.text}
          onChange={(e) => void onSave({ text: e.target.value })}
          rows={5}
          style={{
            ...inputStyle,
            resize: "vertical",
            fontFamily: "inherit",
            lineHeight: 1.5,
            padding: "6px 8px",
          }}
          placeholder="Enter text to display…"
        />
        <Select
          value=""
          onChange={(e) => e.target.value && insertToken(e.target.value)}
          style={{ ...inputStyle, marginTop: 4 }}
        >
          <option value="">Insert live clock or countdown…</option>
          {LIVE_TOKENS.map((t) => (
            <option key={t.token} value={t.token}>{t.label}</option>
          ))}
        </Select>
        <span style={{ fontSize: 10, color: "var(--wc-text-faint)", marginTop: 3 }}>
          Clocks and countdowns update while the cue shows. Type {"{{"} for a literal brace.
        </span>
      </Field>

      <Field label="Font">
        <Select
          value={cue.font}
          onChange={(e) => void onSave({ font: e.target.value })}
          style={inputStyle}
        >
          {(fonts.length > 0 ? fonts : [cue.font]).map((f) => (
            <option key={f} value={f}>{f}</option>
          ))}
        </Select>
      </Field>

      <OutputPicker value={cue.output_id ?? null} onChange={(output_id) => void onSave({ output_id })} />

      <Field label="Size">
        <DragNumber
          min={8}
          max={500}
          value={cue.font_size}
          onChange={(e) => void onSave({ font_size: Math.max(8, Number(e.target.value) || 60) })}
          style={inputStyle}
        />
      </Field>

      <Field label="Color">
        <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <input
            type="color"
            value={cue.text_color}
            onChange={(e) => void onSave({ text_color: e.target.value })}
            style={{
              width: 36, height: 28, padding: 2,
              border: "1px solid var(--wc-border-strong)",
              borderRadius: 4, cursor: "pointer", background: "transparent",
              flexShrink: 0,
            }}
          />
          <input
            type="text"
            value={cue.text_color}
            maxLength={7}
            onChange={(e) => {
              const v = e.target.value;
              if (/^#[0-9A-Fa-f]{6}$/.test(v)) void onSave({ text_color: v });
            }}
            style={{ ...inputStyle, fontFamily: "monospace" }}
            placeholder="#FFFFFF"
          />
        </div>
      </Field>

      <Field label="Position">
        <div
          style={{
            display: "grid",
            gridTemplateColumns: "1fr 1fr 1fr",
            gap: 3,
            width: 120,
          }}
        >
          {POSITION_GRID.map((p) => (
            <button
              key={p.value}
              title={p.value.replace(/_/g, " ")}
              onClick={() => void onSave({ position: p.value })}
              style={{
                padding: "6px 0",
                fontSize: 16,
                cursor: "pointer",
                background:
                  cue.position === p.value
                    ? "var(--wc-accent)"
                    : "var(--wc-bg-hover)",
                color:
                  cue.position === p.value
                    ? "var(--wc-accent-fg)"
                    : "var(--wc-text-secondary)",
                border: "1px solid var(--wc-border-strong)",
                borderRadius: 4,
                lineHeight: 1,
              }}
            >
              {p.label}
            </button>
          ))}
        </div>
      </Field>

      <LookFields
        look={{ ...DEFAULT_TEXT_LOOK, ...cue.look }}
        onChange={(look) => void onSave({ look })}
      />

      <Field label="Duration">
        <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <input
            type="checkbox"
            id="text-auto-complete"
            checked={cue.display_duration_ms !== null}
            onChange={(e) =>
              void onSave({ display_duration_ms: e.target.checked ? 5000 : null })
            }
          />
          <label
            htmlFor="text-auto-complete"
            style={{ fontSize: 12, color: "var(--wc-text-secondary)", cursor: "pointer" }}
          >
            Auto-complete after
          </label>
          {cue.display_duration_ms !== null && (
            <>
              <DragNumber
                min={100}
                step={100}
                value={cue.display_duration_ms ?? 5000}
                onChange={(e) =>
                  void onSave({
                    display_duration_ms: Math.max(100, Number(e.target.value) || 5000),
                  })
                }
                style={{ ...inputStyle, width: 80 }}
              />
              <span style={{ fontSize: 12, color: "var(--wc-text-faint)" }}>ms</span>
            </>
          )}
        </div>
      </Field>
    </div>
  );
}

function Swatch({ value, label, onChange }: { value: string; label: string; onChange: (v: string) => void }) {
  return (
    <input
      type="color"
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      style={{
        width: 36, height: 28, padding: 2, flexShrink: 0,
        border: "1px solid var(--wc-border-strong)", borderRadius: 4,
        cursor: "pointer", background: "transparent",
      }}
    />
  );
}

function Num({ value, min, max, step = 1, label, onChange }: {
  value: number; min: number; max: number; step?: number; label: string; onChange: (v: number) => void;
}) {
  return (
    <DragNumber
      aria-label={label}
      title={label}
      min={min}
      max={max}
      step={step}
      value={value}
      onChange={(e) => {
        const n = Number(e.target.value);
        if (Number.isFinite(n)) onChange(Math.min(max, Math.max(min, n)));
      }}
      style={{ ...inputStyle, width: 58 }}
    />
  );
}

/** Outline and drop shadow (QLab 5.5 text shadows). */
function LookFields({ look, onChange }: { look: TextLook; onChange: (l: TextLook) => void }) {
  const set = (p: Partial<TextLook>) => onChange({ ...look, ...p });
  const small = { fontSize: 12, color: "var(--wc-text-secondary)" } as const;
  return (
    <>
      <Field label="Outline">
        <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <Swatch value={look.outline_color} label="Outline colour" onChange={(outline_color) => set({ outline_color })} />
          <Num label="Outline width" value={look.outline_width} min={0} max={20} step={0.5}
            onChange={(outline_width) => set({ outline_width })} />
          <span style={small}>pt</span>
        </div>
      </Field>
      <Field label="Shadow">
        <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <label style={{ ...small, display: "flex", gap: 6, alignItems: "center", cursor: "pointer" }}>
            <input type="checkbox" checked={look.shadow} onChange={(e) => set({ shadow: e.target.checked })} />
            Drop shadow
          </label>
          {look.shadow && (
            <>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <Swatch value={look.shadow_color} label="Shadow colour" onChange={(shadow_color) => set({ shadow_color })} />
                <span style={small}>Opacity</span>
                <Num label="Shadow opacity (%)" value={Math.round(look.shadow_opacity * 100)} min={0} max={100}
                  onChange={(v) => set({ shadow_opacity: v / 100 })} />
                <span style={small}>%</span>
              </div>
              <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
                <span style={small}>Offset</span>
                <Num label="Shadow offset right" value={look.shadow_x} min={-50} max={50} step={0.5}
                  onChange={(shadow_x) => set({ shadow_x })} />
                <Num label="Shadow offset down" value={look.shadow_y} min={-50} max={50} step={0.5}
                  onChange={(shadow_y) => set({ shadow_y })} />
                <span style={small}>Blur</span>
                <Num label="Shadow blur" value={look.shadow_blur} min={0} max={20} step={0.5}
                  onChange={(shadow_blur) => set({ shadow_blur })} />
              </div>
            </>
          )}
        </div>
      </Field>
    </>
  );
}
