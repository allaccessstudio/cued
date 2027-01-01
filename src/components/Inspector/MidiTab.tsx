// Inspector tab for MIDI cues — manages the list of MIDI messages to send on GO.

import { useEffect, useState } from "react";
import type { MidiCueData, MidiFade, MidiMessage, MidiMessageType, MscCommand } from "../../lib/types";
import { listMidiOutputPorts, sendMidiMessageTest } from "../../lib/commands";
import { Select } from "../common/Select";
import { DragNumber } from "../common/DragNumber";

interface Props {
  cue: MidiCueData;
  onSave: (partial: Partial<MidiCueData>) => void;
}

const inputStyle: React.CSSProperties = {
  background: "var(--wc-bg-app)",
  border: "1px solid var(--wc-border-strong)",
  borderRadius: 4,
  color: "var(--wc-text)",
  fontSize: 12,
  padding: "3px 6px",
};

const selectStyle: React.CSSProperties = { ...inputStyle, cursor: "pointer" };

const btnStyle: React.CSSProperties = {
  padding: "2px 8px",
  background: "var(--wc-bg-surface)",
  border: "1px solid var(--wc-border-strong)",
  borderRadius: 4,
  color: "var(--wc-text-secondary)",
  fontSize: 11,
  cursor: "pointer",
};

const MESSAGE_TYPE_LABELS: Record<MidiMessageType, string> = {
  note_on:          "Note On",
  note_off:         "Note Off",
  control_change:   "Control Change",
  program_change:   "Program Change",
  key_pressure:     "Key Pressure",
  channel_pressure: "Channel Pressure",
  pitch_bend:       "Pitch Bend",
  msc:              "MIDI Show Control",
  sysex:            "SysEx",
};

const MSC_COMMAND_LABELS: Record<MscCommand, string> = {
  go: "GO", stop: "STOP", resume: "RESUME", load: "LOAD", set: "SET",
  fire: "FIRE", all_off: "ALL OFF", restore: "RESTORE", reset: "RESET", go_off: "GO OFF",
};

/** Common MSC command formats (MSC 1.0 §4.2). */
const MSC_FORMATS: [number, string][] = [
  [0x01, "Lighting (General)"], [0x02, "Moving Lights"], [0x10, "Sound (General)"],
  [0x11, "Music"], [0x20, "Machinery"], [0x30, "Video"], [0x40, "Projection"],
  [0x50, "Process Control"], [0x60, "Pyro"], [0x7f, "All Types"],
];

/** Voice messages that carry a channel and data bytes. */
function isVoice(type: MidiMessageType): boolean {
  return type !== "msc" && type !== "sysex";
}

function hasData2(type: MidiMessageType): boolean {
  return type === "note_on" || type === "note_off" || type === "control_change" || type === "key_pressure";
}

function data1Label(type: MidiMessageType): string {
  if (type === "control_change") return "CC#";
  if (type === "program_change") return "Prog";
  if (type === "channel_pressure") return "Pressure";
  return "Note";
}

function data2Label(type: MidiMessageType): string {
  if (type === "control_change") return "Value";
  if (type === "key_pressure") return "Pressure";
  return "Vel";
}

/** Same rule as the backend's parse_sysex_hex: hex pairs, 7-bit data bytes. */
/** Which messages have a value a fade can move, and its range. */
export function fadeRange(type: MidiMessageType): [number, number] | null {
  if (type === "pitch_bend") return [-8192, 8191];
  if (type === "control_change" || type === "key_pressure" || type === "channel_pressure") return [0, 127];
  return null;
}

/** The value a fade starts from: where the message is set. */
function fadeStart(msg: MidiMessage): number {
  if (msg.message_type === "pitch_bend") return msg.bend ?? 0;
  if (msg.message_type === "channel_pressure") return msg.data1;
  return msg.data2;
}

/** QLab's MIDI fade: step the value to an end value over time. */
function MidiFadeEditor({ msg, onChange }: { msg: MidiMessage; onChange: (f: MidiFade | null) => void }) {
  const range = fadeRange(msg.message_type);
  if (!range) return null;
  const fade = msg.fade ?? null;
  const [lo, hi] = range;
  const set = (f: Partial<MidiFade>) => fade && onChange({ ...fade, ...f });
  const muted = { color: "var(--wc-text-secondary)" };
  return (
    <div style={{ marginTop: 6, display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap", fontSize: 12 }}>
      <label style={{ display: "flex", gap: 6, alignItems: "center", ...muted }}>
        <input
          type="checkbox"
          checked={!!fade}
          onChange={(e) => onChange(e.target.checked
            ? { duration_ms: 2000, end_value: fadeStart(msg) === hi ? lo : hi, curve: "linear" }
            : null)}
        />
        Fade
      </label>
      {fade && (
        <>
          <span style={muted}>from {fadeStart(msg)} to</span>
          <DragNumber
            style={{ ...inputStyle, width: 64 }}
            min={lo}
            max={hi}
            aria-label="Fade end value"
            value={fade.end_value}
            onChange={(e) => set({ end_value: clampInt(e.target.value, lo, hi, fade.end_value) })}
          />
          <span style={muted}>over</span>
          <input
            style={{ ...inputStyle, width: 60 }}
            type="number"
            min={0}
            step={0.1}
            aria-label="Fade time in seconds"
            value={fade.duration_ms / 1000}
            onChange={(e) => set({ duration_ms: Math.max(0, Math.round((parseFloat(e.target.value) || 0) * 1000)) })}
          />
          <span style={muted}>s</span>
          <Select style={{ ...selectStyle, width: 90 }} value={fade.curve}
            onChange={(e) => set({ curve: e.target.value as MidiFade["curve"] })}>
            <option value="linear">Linear</option>
            <option value="s_curve">S-curve</option>
          </Select>
          <span style={{ fontSize: 11, color: "var(--wc-text-muted)", flexBasis: "100%" }}>
            The cue runs for the fade, sending each new value. Stop holds the value it reached.
          </span>
        </>
      )}
    </div>
  );
}

export function sysexValid(text: string): boolean {
  const digits = text.replace(/0x/gi, "").replace(/[\s,:]/g, "");
  if (!digits || digits.length % 2 !== 0 || !/^[0-9a-f]+$/i.test(digits)) return false;
  const bytes = digits.match(/../g)!.map((h) => parseInt(h, 16));
  if (bytes[0] !== 0xf0) bytes.unshift(0xf0);
  if (bytes[bytes.length - 1] !== 0xf7) bytes.push(0xf7);
  return bytes.slice(1, -1).every((b) => b <= 0x7f);
}

const clampInt = (v: string, lo: number, hi: number, fallback = lo) => {
  const n = parseInt(v, 10);
  return Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : fallback;
};

const label = (text: string) => (
  <div style={{ fontSize: 10, color: "var(--wc-text-muted)", marginBottom: 2 }}>{text}</div>
);

function defaultMessage(ports: string[]): MidiMessage {
  return {
    port_name: ports[0] ?? "",
    message_type: "note_on",
    channel: 1,
    data1: 60,
    data2: 100,
  };
}

export function MidiTab({ cue, onSave }: Props) {
  const [ports, setPorts] = useState<string[]>([]);
  const [messages, setMessages] = useState<MidiMessage[]>(cue.messages ?? []);
  const [testResults, setTestResults] = useState<Record<number, string>>({});

  useEffect(() => {
    listMidiOutputPorts().then(setPorts).catch(console.error);
  }, []);

  // Sync local state when cue changes from outside (e.g. undo)
  useEffect(() => {
    setMessages(cue.messages ?? []);
  }, [cue.id]);

  const commit = (updated: MidiMessage[]) => {
    setMessages(updated);
    onSave({ messages: updated });
  };

  const addMessage = () => commit([...messages, defaultMessage(ports)]);

  const removeMessage = (idx: number) =>
    commit(messages.filter((_, i) => i !== idx));

  const updateMessage = (idx: number, patch: Partial<MidiMessage>) => {
    const updated = messages.map((m, i) => (i === idx ? { ...m, ...patch } : m));
    commit(updated);
  };

  const testSend = async (idx: number) => {
    const msg = messages[idx];
    if (!msg) return;
    try {
      await sendMidiMessageTest(msg);
      setTestResults((r) => ({ ...r, [idx]: "✓" }));
    } catch (e) {
      setTestResults((r) => ({ ...r, [idx]: "✗ " + String(e) }));
    }
    setTimeout(() => setTestResults((r) => { const next = { ...r }; delete next[idx]; return next; }), 2000);
  };

  return (
    <div>
      {messages.length === 0 && (
        <div style={{ color: "var(--wc-text-faint)", fontSize: 12, marginBottom: 12 }}>
          No messages. Click + Add to configure.
        </div>
      )}

      {messages.map((msg, idx) => (
        <div
          key={idx}
          style={{
            border: "1px solid var(--wc-border)",
            borderRadius: 6,
            padding: 10,
            marginBottom: 8,
            background: "var(--wc-bg-app)",
          }}
        >
          {/* Row 1: Port + Type */}
          <div style={{ display: "flex", gap: 6, marginBottom: 6 }}>
            <div style={{ flex: 1, minWidth: 0 }}>
              <div style={{ fontSize: 10, color: "var(--wc-text-muted)", marginBottom: 2 }}>Port</div>
              {ports.length > 0 ? (
                <Select
                  style={{ ...selectStyle, width: "100%" }}
                  value={msg.port_name}
                  onChange={(e) => updateMessage(idx, { port_name: e.target.value })}
                >
                  {ports.map((p) => (
                    <option key={p} value={p}>{p}</option>
                  ))}
                  {!ports.includes(msg.port_name) && msg.port_name && (
                    <option value={msg.port_name}>{msg.port_name} (not found)</option>
                  )}
                </Select>
              ) : (
                <input
                  style={{ ...inputStyle, width: "100%" }}
                  placeholder="Port name"
                  value={msg.port_name}
                  onChange={(e) => updateMessage(idx, { port_name: e.target.value })}
                />
              )}
            </div>
            <div>
              <div style={{ fontSize: 10, color: "var(--wc-text-muted)", marginBottom: 2 }}>Type</div>
              <Select
                style={selectStyle}
                value={msg.message_type}
                onChange={(e) => updateMessage(idx, { message_type: e.target.value as MidiMessageType })}
              >
                {(Object.keys(MESSAGE_TYPE_LABELS) as MidiMessageType[]).map((t) => (
                  <option key={t} value={t}>{MESSAGE_TYPE_LABELS[t]}</option>
                ))}
              </Select>
            </div>
          </div>

          {/* Row 2: message-specific fields */}
          {msg.message_type === "msc" && (
            <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 6 }}>
              <div>
                {label("Device ID")}
                <DragNumber
                  style={{ ...inputStyle, width: 52 }}
                  min={0} max={127}
                  value={msg.msc_device_id ?? 127}
                  onChange={(e) => updateMessage(idx, { msc_device_id: clampInt(e.target.value, 0, 127, 127) })}
                />
              </div>
              <div>
                {label("Format")}
                <Select
                  style={selectStyle}
                  value={String(msg.msc_command_format ?? 1)}
                  onChange={(e) => updateMessage(idx, { msc_command_format: parseInt(e.target.value, 10) })}
                >
                  {MSC_FORMATS.map(([v, l]) => (
                    <option key={v} value={String(v)}>{l}</option>
                  ))}
                  {!MSC_FORMATS.some(([v]) => v === (msg.msc_command_format ?? 1)) && (
                    <option value={String(msg.msc_command_format)}>
                      0x{(msg.msc_command_format ?? 0).toString(16).padStart(2, "0")}
                    </option>
                  )}
                </Select>
              </div>
              <div>
                {label("Command")}
                <Select
                  style={selectStyle}
                  value={msg.msc_command ?? "go"}
                  onChange={(e) => updateMessage(idx, { msc_command: e.target.value as MscCommand })}
                >
                  {(Object.keys(MSC_COMMAND_LABELS) as MscCommand[]).map((c) => (
                    <option key={c} value={c}>{MSC_COMMAND_LABELS[c]}</option>
                  ))}
                </Select>
              </div>
              {["go", "stop", "resume", "load", "go_off"].includes(msg.msc_command ?? "go") && (
                <>
                  {(["msc_q_number", "msc_q_list", "msc_q_path"] as const).map((field, i) => (
                    <div key={field}>
                      {label(["Q Number", "Q List", "Q Path"][i])}
                      <input
                        style={{ ...inputStyle, width: 60 }}
                        placeholder="—"
                        value={msg[field] ?? ""}
                        onChange={(e) => updateMessage(idx, { [field]: e.target.value.replace(/[^0-9.]/g, "") })}
                      />
                    </div>
                  ))}
                </>
              )}
              {msg.msc_command === "fire" && (
                <div>
                  {label("Macro")}
                  <DragNumber
                    style={{ ...inputStyle, width: 52 }}
                    min={0} max={127}
                    value={msg.msc_macro ?? 0}
                    onChange={(e) => updateMessage(idx, { msc_macro: clampInt(e.target.value, 0, 127) })}
                  />
                </div>
              )}
              {msg.msc_command === "set" && (
                <>
                  <div>
                    {label("Control")}
                    <DragNumber
                      style={{ ...inputStyle, width: 64 }}
                      min={0} max={16383}
                      value={msg.msc_control ?? 0}
                      onChange={(e) => updateMessage(idx, { msc_control: clampInt(e.target.value, 0, 16383) })}
                    />
                  </div>
                  <div>
                    {label("Value")}
                    <DragNumber
                      style={{ ...inputStyle, width: 64 }}
                      min={0} max={16383}
                      value={msg.msc_value ?? 0}
                      onChange={(e) => updateMessage(idx, { msc_value: clampInt(e.target.value, 0, 16383) })}
                    />
                  </div>
                </>
              )}
            </div>
          )}

          {msg.message_type === "sysex" && (
            <div style={{ marginBottom: 6 }}>
              {label("SysEx (hex — F0 … F7 added if missing)")}
              <input
                style={{
                  ...inputStyle,
                  width: "100%",
                  fontFamily: "monospace",
                  borderColor: sysexValid(msg.sysex_hex ?? "") ? "var(--wc-border-strong)" : "#ef4444",
                }}
                placeholder="F0 7E 7F 06 01 F7"
                value={msg.sysex_hex ?? ""}
                onChange={(e) => updateMessage(idx, { sysex_hex: e.target.value })}
              />
            </div>
          )}

          <div style={{ display: "flex", gap: 6, alignItems: "flex-end", marginBottom: 6 }}>
            {isVoice(msg.message_type) && (
              <div>
                {label("Ch")}
                <DragNumber
                  style={{ ...inputStyle, width: 44 }}
                  min={1}
                  max={16}
                  value={msg.channel}
                  onChange={(e) => updateMessage(idx, { channel: clampInt(e.target.value, 1, 16, 1) })}
                />
              </div>
            )}
            {msg.message_type === "pitch_bend" && (
              <div>
                {label("Bend (−8192 … 8191)")}
                <DragNumber
                  style={{ ...inputStyle, width: 72 }}
                  min={-8192}
                  max={8191}
                  value={msg.bend ?? 0}
                  onChange={(e) => updateMessage(idx, { bend: clampInt(e.target.value, -8192, 8191, 0) })}
                />
              </div>
            )}
            {isVoice(msg.message_type) && msg.message_type !== "pitch_bend" && (
              <div>
                {label(data1Label(msg.message_type))}
                <DragNumber
                  style={{ ...inputStyle, width: 52 }}
                  min={0}
                  max={127}
                  value={msg.data1}
                  onChange={(e) => updateMessage(idx, { data1: clampInt(e.target.value, 0, 127) })}
                />
              </div>
            )}
            {hasData2(msg.message_type) && (
              <div>
                {label(data2Label(msg.message_type))}
                <DragNumber
                  style={{ ...inputStyle, width: 52 }}
                  min={0}
                  max={127}
                  value={msg.data2}
                  onChange={(e) => updateMessage(idx, { data2: clampInt(e.target.value, 0, 127) })}
                />
              </div>
            )}
            <div style={{ marginLeft: "auto", display: "flex", gap: 4, alignItems: "center" }}>
              {testResults[idx] && (
                <span style={{ fontSize: 11, color: testResults[idx].startsWith("✓") ? "#4ade80" : "#f87171" }}>
                  {testResults[idx]}
                </span>
              )}
              <button style={btnStyle} onClick={() => testSend(idx)}>▶ Test</button>
              <button
                style={{ ...btnStyle, color: "#ef4444" }}
                onClick={() => removeMessage(idx)}
              >
                ✕
              </button>
            </div>
          </div>
          <MidiFadeEditor msg={msg} onChange={(fade) => updateMessage(idx, { fade })} />
        </div>
      ))}

      <button
        style={{ ...btnStyle, color: "#86efac", marginTop: 4 }}
        onClick={addMessage}
      >
        + Add Message
      </button>

      {ports.length === 0 && (
        <div style={{ marginTop: 10, fontSize: 11, color: "var(--wc-text-muted)" }}>
          No MIDI output ports detected. Connect a MIDI device or install a virtual MIDI driver.
        </div>
      )}
    </div>
  );
}
