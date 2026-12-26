// Inspector tab for OSC cues — manages the list of messages to send on GO.
import type { NetFade, NetMessageKind, NetPath, OscArg, OscCueData, OscMessage, OscPatch } from "../../lib/types";
import { PathEditor } from "./PathEditor";
import { useEffect, useState } from "react";
import { listOscPatches, sendOscTest } from "../../lib/commands";
import { Select } from "../common/Select";
import { DEVICE_LIBRARY, applyPreset, deviceForPatch } from "../../lib/deviceLibrary";

interface Props {
  cue: OscCueData;
  onSave: (partial: Partial<OscCueData>) => void;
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

function ArgRow({
  arg,
  onChange,
  onRemove,
}: {
  arg: OscArg;
  onChange: (arg: OscArg) => void;
  onRemove: () => void;
}) {
  return (
    <div style={{ display: "flex", gap: 4, alignItems: "center", marginBottom: 4 }}>
      <Select
        style={{ ...selectStyle, width: 60 }}
        value={arg.type}
        onChange={(e) => {
          const type = e.target.value as OscArg["type"];
          const value = type === "int" ? 0 : type === "float" ? 0.0 : type === "bool" ? false : "";
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          onChange({ type, value } as any);
        }}
      >
        <option value="int">int</option>
        <option value="float">float</option>
        <option value="str">str</option>
        <option value="bool">bool</option>
      </Select>

      {arg.type === "bool" ? (
        <Select
          style={{ ...selectStyle, flex: 1 }}
          value={String(arg.value)}
          onChange={(e) => onChange({ type: "bool", value: e.target.value === "true" })}
        >
          <option value="true">true</option>
          <option value="false">false</option>
        </Select>
      ) : (
        <input
          style={{ ...inputStyle, flex: 1 }}
          type={arg.type === "str" ? "text" : "number"}
          step={arg.type === "float" ? "any" : "1"}
          value={String(arg.value)}
          onChange={(e) => {
            const raw = e.target.value;
            if (arg.type === "int") onChange({ type: "int", value: parseInt(raw, 10) || 0 });
            else if (arg.type === "float") onChange({ type: "float", value: parseFloat(raw) || 0 });
            else onChange({ type: "str", value: raw });
          }}
        />
      )}

      <button style={btnStyle} onClick={onRemove}>✕</button>
    </div>
  );
}

/** "Fade" section of an OSC message: numeric arguments ramp to end values. */
function FadeEditor({ msg, onChange }: { msg: OscMessage; onChange: (m: OscMessage) => void }) {
  const numeric = msg.args.some((a) => a.type === "int" || a.type === "float");
  const fade = msg.fade ?? null;
  if (!numeric && !fade) return null;
  const set = (f: Partial<NetFade>) => fade && onChange({ ...msg, fade: { ...fade, ...f } });
  const endFor = (i: number): OscArg => fade?.end_args[i] ?? msg.args[i];
  return (
    <div style={{ marginTop: 8, paddingTop: 6, borderTop: "1px dashed var(--wc-border)" }}>
      <label style={{ display: "flex", gap: 6, alignItems: "center", fontSize: 12, color: "var(--wc-text-secondary)" }}>
        <input
          type="checkbox"
          checked={!!fade}
          onChange={(e) => onChange({
            ...msg,
            fade: e.target.checked ? { duration_ms: 2000, rate_hz: 30, end_args: msg.args.map((a) => ({ ...a })), curve: "linear" } : null,
          })}
        />
        Fade the numbers to end values
      </label>
      {fade && (
        <>
          <div style={{ display: "flex", gap: 6, alignItems: "center", margin: "6px 0", fontSize: 12 }}>
            <span style={{ color: "var(--wc-text-secondary)" }}>Over</span>
            <input style={{ ...inputStyle, width: 64 }} type="number" min={0} step={0.1} aria-label="Fade time in seconds"
              value={fade.duration_ms / 1000}
              onChange={(e) => set({ duration_ms: Math.max(0, Math.round((parseFloat(e.target.value) || 0) * 1000)) })} />
            <span style={{ color: "var(--wc-text-secondary)" }}>s,</span>
            <Select style={{ ...selectStyle, width: 90 }} value={fade.curve}
              onChange={(e) => set({ curve: e.target.value as NetFade["curve"] })}>
              <option value="linear">Linear</option>
              <option value="s_curve">S-curve</option>
            </Select>
            <input style={{ ...inputStyle, width: 46 }} type="number" min={1} max={60} aria-label="Messages per second"
              value={fade.rate_hz} onChange={(e) => set({ rate_hz: Math.min(60, Math.max(1, parseInt(e.target.value, 10) || 30)) })} />
            <span style={{ color: "var(--wc-text-secondary)" }}>per second</span>
          </div>
          {msg.args.map((a, i) => (a.type === "int" || a.type === "float")
            // The path sets its two arguments: no separate end value.
            && !(fade.path && (i === fade.path.x_arg || i === fade.path.y_arg)) && (
            <div key={i} style={{ display: "flex", gap: 6, alignItems: "center", marginBottom: 4, fontSize: 12 }}>
              <span style={{ width: 92, color: "var(--wc-text-secondary)" }}>Arg {i + 1}: {String(a.value)} →</span>
              <input style={{ ...inputStyle, flex: 1 }} type="number" step={a.type === "float" ? "any" : "1"}
                aria-label={`End value for argument ${i + 1}`}
                value={String(endFor(i).value)}
                onChange={(e) => {
                  const end = msg.args.map((_, j) => ({ ...endFor(j) }));
                  const v = a.type === "int" ? parseInt(e.target.value, 10) || 0 : parseFloat(e.target.value) || 0;
                  end[i] = { type: a.type, value: v } as OscArg;
                  set({ end_args: end });
                }} />
            </div>
          ))}
          <NetPathEditor msg={msg} fade={fade} onChange={(path) => set({ path })} />
          <div style={{ fontSize: 11, color: "var(--wc-text-muted)" }}>
            {fade.path?.loop_path
              ? "The path repeats until the cue is stopped. Stop holds the value it reached."
              : "The cue runs for the fade. Stop holds the value it reached."}
          </div>
        </>
      )}
    </div>
  );
}

/** 2D path (QLab 5.4 / 5.6): two numeric arguments follow a drawn path. */
function NetPathEditor({ msg, fade, onChange }: {
  msg: OscMessage;
  fade: NetFade;
  onChange: (p: NetPath | null) => void;
}) {
  const numericIdx = msg.args.flatMap((a, i) => (a.type === "int" || a.type === "float" ? [i] : []));
  const path = fade.path ?? null;
  if (numericIdx.length < 2 && !path) return null;
  const num = (i: number) => {
    const v = msg.args[i]?.value;
    return typeof v === "number" ? v : 0;
  };
  const view = path?.view ?? [0, 1, 0, 1];
  const set = (p: Partial<NetPath>) => path && onChange({ ...path, ...p });
  const label = { color: "var(--wc-text-secondary)", fontSize: 12 } as const;
  const range = (k: 0 | 1 | 2 | 3, aria: string) => (
    <input
      style={{ ...inputStyle, width: 58 }} type="number" step="any" aria-label={aria}
      value={view[k]}
      onChange={(e) => {
        const v = [...view] as [number, number, number, number];
        v[k] = parseFloat(e.target.value) || 0;
        set({ view: v });
      }}
    />
  );

  return (
    <div style={{ margin: "8px 0", paddingTop: 6, borderTop: "1px dashed var(--wc-border)" }}>
      <label style={{ display: "flex", gap: 6, alignItems: "center", ...label }}>
        <input
          type="checkbox"
          checked={!!path}
          onChange={(e) => {
            if (!e.target.checked) return onChange(null);
            const [xi, yi] = numericIdx;
            const x = num(xi), y = num(yi);
            // Start where the message's values are, in a range around them.
            const lo = (v: number) => Math.min(0, v), hi = (v: number) => Math.max(1, v);
            onChange({
              points: [[x, y], [hi(x), hi(y)]],
              smooth: false, loop_path: false, x_arg: xi, y_arg: yi,
              view: [lo(x), hi(x), lo(y), hi(y)],
            });
          }}
        />
        Move two numbers along a 2D path
      </label>
      {path && (
        <>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap", margin: "6px 0" }}>
            <span style={label}>Across</span>
            <Select style={{ ...selectStyle, width: 74 }} value={path.x_arg} aria-label="Argument moved across"
              onChange={(e) => set({ x_arg: parseInt(e.target.value, 10) })}>
              {numericIdx.map((i) => <option key={i} value={i}>Arg {i + 1}</option>)}
            </Select>
            {range(0, "Lowest value across")}<span style={label}>to</span>{range(1, "Highest value across")}
          </div>
          <div style={{ display: "flex", gap: 6, alignItems: "center", flexWrap: "wrap", margin: "6px 0" }}>
            <span style={label}>Up</span>
            <Select style={{ ...selectStyle, width: 74, marginLeft: 16 }} value={path.y_arg} aria-label="Argument moved up"
              onChange={(e) => set({ y_arg: parseInt(e.target.value, 10) })}>
              {numericIdx.map((i) => <option key={i} value={i}>Arg {i + 1}</option>)}
            </Select>
            {range(2, "Lowest value up")}<span style={label}>to</span>{range(3, "Highest value up")}
          </div>
          {path.x_arg === path.y_arg && (
            <div style={{ fontSize: 11, color: "var(--wc-warn-fg)" }}>Pick two different arguments.</div>
          )}
          <PathEditor
            path={{ points: path.points, smooth: path.smooth, merge: 0, loop_path: path.loop_path, x_param: "translation_y", y_param: "translation_y" }}
            aspect={1.6}
            view={{ x: [view[0], view[1]], y: [view[2], view[3]] }}
            onChange={(g) => set({ points: g.points })}
          />
          <div style={{ display: "flex", gap: 14, ...label }}>
            <label style={{ display: "flex", gap: 5, alignItems: "center" }}>
              <input type="checkbox" checked={path.smooth} onChange={(e) => set({ smooth: e.target.checked })} />
              Smooth curve
            </label>
            <label style={{ display: "flex", gap: 5, alignItems: "center" }}>
              <input type="checkbox" checked={path.loop_path} onChange={(e) => set({ loop_path: e.target.checked })} />
              Loop
            </label>
          </div>
          <div style={{ fontSize: 11, color: "var(--wc-text-muted)", marginTop: 4 }}>
            The first point is where the two values start (▲), the last where they end (■).
            The fade time is one pass along the path.
          </div>
        </>
      )}
    </div>
  );
}

/** Ready-made messages from the device library — the patch's device first. */
function PresetPicker({ msg, patches, onChange }: { msg: OscMessage; patches: OscPatch[]; onChange: (m: OscMessage) => void }) {
  const device = deviceForPatch(patches.find((p) => p.id === msg.patch_id)?.name);
  const devices = device ? [device] : DEVICE_LIBRARY;
  return (
    <div style={{ display: "flex", justifyContent: "flex-end", marginBottom: 4 }}>
      <Select
        style={{ ...selectStyle, width: 220 }}
        value=""
        aria-label="Fill in a preset message"
        onChange={(e) => {
          const [d, idx] = e.target.value.split(":");
          const preset = DEVICE_LIBRARY.find((x) => x.id === d)?.presets[Number(idx)];
          if (preset) onChange(applyPreset(msg, preset));
        }}
      >
        <option value="">{device ? `${device.name} presets…` : "Device presets…"}</option>
        {devices.flatMap((d) => d.presets.map((p, idx) => (
          <option key={`${d.id}:${idx}`} value={`${d.id}:${idx}`}>{device ? p.label : `${d.name}: ${p.label}`}</option>
        )))}
      </Select>
    </div>
  );
}

function MessageRow({
  msg,
  patches,
  onChange,
  onRemove,
}: {
  msg: OscMessage;
  patches: OscPatch[];
  onChange: (msg: OscMessage) => void;
  onRemove: () => void;
}) {
  const [testResult, setTestResult] = useState<string | null>(null);
  const kind: NetMessageKind = msg.kind ?? "osc";

  const handleTest = async () => {
    setTestResult("Sending…");
    try {
      const result = await sendOscTest(msg.patch_id, msg);
      setTestResult(result);
    } catch (e) {
      setTestResult(`Error: ${e}`);
    }
  };

  return (
    <div
      style={{
        background: "var(--wc-bg-app)",
        border: "1px solid var(--wc-border)",
        borderRadius: 6,
        padding: 8,
        marginBottom: 8,
      }}
    >
      <PresetPicker msg={msg} patches={patches} onChange={onChange} />
      {/* Row 1: patch + address */}
      <div style={{ display: "flex", gap: 6, alignItems: "center", marginBottom: 4 }}>
        <Select
          style={{ ...selectStyle, flex: "0 0 110px" }}
          value={msg.patch_id}
          onChange={(e) => onChange({ ...msg, patch_id: e.target.value })}
        >
          <option value="">— Patch —</option>
          {patches.map((p) => (
            <option key={p.id} value={p.id}>{p.name}</option>
          ))}
        </Select>
        <Select
          style={{ ...selectStyle, flex: "0 0 84px" }}
          value={kind}
          onChange={(e) => onChange({ ...msg, kind: e.target.value as NetMessageKind })}
        >
          <option value="osc">OSC</option>
          <option value="udp_text">UDP text</option>
          <option value="udp_hex">UDP hex</option>
          <option value="tcp_text">TCP text</option>
          <option value="tcp_hex">TCP hex</option>
          <option value="pjlink">PJLink</option>
        </Select>
        {kind === "pjlink" ? (
          <Select
            style={{ ...selectStyle, flex: 1, minWidth: 0 }}
            value={PJLINK_PRESETS.some((p) => p.cmd === (msg.payload ?? "")) ? (msg.payload ?? "") : "custom"}
            onChange={(e) => onChange({ ...msg, payload: e.target.value === "custom" ? (msg.payload ?? "") : e.target.value })}
          >
            {PJLINK_PRESETS.map((p) => (
              <option key={p.cmd} value={p.cmd}>{p.label}</option>
            ))}
            <option value="custom">Custom command…</option>
          </Select>
        ) : kind === "osc" ? (
          <input
            style={{ ...inputStyle, flex: 1, minWidth: 0 }}
            placeholder="/address"
            value={msg.address}
            onChange={(e) => onChange({ ...msg, address: e.target.value })}
          />
        ) : (
          <input
            style={{ ...inputStyle, flex: 1, minWidth: 0, fontFamily: "monospace" }}
            placeholder={kind === "udp_text" || kind === "tcp_text" ? "PWR ON\\r" : "0D 0A"}
            title={kind === "udp_text" || kind === "tcp_text"
              ? "Sent as UTF-8. Escapes: \\r \\n \\t \\0 \\\\ \\xHH"
              : "Hex bytes, e.g. 0D 0A or 0x0d,0x0a"}
            value={msg.payload ?? ""}
            onChange={(e) => onChange({ ...msg, payload: e.target.value })}
          />
        )}
      </div>

      {kind === "pjlink" && (
        <div style={{ display: "flex", gap: 6, alignItems: "center", marginBottom: 4 }}>
          <input
            style={{ ...inputStyle, flex: 1, minWidth: 0, fontFamily: "monospace" }}
            placeholder="POWR 1"
            title="PJLink class 1 command, e.g. POWR 1, AVMT 31, INPT 31"
            value={msg.payload ?? ""}
            onChange={(e) => onChange({ ...msg, payload: e.target.value })}
          />
          <input
            style={{ ...inputStyle, flex: "0 0 130px" }}
            type="password"
            autoComplete="off"
            placeholder="Password (if set)"
            title="The projector's PJLink password; leave empty if it has none. Saved in the show file."
            value={msg.password ?? ""}
            onChange={(e) => onChange({ ...msg, password: e.target.value })}
          />
        </div>
      )}

      {/* Row 2: actions + test result */}
      <div style={{ display: "flex", gap: 6, alignItems: "center", marginBottom: 4 }}>
        <button
          style={{ ...btnStyle, color: "#67e8f9", flex: 1 }}
          onClick={handleTest}
          title="Send this message immediately to test connectivity"
        >
          ▶ Test send
        </button>
        <button style={{ ...btnStyle, color: "#ef4444" }} onClick={onRemove}>Remove</button>
      </div>

      {testResult && (
        <div style={{
          fontSize: 11,
          fontFamily: "monospace",
          marginBottom: 4,
          padding: "3px 6px",
          borderRadius: 4,
          background: testResult.startsWith("OK") ? "#052e16" : "#450a0a",
          color: testResult.startsWith("OK") ? "#4ade80" : "#f87171",
          wordBreak: "break-all",
        }}>
          {testResult}
        </div>
      )}

      {kind === "osc" && msg.args.map((arg, i) => (
        <ArgRow
          key={i}
          arg={arg}
          onChange={(newArg) => {
            const args = [...msg.args];
            args[i] = newArg;
            onChange({ ...msg, args });
          }}
          onRemove={() => {
            const args = msg.args.filter((_, idx) => idx !== i);
            onChange({ ...msg, args });
          }}
        />
      ))}

      {kind === "osc" && (
        <button
          style={{ ...btnStyle, marginTop: 2 }}
          onClick={() => onChange({ ...msg, args: [...msg.args, { type: "int", value: 0 }] })}
        >
          + Arg
        </button>
      )}
      {kind === "osc" && <FadeEditor msg={msg} onChange={onChange} />}
    </div>
  );
}

/** Common PJLink class 1 commands (sent over TCP 4352 to the patch's address). */
const PJLINK_PRESETS = [
  { cmd: "POWR 1", label: "Power on" },
  { cmd: "POWR 0", label: "Power off" },
  { cmd: "AVMT 31", label: "Shutter close (picture + sound mute)" },
  { cmd: "AVMT 30", label: "Shutter open" },
  { cmd: "AVMT 11", label: "Picture mute on" },
  { cmd: "AVMT 10", label: "Picture mute off" },
  { cmd: "INPT 31", label: "Input: digital 1 (HDMI 1 on most)" },
  { cmd: "INPT 32", label: "Input: digital 2" },
  { cmd: "INPT 11", label: "Input: RGB 1" },
];

export function OscTab({ cue, onSave }: Props) {
  const [patches, setPatches] = useState<OscPatch[]>([]);
  const messages = cue.messages ?? [];

  useEffect(() => {
    listOscPatches().then(setPatches).catch(console.error);
  }, []);

  const save = (updated: typeof messages) => {
    onSave({ messages: updated } as Partial<OscCueData>);
  };

  return (
    <div>
      {messages.length === 0 && (
        <p style={{ color: "var(--wc-text-faint)", fontSize: 12, marginBottom: 8 }}>
          No messages — add one below.
        </p>
      )}

      <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(380px, 1fr))", gap: "0 12px", alignItems: "start" }}>
      {messages.map((msg, i) => (
        <MessageRow
          key={i}
          msg={msg}
          patches={patches}
          onChange={(updated) => {
            const next = [...messages];
            next[i] = updated;
            save(next);
          }}
          onRemove={() => save(messages.filter((_, idx) => idx !== i))}
        />
      ))}
      </div>

      <button
        style={{ ...btnStyle, width: "100%", maxWidth: 380, padding: "6px 0", marginTop: 4 }}
        onClick={() =>
          save([
            ...messages,
            { patch_id: patches[0]?.id ?? "", address: "/", args: [] },
          ])
        }
      >
        + Add Message
      </button>

      {patches.length === 0 && (
        <p style={{ color: "var(--wc-text-faint)", fontSize: 11, marginTop: 8 }}>
          No OSC patches defined. Add them in Preferences → Network → OSC Patches.
        </p>
      )}
    </div>
  );
}
