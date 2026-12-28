// Preferences — draggable floating modal overlaid on the workspace.
// Opened via File → Preferences or Ctrl+,

import { useEffect, useRef, useState, useCallback } from "react";
import { createPortal } from "react-dom";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { emit, listen } from "@tauri-apps/api/event";
import { ask } from "@tauri-apps/plugin-dialog";
import { jsonEqual } from "../../lib/structuralShare";
import type { AppPreferences, AudioPreferences, CueColorStyle, DeviceInfo, DisplayPreferences, GeneralPreferences, MachineAudioConfig, OscReceiveConfig, ScreenInfo, TimerPosition, VideoOutputInfo } from "../../lib/types";
import { DEFAULT_DISPLAY_PREFS, DEFAULT_MACHINE_AUDIO_CONFIG, MAIN_OUTPUT_ID } from "../../lib/types";
import { CurveSelect } from "../common/CurveSelect";
import { Select } from "../common/Select";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import {
  getAsioOutputPairs,
  getAvailableBackends,
  getMachineAudioConfig,
  getOscConfig,
  getOutputScreen,
  getPreferences,
  identifyOutputScreen,
  listAudioDevices,
  listOpenWorkspaces,
  listSystemFonts,
  listVideoOutputs,
  listVideoScreens,
  previewOutputTimer,
  setOscConfig,
  getOscPortStatus,
  retryOscPort,
  type OscPortStatus,
  setOutputScreen,
  testAudioDevice,
  updateAudioPreferences,
  updateDisplayPreferences,
  updateGeneralPreferences,
  updateMachineAudioConfig,
} from "../../lib/commands";
import { OscPatchesPanel } from "../OscPatches/OscPatchesPanel";
import { InputPatchesPanel } from "../InputPatches/InputPatchesPanel";
import { OutputPatchesPanel } from "../OutputPatches/OutputPatchesPanel";
import { TcPreferences } from "../Timecode/TcPreferences";
import { MidiTriggerPreferences } from "./MidiTriggerPreferences";
import { NetworkInterfaceSection } from "./NetworkInterfaceSection";
import { SyncSection } from "../Sync/SyncSection";
import { AuditionSection } from "../Audition/AuditionSection";
import { OutputInsertsSection } from "../Plugins/OutputInsertsSection";
import { RemoteSection } from "../Sync/RemoteSection";
import { OutputsSection } from "./OutputsSection";
import { ProjectorToolsSection } from "./ProjectorToolsSection";
import { listInputDevices } from "../../lib/commands";
import { DragNumber } from "../common/DragNumber";

// ---------------------------------------------------------------------------
// Sidebar categories
// ---------------------------------------------------------------------------

type Category = "audio" | "general" | "network" | "display" | "outputs" | "personalization";

const CATEGORIES: { id: Category; label: string }[] = [
  { id: "audio",           label: "Audio"           },
  { id: "general",         label: "General"         },
  { id: "network",         label: "Network"         },
  { id: "display",         label: "Display"         },
  { id: "outputs",         label: "Outputs"         },
  { id: "personalization", label: "Personalization" },
];

// Line icons in the same 16-px style as the cue-type icons (emoji rendered
// differently on every OS and clashed with the rest of the interface).
const IP = { fill: "none", stroke: "currentColor", strokeWidth: 1.4, strokeLinecap: "round", strokeLinejoin: "round" } as const;
const CATEGORY_ICONS: Record<Category, React.ReactNode> = {
  audio: (<><path {...IP} d="M2.5 6h2.5l3.5-3v10l-3.5-3H2.5z" /><path {...IP} d="M11 5.5a3.5 3.5 0 0 1 0 5M12.8 3.8a6 6 0 0 1 0 8.4" /></>),
  general: (<><path {...IP} d="M2.5 4.5h6M11.5 4.5h2M2.5 11.5h2M7.5 11.5h6" /><circle {...IP} cx="10" cy="4.5" r="1.5" /><circle {...IP} cx="6" cy="11.5" r="1.5" /></>),
  network: (<><circle {...IP} cx="8" cy="8" r="5.8" /><path {...IP} d="M2.2 8h11.6M8 2.2c-2.4 3.2-2.4 8.4 0 11.6M8 2.2c2.4 3.2 2.4 8.4 0 11.6" /></>),
  display: (<><rect {...IP} x="1.8" y="2.6" width="12.4" height="8.4" rx="1.2" /><path {...IP} d="M8 11v2.6M5.4 13.6h5.2" /></>),
  outputs: (<><rect {...IP} x="1.8" y="4" width="8.4" height="7" rx="1" /><rect {...IP} x="5.8" y="6.8" width="8.4" height="7" rx="1" /></>),
  personalization: (<><path {...IP} d="M8 1.8a6.2 6.2 0 1 0 0 12.4c1 0 1.4-.7 1-1.5-.5-1 .2-2 1.3-2h1.5a2.4 2.4 0 0 0 2.4-2.4A6.2 6.2 0 0 0 8 1.8z" /><circle cx="5" cy="7" r="0.9" fill="currentColor" /><circle cx="7.6" cy="4.6" r="0.9" fill="currentColor" /><circle cx="10.6" cy="5.6" r="0.9" fill="currentColor" /></>),
};

// ---------------------------------------------------------------------------
// Small reusable atoms
// ---------------------------------------------------------------------------

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <div style={{ marginBottom: 24 }}>
      <div style={{
        fontSize: 11, fontWeight: 600, color: "var(--wc-text-muted)",
        
        marginBottom: 10, paddingBottom: 5,
        borderBottom: "1px solid var(--wc-border)",
      }}>
        {title}
      </div>
      {children}
    </div>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 8, minHeight: 28 }}>
      <label style={{ width: 170, fontSize: 12, color: "var(--wc-text-secondary)", flexShrink: 0, textAlign: "right" }}>
        {label}
      </label>
      <div style={{ flex: 1, display: "flex", alignItems: "center", gap: 8 }}>
        {children}
      </div>
    </div>
  );
}

const inputStyle: React.CSSProperties = {
  background: "var(--wc-bg-app)", border: "1px solid var(--wc-border-strong)", borderRadius: 4,
  color: "var(--wc-text)", fontSize: 12, padding: "3px 7px", width: "100%",
};
const selectStyle: React.CSSProperties = { ...inputStyle, cursor: "pointer" };
const btnStyle: React.CSSProperties = {
  padding: "3px 10px", background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
  borderRadius: 4, color: "var(--wc-text)", fontSize: 11, cursor: "pointer",
};

const BACKEND_LABELS: Record<string, string> = {
  wasapi_shared:    "WASAPI Shared",
  wasapi_exclusive: "WASAPI Exclusive",
  asio:             "ASIO",
  system_default:   systemDefaultLabel(),
};

/** Name the audio system cpal actually uses on this OS. */
function systemDefaultLabel(): string {
  const p = typeof navigator !== "undefined" ? navigator.platform.toLowerCase() : "";
  if (p.includes("mac")) return "System Default (Core Audio)";
  if (p.includes("linux")) return "System Default (PipeWire / ALSA)";
  return "System Default";
}

// Reject with `message` if `promise` has not settled within `ms`.  The backend
// already bounds device enumeration, but this is a belt-and-suspenders guard so
// a wedged IPC round-trip can never leave the panel spinning on "Loading…".
function withTimeout<T>(promise: Promise<T>, ms: number, message: string): Promise<T> {
  return Promise.race([
    promise,
    new Promise<T>((_, reject) => setTimeout(() => reject(new Error(message)), ms)),
  ]);
}

// ---------------------------------------------------------------------------
// Audio content
// ---------------------------------------------------------------------------

function AudioContent({
  machineConfig,
  audioPrefs,
  onMachineConfigChange,
  onAudioPrefsChange,
  availableBackends,
  onImmediateApplyMachine,
}: {
  machineConfig: MachineAudioConfig;
  audioPrefs: AudioPreferences;
  onMachineConfigChange: (c: MachineAudioConfig) => void;
  onAudioPrefsChange: (p: AudioPreferences) => void;
  availableBackends: string[];
  onImmediateApplyMachine?: (c: MachineAudioConfig) => Promise<void>;
}) {
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [inputDevices, setInputDevices] = useState<DeviceInfo[]>([]);
  const [devicesError, setDevicesError] = useState<string | null>(null);
  const [devicesLoading, setDevicesLoading] = useState(false);
  const [asioPairs, setAsioPairs] = useState<number>(1);
  const asioAvailable = availableBackends.includes("asio");
  const isAsio = machineConfig.backend === "asio";
  const isShared = machineConfig.backend === "wasapi_shared";

  const loadDevices = useCallback(async (backend: MachineAudioConfig["backend"]) => {
    setDevicesLoading(true);
    setDevicesError(null);
    try {
      const list = await withTimeout(
        listAudioDevices(backend),
        8000,
        "Timed out enumerating audio devices. A device or driver may be unresponsive — click ↺ to retry.",
      );
      setDevices(list);
    } catch (e) {
      setDevicesError(e instanceof Error ? e.message : String(e));
      setDevices([]);
    } finally {
      setDevicesLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadDevices(machineConfig.backend);
    if (machineConfig.backend === "asio") {
      getAsioOutputPairs().then(setAsioPairs).catch(() => setAsioPairs(1));
    }
  }, [machineConfig.backend, loadDevices]);

  useEffect(() => {
    listInputDevices().then(setInputDevices).catch(console.error);
  }, []);

  const currentDevice = devices.find((d) => d.id === machineConfig.device_id) ?? devices[0] ?? null;
  const latencyMs = !isShared && currentDevice && machineConfig.buffer_size
    ? ((machineConfig.buffer_size / currentDevice.sample_rate) * 1000).toFixed(1)
    : "—";

  return (
    <>
      <Section title="Audio Engine">
        <Row label="Backend">
          <Select
            style={selectStyle}
            value={machineConfig.backend}
            onChange={(e) =>
              onMachineConfigChange({
                ...machineConfig,
                backend: e.target.value as MachineAudioConfig["backend"],
                device_id: null,
                device_name: null,
              })
            }
          >
            {availableBackends.map((id) => (
              <option key={id} value={id} disabled={id === "asio" && !asioAvailable}>
                {BACKEND_LABELS[id] ?? id}
                {id === "asio" && !asioAvailable ? " (install ASIO4ALL or ASIO drivers)" : ""}
              </option>
            ))}
          </Select>
        </Row>

        <Row label="Output Device">
          {devicesLoading ? (
            <span style={{ fontSize: 12, color: "var(--wc-text-muted)" }}>Loading…</span>
          ) : devicesError ? (
            <>
              <span style={{ fontSize: 12, color: "#ef4444", flex: 1 }}>{devicesError}</span>
              <button
                style={btnStyle}
                onClick={() => void loadDevices(machineConfig.backend)}
                title="Retry device enumeration"
              >
                ↺ Retry
              </button>
            </>
          ) : (
            <>
              <Select
                style={selectStyle}
                value={machineConfig.device_id ?? ""}
                onChange={(e) => {
                  const id = e.target.value || null;
                  const name = id ? (devices.find((d) => d.id === id)?.name ?? null) : null;
                  onMachineConfigChange({ ...machineConfig, device_id: id, device_name: name });
                }}
              >
                <option value="">— System Default —</option>
                {devices.map((d) => (
                  <option key={d.id} value={d.id}>{d.name}</option>
                ))}
              </Select>
              <button
                style={btnStyle}
                onClick={() => void loadDevices(machineConfig.backend)}
                title="Refresh device list"
              >
                ↺
              </button>
              <button
                style={btnStyle}
                onClick={() => void testAudioDevice(machineConfig.device_id ?? "", machineConfig.backend)}
                title="Play 440 Hz test tone on selected device"
              >
                Test
              </button>
            </>
          )}
        </Row>

        {isAsio && (
          <Row label="Output Pair">
            <Select
              style={selectStyle}
              value={machineConfig.asio_out_pair}
              onChange={async (e) => {
                const next = { ...machineConfig, asio_out_pair: Number(e.target.value) };
                onMachineConfigChange(next);
                if (onImmediateApplyMachine) {
                  await onImmediateApplyMachine(next);
                  getAsioOutputPairs().then(setAsioPairs).catch(() => setAsioPairs(1));
                }
              }}
            >
              {Array.from({ length: Math.max(asioPairs, 1) }, (_, i) => (
                <option key={i} value={i}>
                  Out {i * 2 + 1}-{i * 2 + 2}
                </option>
              ))}
            </Select>
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
              {asioPairs <= 1 ? "Apply first to detect pairs" : `${asioPairs} pair${asioPairs === 1 ? "" : "s"} available`}
            </span>
          </Row>
        )}

        <Row label="Buffer Size">
          <Select
            style={{ ...selectStyle, opacity: isShared ? 0.4 : 1 }}
            value={machineConfig.buffer_size}
            disabled={isShared}
            onChange={(e) => onMachineConfigChange({ ...machineConfig, buffer_size: Number(e.target.value) })}
          >
            {[64, 128, 256, 512, 1024, 2048].map((s) => (
              <option key={s} value={s}>{s} samples</option>
            ))}
          </Select>
          {isShared && (
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>managed by Windows in Shared mode</span>
          )}
          {isAsio && (
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>set in ASIO driver control panel</span>
          )}
        </Row>

        <Row label="Sample Rate">
          <span style={{ fontSize: 12, color: "var(--wc-text-secondary)" }}>
            {currentDevice?.sample_rate ?? "—"} Hz
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)", marginLeft: 8 }}>(set by device)</span>
          </span>
        </Row>

        {!isShared && (
          <Row label="Estimated Latency">
            <span style={{ fontSize: 12, color: "#22c55e", fontFamily: "monospace" }}>
              {latencyMs} ms
            </span>
          </Row>
        )}
      </Section>

      <Section title="Audition">
        <AuditionSection devices={devices} mainDeviceId={machineConfig.device_id ?? null} Row={Row} selectStyle={selectStyle} />
      </Section>

      <Section title="Output Plug-ins">
        <OutputInsertsSection selectStyle={selectStyle} />
      </Section>

      <Section title="Audio Input">
        <Row label="Default Input Device">
          <Select
            style={selectStyle}
            value={machineConfig.input_device_id ?? ""}
            onChange={(e) =>
              onMachineConfigChange({ ...machineConfig, input_device_id: e.target.value || null })
            }
          >
            <option value="">— System Default —</option>
            {inputDevices.map((d) => (
              <option key={d.id} value={d.id}>{d.name}</option>
            ))}
          </Select>
        </Row>
        <div style={{ marginTop: 8 }}>
          <OutputPatchesPanel backend={machineConfig.backend} />
        </div>
        <div style={{ marginTop: 12 }}>
          <InputPatchesPanel />
        </div>
      </Section>

      <Section title="Defaults">
        <Row label="Default Volume">
          <input
            type="range" min={-60} max={0} step={0.5}
            value={audioPrefs.default_volume_db} style={{ flex: 1 }}
            onChange={(e) => onAudioPrefsChange({ ...audioPrefs, default_volume_db: Number(e.target.value) })}
          />
          <span style={{ width: 52, textAlign: "right", fontFamily: "monospace", fontSize: 12, color: "var(--wc-text-secondary)" }}>
            {audioPrefs.default_volume_db.toFixed(1)} dB
          </span>
        </Row>
        <Row label="Fade Out on Stop (ms)">
          <DragNumber min={0} max={5000} step={50}
            style={{ ...inputStyle, width: 90 }}
            value={audioPrefs.default_fade_out_ms}
            onChange={(e) => onAudioPrefsChange({ ...audioPrefs, default_fade_out_ms: Number(e.target.value) })}
          />
        </Row>
        <Row label="Default Fade Curve">
          <CurveSelect
            value={audioPrefs.default_fade_curve}
            onChange={(v) => onAudioPrefsChange({ ...audioPrefs, default_fade_curve: v })}
            baseStyle={selectStyle}
          />
        </Row>
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------
// General content
// ---------------------------------------------------------------------------

function GeneralContent({ prefs, onChange }: {
  prefs: GeneralPreferences;
  onChange: (p: GeneralPreferences) => void;
}) {
  return (
    <>
      <Section title="Transport">
        <Row label="Double GO Protection">
          <DragNumber min={0} max={5000} step={50}
            style={{ ...inputStyle, width: 90 }}
            value={prefs.double_go_protection_ms}
            onChange={(e) => onChange({ ...prefs, double_go_protection_ms: Number(e.target.value) })}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>ms (0 = disabled)</span>
        </Row>
        <Row label="Require Key Up Before Next GO">
          <input
            type="checkbox"
            checked={prefs.go_requires_key_up ?? true}
            onChange={(e) => onChange({ ...prefs, go_requires_key_up: e.target.checked })}
            style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
            Holding the space bar fires one GO.
          </span>
        </Row>
        <Row label="Lock Playhead to Selection">
          <input
            type="checkbox"
            checked={prefs.lock_playhead_to_selection ?? true}
            onChange={(e) => onChange({ ...prefs, lock_playhead_to_selection: e.target.checked })}
            style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
            Clicking a cue moves the Playhead to it. Turn off to look at and edit cues without moving it.
          </span>
        </Row>
      </Section>
      <Section title="Workspace">
        <Row label="When Workspace Opens, Start Cue">
          <input
            type="text"
            placeholder="Cue number"
            aria-label="Cue to start when the workspace opens"
            style={{ ...inputStyle, width: 90 }}
            value={prefs.start_cue_on_open ?? ""}
            onChange={(e) => onChange({ ...prefs, start_cue_on_open: e.target.value.trim() === "" ? null : e.target.value })}
          />
        </Row>
        <Row label="Before Workspace Closes, Start Cue">
          <input
            type="text"
            placeholder="Cue number"
            aria-label="Cue to start before the workspace closes"
            style={{ ...inputStyle, width: 90 }}
            value={prefs.start_cue_on_close ?? ""}
            onChange={(e) => onChange({ ...prefs, start_cue_on_close: e.target.value.trim() === "" ? null : e.target.value })}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
            For example a cue that sends lights or a desk to a safe state.
          </span>
        </Row>
      </Section>
      <Section title="Cue List">
        <Row label="Confirm Before Delete">
          <input
            type="checkbox"
            checked={prefs.confirm_before_delete}
            onChange={(e) => onChange({ ...prefs, confirm_before_delete: e.target.checked })}
            style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
          />
        </Row>
        <Row label="Auto-Scroll to Playhead">
          <input
            type="checkbox"
            checked={prefs.auto_scroll_to_playhead}
            onChange={(e) => onChange({ ...prefs, auto_scroll_to_playhead: e.target.checked })}
            style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
          />
        </Row>
        <Row label="Auto-Number New Cues">
          <input
            type="checkbox"
            checked={prefs.auto_number_new_cues ?? true}
            onChange={(e) => onChange({ ...prefs, auto_number_new_cues: e.target.checked })}
            style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>with increment</span>
          <DragNumber min={0.01} max={1000} step={0.5}
            aria-label="Auto-number increment"
            disabled={!(prefs.auto_number_new_cues ?? true)}
            style={{ ...inputStyle, width: 70 }}
            value={prefs.auto_number_increment ?? 1}
            onChange={(e) => {
              const v = Number(e.target.value);
              if (Number.isFinite(v) && v > 0) onChange({ ...prefs, auto_number_increment: v });
            }}
          />
        </Row>
        <Row label="Auto-Renumber on Reorder">
          <input
            type="checkbox"
            checked={prefs.auto_renumber_on_reorder}
            onChange={(e) => onChange({ ...prefs, auto_renumber_on_reorder: e.target.checked })}
            style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
            Off (default): numbers stay fixed when you reorder — renumber from the Action menu.
          </span>
        </Row>
        <Row label="Row Height">
          <Select
            style={selectStyle}
            value={prefs.cue_row_height}
            onChange={(e) => onChange({ ...prefs, cue_row_height: e.target.value as GeneralPreferences["cue_row_height"] })}
          >
            <option value="compact">Compact</option>
            <option value="normal">Normal</option>
            <option value="tall">Tall</option>
          </Select>
        </Row>
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------
// Display content
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Timer position picker — 3×3 grid with only the 5 valid positions active
// ---------------------------------------------------------------------------

const TIMER_POSITIONS: { pos: TimerPosition; gridArea: string; label: string }[] = [
  { pos: "top_left",     gridArea: "1 / 1", label: "↖" },
  { pos: "top_right",    gridArea: "1 / 3", label: "↗" },
  { pos: "center",       gridArea: "2 / 2", label: "⊙" },
  { pos: "bottom_left",  gridArea: "3 / 1", label: "↙" },
  { pos: "bottom_right", gridArea: "3 / 3", label: "↘" },
];

function TimerPositionPicker({ value, onChange }: { value: TimerPosition; onChange: (v: TimerPosition) => void }) {
  return (
    <div
      style={{
        display: "grid",
        gridTemplateColumns: "repeat(3, 32px)",
        gridTemplateRows: "repeat(3, 32px)",
        gap: 3,
        background: "var(--wc-bg-app)",
        border: "1px solid var(--wc-border-strong)",
        borderRadius: 5,
        padding: 4,
      }}
    >
      {TIMER_POSITIONS.map(({ pos, gridArea, label }) => (
        <button
          key={pos}
          title={pos.replace(/_/g, " ")}
          onClick={() => onChange(pos)}
          style={{
            gridArea,
            width: 32, height: 32,
            border: value === pos ? "2px solid var(--wc-accent)" : "1px solid var(--wc-border-strong)",
            borderRadius: 4,
            background: value === pos ? "var(--wc-accent)" : "var(--wc-bg-surface)",
            color: value === pos ? "var(--wc-accent-fg)" : "var(--wc-text-secondary)",
            fontSize: 16,
            cursor: "pointer",
            display: "flex", alignItems: "center", justifyContent: "center",
            lineHeight: 1,
          }}
        >
          {label}
        </button>
      ))}
    </div>
  );
}


function DisplayContent({
  outputScreen, onScreenChange,
  showOutputTimer, onTimerChange,
  timerOutput, onTimerOutputChange,
  timerFloating, onTimerFloatingChange,
  timerCountDown, onTimerModeChange,
  timerFont, onTimerFontChange,
  timerFontSize, onTimerFontSizeChange,
  timerPosition, onTimerPositionChange,
  timerShowMs, onTimerShowMsChange,
  timerMargin, onTimerMarginChange,
  timerPreview, onTimerPreviewChange,
  committedTimerStyle,
}: {
  outputScreen: number | null;
  onScreenChange: (screen: number | null) => void;
  showOutputTimer: boolean;
  onTimerChange: (v: boolean) => void;
  /** Output that shows the timer; null = the main output. */
  timerOutput: string | null;
  onTimerOutputChange: (v: string | null) => void;
  timerFloating: boolean;
  onTimerFloatingChange: (v: boolean) => void;
  timerCountDown: boolean;
  onTimerModeChange: (v: boolean) => void;
  timerFont: string;
  onTimerFontChange: (v: string) => void;
  timerFontSize: number;
  onTimerFontSizeChange: (v: number) => void;
  timerPosition: TimerPosition;
  onTimerPositionChange: (v: TimerPosition) => void;
  timerShowMs: boolean;
  onTimerShowMsChange: (v: boolean) => void;
  timerMargin: number;
  onTimerMarginChange: (v: number) => void;
  timerPreview: boolean;
  onTimerPreviewChange: (v: boolean) => void;
  /** Committed (applied) style, used to restore mpv state on cancel. */
  committedTimerStyle: { font: string; fontSize: number; position: TimerPosition; margin: number };
}) {
  const [screens, setScreens] = useState<ScreenInfo[]>([]);
  const [systemFonts, setSystemFonts] = useState<string[]>([]);
  const [videoOutputs, setVideoOutputs] = useState<VideoOutputInfo[]>([]);

  useEffect(() => {
    listVideoScreens().then(setScreens).catch(console.error);
    listSystemFonts().then(setSystemFonts).catch(console.error);
    listVideoOutputs().then(setVideoOutputs).catch(console.error);
  }, []);
  const timerOutputKnown =
    timerOutput === null || videoOutputs.some((o) => o.id === timerOutput);

  // Derive preview text from current draft show_ms setting.
  const previewText = timerShowMs ? "00:00.000" : "00:00";

  // Whenever draft style settings change while preview is on, push them live.
  useEffect(() => {
    if (!timerPreview) return;
    void previewOutputTimer(timerFont, timerFontSize, timerPosition, timerMargin, previewText);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [timerPreview, timerFont, timerFontSize, timerPosition, timerMargin, previewText]);

  const handlePreviewToggle = (on: boolean) => {
    onTimerPreviewChange(on);
    if (on) {
      void previewOutputTimer(timerFont, timerFontSize, timerPosition, timerMargin, previewText);
    } else {
      void previewOutputTimer(
        committedTimerStyle.font, committedTimerStyle.fontSize,
        committedTimerStyle.position, committedTimerStyle.margin,
        null,
      );
    }
  };

  return (
    <>
      <Section title="Output Surface">
        <Row label="Output Screen">
          <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
            <Select
              style={selectStyle}
              value={outputScreen ?? "floating"}
              onChange={(e) => {
                const v = e.target.value;
                onScreenChange(v === "floating" ? null : parseInt(v));
              }}
            >
              <option value="floating">Floating window</option>
              {screens.map((s) => (
                <option key={s.index} value={s.index}>
                  {s.is_primary
                    ? `Screen ${s.index + 1} (primary, ${s.width}×${s.height})`
                    : `Screen ${s.index + 1} (${s.width}×${s.height})`}
                </option>
              ))}
            </Select>
            <button
              title="Flash a label on the selected output so you can verify it is the projector"
              onClick={() => void identifyOutputScreen(outputScreen).catch(console.error)}
              style={{
                padding: "4px 12px",
                fontSize: 12,
                borderRadius: 4,
                border: "1px solid var(--wc-border-strong)",
                background: "var(--wc-bg-surface)",
                color: "var(--wc-text)",
                cursor: "pointer",
                whiteSpace: "nowrap",
              }}
            >
              Identify
            </button>
          </div>
        </Row>
        <Row label="">
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
            Applies immediately to the output window and to all Video and Image
            cues. If the configured screen is disconnected, output falls back to
            the primary display and a warning banner is shown.
          </span>
        </Row>
        <Row label="Output Timer">
          <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={showOutputTimer}
              onChange={(e) => onTimerChange(e.target.checked)}
              style={{ width: 14, height: 14, cursor: "pointer" }}
            />
            <span style={{ fontSize: 13, color: "var(--wc-text)" }}>
              Show cue timer on output window
            </span>
          </label>
        </Row>
        {showOutputTimer && (
          <>
            <Row label="Display mode">
              <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
                <input
                  type="checkbox"
                  checked={timerFloating}
                  onChange={(e) => onTimerFloatingChange(e.target.checked)}
                  style={{ width: 14, height: 14, cursor: "pointer" }}
                />
                <span style={{ fontSize: 13, color: "var(--wc-text)" }}>
                  Floating window (replaces output overlay)
                </span>
              </label>
            </Row>
            {!timerFloating && (videoOutputs.length > 1 || timerOutput !== null) && (
              <Row label="Shown on">
                <Select
                  style={selectStyle}
                  value={timerOutput ?? MAIN_OUTPUT_ID}
                  onChange={(e) => onTimerOutputChange(e.target.value === MAIN_OUTPUT_ID ? null : e.target.value)}
                >
                  {videoOutputs.map((o) => (
                    <option key={o.id} value={o.id}>{o.is_main ? "Main output" : o.name}</option>
                  ))}
                  {!timerOutputKnown && timerOutput !== null && (
                    <option value={timerOutput}>(deleted output — timer hidden)</option>
                  )}
                </Select>
              </Row>
            )}
            <Row label="Timer mode">
              <div style={{ display: "flex", gap: 16 }}>
                <label style={{ display: "flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
                  <input
                    type="radio"
                    checked={!timerCountDown}
                    onChange={() => onTimerModeChange(false)}
                    style={{ cursor: "pointer" }}
                  />
                  <span style={{ fontSize: 13, color: "var(--wc-text)" }}>Elapsed (count up)</span>
                </label>
                <label style={{ display: "flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
                  <input
                    type="radio"
                    checked={timerCountDown}
                    onChange={() => onTimerModeChange(true)}
                    style={{ cursor: "pointer" }}
                  />
                  <span style={{ fontSize: 13, color: "var(--wc-text)" }}>Remaining (countdown)</span>
                </label>
              </div>
            </Row>
            <Row label="Milliseconds">
              <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
                <input
                  type="checkbox"
                  checked={timerShowMs}
                  onChange={(e) => onTimerShowMsChange(e.target.checked)}
                  style={{ width: 14, height: 14, cursor: "pointer" }}
                />
                <span style={{ fontSize: 13, color: "var(--wc-text)" }}>Show milliseconds (1:23.456)</span>
              </label>
            </Row>
            <Row label="Position">
              <div style={{ opacity: timerFloating ? 0.35 : 1, pointerEvents: timerFloating ? "none" : undefined }}>
                <TimerPositionPicker value={timerPosition} onChange={onTimerPositionChange} />
              </div>
              {timerFloating && (
                <span style={{ fontSize: 11, color: "var(--wc-text-faint)", marginLeft: 8 }}>
                  n/a — window is freely positioned
                </span>
              )}
            </Row>
            {timerPosition !== "center" && !timerFloating && (
              <Row label="Corner margin">
                <input
                  type="range" min={0} max={300} step={5}
                  value={timerMargin} style={{ flex: 1 }}
                  onChange={(e) => onTimerMarginChange(Number(e.target.value))}
                />
                <span style={{ width: 40, textAlign: "right", fontFamily: "monospace", fontSize: 12, color: "var(--wc-text-secondary)" }}>
                  {timerMargin}px
                </span>
              </Row>
            )}
            <Row label="Preview">
              <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
                <input
                  type="checkbox"
                  checked={timerPreview}
                  onChange={(e) => handlePreviewToggle(e.target.checked)}
                  style={{ width: 14, height: 14, cursor: "pointer" }}
                />
                <span style={{ fontSize: 13, color: "var(--wc-text)" }}>
                  Show on output window while configuring
                </span>
              </label>
            </Row>
            <Row label="Font">
              <>
                <input
                  type="text"
                  list="timer-font-list"
                  value={timerFont}
                  onChange={(e) => onTimerFontChange(e.target.value)}
                  placeholder="Font family name…"
                  style={{ ...inputStyle, flex: 1, fontFamily: timerFont }}
                />
                <datalist id="timer-font-list">
                  {systemFonts.map((f) => <option key={f} value={f} />)}
                </datalist>
              </>
            </Row>
            <Row label="Font size">
              <DragNumber
                min={20}
                max={400}
                step={4}
                value={timerFontSize}
                onChange={(e) => onTimerFontSizeChange(Number(e.target.value))}
                style={{ ...inputStyle, width: 80 }}
              />
              <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
                pt — 120 center, 60–80 corner
              </span>
            </Row>
          </>
        )}
      </Section>

      <ProjectorToolsSection />
    </>
  );
}

// ---------------------------------------------------------------------------
// Personalization content
// ---------------------------------------------------------------------------

const CUE_COLOR_STYLES: { value: CueColorStyle; label: string }[] = [
  { value: "stripe",   label: "Stripe (left edge only)" },
  { value: "full_row", label: "Full row"                 },
];

function PersonalizationContent({
  theme, onThemeChange,
}: {
  theme: Pick<DisplayPreferences, "theme" | "cue_color_style">;
  onThemeChange: (t: Pick<DisplayPreferences, "theme" | "cue_color_style">) => void;
}) {
  return (
    <>
      <Section title="Cue Appearance">
        <Row label="Cue Colour Style">
          <Select
            style={selectStyle}
            value={theme.cue_color_style}
            onChange={(e) => onThemeChange({ ...theme, cue_color_style: e.target.value as CueColorStyle })}
          >
            {CUE_COLOR_STYLES.map(({ value, label }) => (
              <option key={value} value={value}>{label}</option>
            ))}
          </Select>
        </Row>
      </Section>

      <Section title="Appearance">
        <Row label="Theme">
          <Select
            style={selectStyle}
            value={theme.theme}
            onChange={(e) => onThemeChange({ ...theme, theme: e.target.value as typeof theme.theme })}
          >
            <option value="dark">Dark (Modern)</option>
            <option value="graphite">Graphite</option>
            <option value="navy">Navy</option>
            <option value="light">Light (Warm Cream)</option>
            <option value="system">System (follow OS)</option>
          </Select>
        </Row>
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------
// OSC / Network content
// ---------------------------------------------------------------------------

/** Is the OSC port ours? With a Retry button when another app holds it. */
function OscPortStatusRow() {
  const [st, setSt] = useState<OscPortStatus | null>(null);
  useEffect(() => {
    getOscPortStatus().then(setSt).catch(() => {});
    const un = listen<OscPortStatus>("osc-port-status", (e) => setSt(e.payload));
    return () => { void un.then((f) => f()); };
  }, []);
  if (!st || !st.enabled) return null;
  return (
    <Row label="Status">
      {st.listening ? (
        <span style={{ fontSize: 12, color: "var(--wc-ok-fg, #4ade80)" }}>Listening on port {st.port}</span>
      ) : (
        <span style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
          <span style={{ fontSize: 12, color: "var(--wc-error-fg, #f87171)" }}>{st.error ?? `Not listening on port ${st.port}`}</span>
          <button className="cued-add-btn" onClick={() => void retryOscPort()}>Retry now</button>
        </span>
      )}
    </Row>
  );
}

function OscContent({
  config,
  onChange,
}: {
  config: OscReceiveConfig;
  onChange: (c: OscReceiveConfig) => void;
}) {
  // Open workspaces, for "Feedback describes" (by name, so the choice still
  // holds the next time the show is opened).
  const [openNames, setOpenNames] = useState<string[]>([]);
  useEffect(() => {
    const load = () =>
      void listOpenWorkspaces()
        .then((ws) => setOpenNames([...new Set(ws.map((w) => w.name).filter(Boolean))]))
        .catch(() => {});
    load();
    const un = listen("workspaces-changed", load);
    return () => void un.then((f) => f());
  }, []);
  const chosen = config.feedback_workspace ?? "";
  const names = chosen && !openNames.includes(chosen) ? [...openNames, chosen] : openNames;
  return (
    <>
      <Section title="OSC Receive">
        <Row label="Enable">
          <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={config.enabled}
              onChange={(e) => onChange({ ...config, enabled: e.target.checked })}
              style={{ width: 14, height: 14, cursor: "pointer" }}
            />
            <span style={{ fontSize: 13, color: "var(--wc-text)" }}>
              Listen for OSC commands
            </span>
          </label>
        </Row>
        <Row label="Port">
          <DragNumber
            min={1024}
            max={65535}
            value={config.port}
            onChange={(e) => onChange({ ...config, port: Number(e.target.value) })}
            style={{ ...inputStyle, width: 100 }}
          />
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>default 53001</span>
        </Row>
        <OscPortStatusRow />
        <Row label="IP Allowlist">
          <div style={{ flex: 1 }}>
            <textarea
              rows={3}
              placeholder={"Leave empty to accept all.\nOne IP per line."}
              value={config.allowed_ips.join("\n")}
              onChange={(e) => {
                const ips = e.target.value.split("\n").map(s => s.trim()).filter(Boolean);
                onChange({ ...config, allowed_ips: ips });
              }}
              style={{ ...inputStyle, width: "100%", resize: "vertical", fontFamily: "monospace" }}
            />
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)", display: "block", marginTop: 2 }}>
              Empty = accept all. One IP per line.
            </span>
          </div>
        </Row>
        <Row label="Passcode">
          <div style={{ flex: 1 }}>
            <input
              type="text"
              autoComplete="off"
              spellCheck={false}
              placeholder="None"
              value={config.passcode ?? ""}
              onChange={(e) => onChange({ ...config, passcode: e.target.value })}
              style={{ ...inputStyle, width: 160, fontFamily: "monospace" }}
            />
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)", display: "block", marginTop: 2 }}>
              When set, a controller must send <code>/connect &lt;passcode&gt;</code> first (as with QLab).
              Not encryption — use it together with the allowlist on a trusted network.
            </span>
          </div>
        </Row>
        <Row label="OSC may">
          <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 4, fontSize: 12 }}>
            <label style={{ display: "flex", gap: 6, alignItems: "center", cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={config.allow_control ?? true}
                onChange={(e) => onChange({ ...config, allow_control: e.target.checked })}
              />
              Run the show — GO, stop, pause, start or load a cue
            </label>
            <label style={{ display: "flex", gap: 6, alignItems: "center", cursor: "pointer" }}>
              <input
                type="checkbox"
                checked={config.allow_edit ?? true}
                onChange={(e) => onChange({ ...config, allow_edit: e.target.checked })}
              />
              Edit cues — name, number, notes, waits, colour, arm
            </label>
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
              Reading (cue names, what's running) is always allowed. Refused messages get a
              "denied" reply, as in QLab.
            </span>
          </div>
        </Row>
        <Row label="Address reference">
          <div style={{ flex: 1, fontSize: 11, color: "var(--wc-text-muted)", lineHeight: 1.6 }}>
            <code style={{ fontFamily: "monospace" }}>/cued/go</code> · <code>/cued/stop</code> · <code>/cued/hardstop</code><br />
            <code>/cued/pause</code> · <code>/cued/resume</code><br />
            <code>/cued/cue/&#123;n&#125;/go</code> · <code>/cued/cue/&#123;n&#125;/select</code> · <code>/cued/cue/&#123;n&#125;/stop</code><br />
            <code>/cued/cue/&#123;n&#125;/seek &lt;s&gt;</code> · <code>…/seek/relative &lt;±s&gt;</code> · <code>…/seek/percent &lt;0..1&gt;</code>
          </div>
        </Row>
      </Section>

      <OscPatchesPanel />

      <Section title="OSC Feedback">
        <Row label="Enable">
          <label style={{ display: "flex", alignItems: "center", gap: 8, cursor: "pointer" }}>
            <input
              type="checkbox"
              checked={config.feedback_enabled}
              onChange={(e) => onChange({ ...config, feedback_enabled: e.target.checked })}
              style={{ width: 14, height: 14, cursor: "pointer" }}
            />
            <span style={{ fontSize: 13, color: "var(--wc-text)" }}>
              Broadcast active cue info via OSC
            </span>
          </label>
        </Row>
        {config.feedback_enabled && (
          <>
            <Row label="Destination">
              <input
                type="text"
                value={config.feedback_host}
                onChange={(e) => onChange({ ...config, feedback_host: e.target.value })}
                placeholder="127.0.0.1"
                style={{ ...inputStyle, flex: 1 }}
              />
              <span style={{ fontSize: 12, color: "var(--wc-text-muted)" }}>:</span>
              <DragNumber
                min={1024}
                max={65535}
                value={config.feedback_port}
                onChange={(e) => onChange({ ...config, feedback_port: Number(e.target.value) })}
                style={{ ...inputStyle, width: 80 }}
              />
            </Row>
            <Row label="Describes">
              <Select
                style={{ ...inputStyle, flex: 1 }}
                value={chosen}
                onChange={(e) => onChange({ ...config, feedback_workspace: e.target.value })}
              >
                <option value="">The workspace in front</option>
                {names.map((n) => (
                  <option key={n} value={n}>
                    {n}
                    {openNames.includes(n) ? "" : " (not open — uses the one in front)"}
                  </option>
                ))}
              </Select>
            </Row>
            <Row label="Progress rate">
              <DragNumber
                min={0}
                max={30}
                value={config.feedback_progress_hz}
                onChange={(e) => onChange({ ...config, feedback_progress_hz: Math.max(0, Math.min(30, Number(e.target.value))) })}
                style={{ ...inputStyle, width: 80 }}
              />
              <span style={{ fontSize: 12, color: "var(--wc-text-muted)" }}>
                Hz — media progress send rate (0 = off)
              </span>
            </Row>
            <Row label="Messages sent">
              <div style={{ flex: 1, fontSize: 11, color: "var(--wc-text-muted)", lineHeight: 1.7 }}>
                <code style={{ fontFamily: "monospace" }}>/cued/cue/number</code> — cue number (string)<br />
                <code style={{ fontFamily: "monospace" }}>/cued/cue/name</code> &nbsp;&nbsp;&nbsp;— cue name (string)<br />
                <code style={{ fontFamily: "monospace" }}>/cued/cue/active</code> &nbsp;— 1 running / 0 stopped (int)<br />
                <code style={{ fontFamily: "monospace" }}>{"/cued/cue/{i}/progress"}</code> — 0..1 (float, slot i = 0..7)<br />
                <code style={{ fontFamily: "monospace" }}>{"/cued/cue/{i}/elapsed"}</code> &nbsp;— seconds (float)<br />
                <code style={{ fontFamily: "monospace" }}>{"/cued/cue/{i}/remaining"}</code> — seconds (float, −1 = unknown)<br />
                <code style={{ fontFamily: "monospace" }}>{"/cued/cue/{i}/duration"}</code> &nbsp;— seconds (float, −1 = unknown)<br />
                <span style={{ color: "var(--wc-text-faint)" }}>
                  Number/name sent on change (GO, stop, auto-follow); progress streamed at the rate above.
                  Slot 0 = topmost running cue.
                </span>
              </div>
            </Row>
          </>
        )}
      </Section>
    </>
  );
}

// ---------------------------------------------------------------------------
// Draggable floating modal
// ---------------------------------------------------------------------------

interface Props {
  onClose: () => void;
  standalone?: boolean;
}

const MODAL_W = 740;
const MODAL_H = 520;

export function PreferencesModal({ onClose, standalone = false }: Props) {
  const { setGeneralPrefs, setDisplayPrefs } = useWorkspaceStore();
  const [category, setCategory] = useState<Category>("audio");
  const [prefs, setPrefs] = useState<AppPreferences | null>(null);
  const [draft, setDraft] = useState<AppPreferences | null>(null);
  // Machine audio config is stored separately from the workspace prefs.
  const [machineConfig, setMachineConfig] = useState<MachineAudioConfig>(DEFAULT_MACHINE_AUDIO_CONFIG);
  const [draftMachineConfig, setDraftMachineConfig] = useState<MachineAudioConfig>(DEFAULT_MACHINE_AUDIO_CONFIG);
  const [outputScreen, setOutputScreen_] = useState<number | null>(null);
  const [draftOutputScreen, setDraftOutputScreen] = useState<number | null>(null);
  const [showOutputTimer, setShowOutputTimer] = useState(false);
  const [draftShowOutputTimer, setDraftShowOutputTimer] = useState(false);
  const [draftTimerOutput, setDraftTimerOutput] = useState<string | null>(null);
  const [timerCountDown, setTimerCountDown] = useState(false);
  const [draftTimerCountDown, setDraftTimerCountDown] = useState(false);
  const [timerFont, setTimerFont] = useState("DSEG7 Classic");
  const [draftTimerFont, setDraftTimerFont] = useState("DSEG7 Classic");
  const [timerFontSize, setTimerFontSize] = useState(120);
  const [draftTimerFontSize, setDraftTimerFontSize] = useState(120);
  const [timerPosition, setTimerPosition] = useState<TimerPosition>("center");
  const [draftTimerPosition, setDraftTimerPosition] = useState<TimerPosition>("center");
  const [timerShowMs, setTimerShowMs] = useState(false);
  const [draftTimerShowMs, setDraftTimerShowMs] = useState(false);
  const [timerMargin, setTimerMargin] = useState(50);
  const [draftTimerMargin, setDraftTimerMargin] = useState(50);
  const [timerPreview, setTimerPreview] = useState(false);
  const [timerFloating, setTimerFloating] = useState(false);
  const [draftTimerFloating, setDraftTimerFloating] = useState(false);
  const [theme, setTheme] = useState({ ...DEFAULT_DISPLAY_PREFS });
  const [draftTheme, setDraftTheme] = useState({ ...DEFAULT_DISPLAY_PREFS });
  const [availableBackends, setAvailableBackends] = useState<string[]>(["wasapi_shared", "wasapi_exclusive"]);
  const [oscConfig, setOscConfig_] = useState<OscReceiveConfig>({ enabled: false, port: 53001, allowed_ips: [], passcode: "", allow_control: true, allow_edit: true, feedback_enabled: false, feedback_host: "127.0.0.1", feedback_port: 53000, feedback_progress_hz: 10, feedback_workspace: "" });
  const [applyError, setApplyError] = useState<string | null>(null);
  const [justApplied, setJustApplied] = useState(false);
  const [initFailed, setInitFailed] = useState(false);

  // Drag state
  const posRef = useRef({ x: Math.round((window.innerWidth - MODAL_W) / 2), y: Math.round((window.innerHeight - MODAL_H) / 2) });
  const [pos, setPos] = useState(posRef.current);
  const dragRef = useRef<{ startMouseX: number; startMouseY: number; startPosX: number; startPosY: number } | null>(null);
  // Cold-start retry counter for the initial preferences fetch (see loadInitial).
  const initAttemptsRef = useRef(0);

  const loadInitial = useCallback(() => {
    setInitFailed(false);
    // The preferences window is pre-created at startup (visible:false), so this
    // fetch fires during boot — while the backend main thread may still be
    // finishing a slow startup (e.g. software-OpenGL init on a VM), which would
    // otherwise trip the timeout on the very first attempt. Retry a few times
    // with backoff before surfacing failure; the Retry button stays the last
    // resort. Retries are safe — they only run while `draft` is still null, so
    // no user edits can be discarded.
    const attempt = () => {
    withTimeout(getPreferences(), 12000, "Timed out loading preferences").then((p) => {
      initAttemptsRef.current = 0;
      setPrefs(p);
      setDraft(p);
      const t = { ...DEFAULT_DISPLAY_PREFS, ...p.display };
      setTheme(t);
      setDraftTheme(t);
      const timer = p.display.show_output_timer ?? false;
      setShowOutputTimer(timer);
      setDraftShowOutputTimer(timer);
      setDraftTimerOutput(p.display.timer_output ?? null);
      const countDown = p.display.timer_count_down ?? false;
      setTimerCountDown(countDown);
      setDraftTimerCountDown(countDown);
      const font = p.display.timer_font ?? "DSEG7 Classic";
      setTimerFont(font);
      setDraftTimerFont(font);
      const fontSize = p.display.timer_font_size ?? 120;
      setTimerFontSize(fontSize);
      setDraftTimerFontSize(fontSize);
      const pos = p.display.timer_position ?? "center";
      setTimerPosition(pos);
      setDraftTimerPosition(pos);
      const showMs = p.display.timer_show_ms ?? false;
      setTimerShowMs(showMs);
      setDraftTimerShowMs(showMs);
      const margin = p.display.timer_margin ?? 50;
      setTimerMargin(margin);
      setDraftTimerMargin(margin);
      const floating = p.display.timer_floating ?? false;
      setTimerFloating(floating);
      setDraftTimerFloating(floating);
    }).catch((e) => {
      console.error(e);
      if (initAttemptsRef.current < 5) {
        initAttemptsRef.current += 1;
        window.setTimeout(attempt, 1500 * initAttemptsRef.current);
      } else {
        setInitFailed(true);
      }
    });
    };
    initAttemptsRef.current = 0;
    attempt();
    getMachineAudioConfig().then((c) => { setMachineConfig(c); setDraftMachineConfig(c); }).catch(console.error);
    getAvailableBackends().then(setAvailableBackends).catch(console.error);
    getOutputScreen().then((s) => { setOutputScreen_(s); setDraftOutputScreen(s); }).catch(console.error);
    getOscConfig().then(setOscConfig_).catch(console.error);
  }, []);

  useEffect(() => { loadInitial(); }, [loadInitial]);

  // Preferences belong to the workspace. When another show is opened (or a
  // new one started) reload them, so this window never shows — or Applies —
  // the previous show's settings. Unapplied edits belonged to that show too.
  useEffect(() => {
    const un = listen("workspace-replaced", () => loadInitial()).catch(() => () => {});
    return () => { void un.then((u) => u()); };
  }, [loadInitial]);

  // In standalone mode: apply theme preview to this window's document as the
  // user changes the theme selector so the preferences panel itself repaints.
  useEffect(() => {
    if (!standalone) return;
    const root = document.documentElement;
    const t = draftTheme.theme ?? "system";
    if (t === "system") {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      const apply = (dark: boolean) => root.setAttribute("data-theme", dark ? "dark" : "light");
      apply(mq.matches);
      const h = (e: MediaQueryListEvent) => apply(e.matches);
      mq.addEventListener("change", h);
      return () => mq.removeEventListener("change", h);
    } else {
      root.setAttribute("data-theme", t);
    }
  }, [standalone, draftTheme.theme]);

  // Escape closes without applying (asking first if anything changed). It
  // also clears a timer preview, like the Close button.
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if (e.key === "Escape") { e.stopImmediatePropagation(); void requestCloseRef.current(); }
    };
    window.addEventListener("keydown", handler, { capture: true });
    return () => window.removeEventListener("keydown", handler, { capture: true });
  }, []);

  // Drag handlers registered on document to track mouse outside the element
  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (!dragRef.current) return;
      const dx = e.clientX - dragRef.current.startMouseX;
      const dy = e.clientY - dragRef.current.startMouseY;
      const newPos = {
        x: dragRef.current.startPosX + dx,
        y: dragRef.current.startPosY + dy,
      };
      posRef.current = newPos;
      setPos({ ...newPos });
    };
    const onUp = () => { dragRef.current = null; document.body.style.cursor = ""; };
    document.addEventListener("mousemove", onMove);
    document.addEventListener("mouseup", onUp);
    return () => { document.removeEventListener("mousemove", onMove); document.removeEventListener("mouseup", onUp); };
  }, []);

  const startDrag = (e: React.MouseEvent) => {
    if ((e.target as HTMLElement).closest("button")) return;
    e.preventDefault();
    if (standalone) {
      void getCurrentWindow().startDragging();
      return;
    }
    dragRef.current = {
      startMouseX: e.clientX, startMouseY: e.clientY,
      startPosX: posRef.current.x, startPosY: posRef.current.y,
    };
    document.body.style.cursor = "grabbing";
  };

  const handleApply = async () => {
    if (!draft) return;
    setApplyError(null);
    const displayPayload: DisplayPreferences = {
      ...draftTheme,
      output_screen: draftOutputScreen ?? undefined,
      show_output_timer: draftShowOutputTimer,
      timer_output: draftTimerOutput,
      timer_floating: draftTimerFloating,
      timer_count_down: draftTimerCountDown,
      timer_font: draftTimerFont,
      timer_font_size: draftTimerFontSize,
      timer_position: draftTimerPosition,
      timer_show_ms: draftTimerShowMs,
      timer_margin: draftTimerMargin,
    } as DisplayPreferences;
    try {
      // Each part is applied on its own: one that fails (an audio device
      // that isn't connected) must not throw away the others — or keep the
      // main window from picking them up. The audio device is only re-sent
      // when it changed: re-applying it restarts the audio engine.
      const machineChanged = JSON.stringify(draftMachineConfig) !== JSON.stringify(machineConfig);
      const results = await Promise.allSettled([
        machineChanged ? updateMachineAudioConfig(draftMachineConfig) : Promise.resolve(),
        updateAudioPreferences(draft.audio),
        updateGeneralPreferences(draft.general),
        setOutputScreen(draftOutputScreen),
        updateDisplayPreferences(displayPayload),
      ]);
      const failed = results
        .map((r, i) => (r.status === "rejected" ? `${["Audio device", "Audio", "General", "Output screen", "Display"][i]}: ${String(r.reason)}` : null))
        .filter((m): m is string => m !== null);
      if (failed.length) setApplyError(failed.join(" · "));
      if (standalone) {
        await emit("preferences-applied");
      } else {
        setGeneralPrefs(draft.general);
        setDisplayPrefs({
          ...draftTheme,
          output_screen: draftOutputScreen,
          show_output_timer: draftShowOutputTimer,
          timer_output: draftTimerOutput,
          timer_floating: draftTimerFloating,
          timer_count_down: draftTimerCountDown,
          timer_font: draftTimerFont,
          timer_font_size: draftTimerFontSize,
          timer_position: draftTimerPosition,
          timer_show_ms: draftTimerShowMs,
          timer_margin: draftTimerMargin,
        });
      }
      setPrefs(draft);
      // A device that failed stays "changed", so the next Apply tries it again.
      if (results[0].status === "fulfilled") setMachineConfig(draftMachineConfig);
      setOutputScreen_(draftOutputScreen);
      setShowOutputTimer(draftShowOutputTimer);
      setTimerCountDown(draftTimerCountDown);
      setTimerFont(draftTimerFont);
      setTimerFontSize(draftTimerFontSize);
      setTimerPosition(draftTimerPosition);
      setTimerShowMs(draftTimerShowMs);
      setTimerMargin(draftTimerMargin);
      setTimerFloating(draftTimerFloating);
      setTheme(draftTheme);
      // Stay open: the operator often iterates (backend switch → re-patch →
      // test).  Show a brief confirmation instead of closing.
      if (!failed.length) {
        setJustApplied(true);
        window.setTimeout(() => setJustApplied(false), 1600);
      }
    } catch (e) {
      setApplyError(String(e));
    }
  };

  // Apply machine config immediately (without closing the modal).
  // Used for ASIO output pair which must restart the engine to take effect.
  const handleImmediateApplyMachine = useCallback(async (config: MachineAudioConfig) => {
    setApplyError(null);
    try {
      await updateMachineAudioConfig(config);
      setMachineConfig(config);
      setDraftMachineConfig(config);
    } catch (e) {
      setApplyError(String(e));
    }
  }, []);

  // Anything changed in the dialog but not applied yet.
  const isDirty = () =>
    !jsonEqual(draft, prefs) ||
    !jsonEqual(draftMachineConfig, machineConfig) ||
    !jsonEqual(draftTheme, theme) ||
    draftOutputScreen !== outputScreen ||
    draftShowOutputTimer !== showOutputTimer ||
    draftTimerCountDown !== timerCountDown ||
    draftTimerFont !== timerFont ||
    draftTimerFontSize !== timerFontSize ||
    draftTimerPosition !== timerPosition ||
    draftTimerShowMs !== timerShowMs ||
    draftTimerMargin !== timerMargin ||
    draftTimerFloating !== timerFloating;

  // Close / ✕ / Escape / a click outside: never drop edits silently.
  const requestClose = async () => {
    if (isDirty()) {
      const discard = await ask("You have changes that haven't been applied.", {
        title: "Discard changes?",
        kind: "warning",
        okLabel: "Discard",
        cancelLabel: "Keep editing",
      }).catch(() => true);
      if (!discard) return;
    }
    handleCancel();
  };
  const requestCloseRef = useRef(requestClose);
  requestCloseRef.current = requestClose;

  const handleCancel = () => {
    // Restore committed style and clear preview.
    void previewOutputTimer(timerFont, timerFontSize, timerPosition, timerMargin, null);
    setTimerPreview(false);
    setDraft(prefs);
    setDraftMachineConfig(machineConfig);
    setDraftOutputScreen(outputScreen);
    setDraftShowOutputTimer(showOutputTimer);
    setDraftTimerCountDown(timerCountDown);
    setDraftTimerFont(timerFont);
    setDraftTimerFontSize(timerFontSize);
    setDraftTimerPosition(timerPosition);
    setDraftTimerShowMs(timerShowMs);
    setDraftTimerMargin(timerMargin);
    setDraftTimerFloating(timerFloating);
    setDraftTheme(theme);
    onClose();
  };

  const modalStyle: React.CSSProperties = standalone
    ? { position: "fixed", inset: 0, background: "var(--wc-bg-app)", display: "flex", flexDirection: "column", overflow: "hidden" }
    : {
        position: "fixed",
        left: pos.x, top: pos.y,
        width: MODAL_W, height: MODAL_H,
        zIndex: 50000,
        background: "var(--wc-bg-app)",
        border: "1px solid var(--wc-border-strong)",
        borderRadius: 8,
        boxShadow: "0 24px 64px rgba(0,0,0,0.8)",
        display: "flex", flexDirection: "column",
        overflow: "hidden",
      };

  const inner = (
    <>
      {!standalone && (
        <div
          style={{ position: "fixed", inset: 0, zIndex: 49999, background: "rgba(0,0,0,0.45)" }}
          onClick={() => void requestClose()}
        />
      )}

      {/* Floating window */}
      <div
        style={modalStyle}
        onClick={standalone ? undefined : (e) => e.stopPropagation()}
      >
        {/* Draggable title bar */}
        <div
          onMouseDown={startDrag}
          style={{
            height: 40, display: "flex", alignItems: "center",
            padding: "0 14px", flexShrink: 0,
            background: "var(--wc-bg-app)", borderBottom: "1px solid var(--wc-border)",
            cursor: "grab", userSelect: "none",
          }}
        >
          <span style={{ fontSize: 13, fontWeight: 600, color: "var(--wc-text-bright)" }}>
            Preferences
          </span>
          <button
            onClick={() => void requestClose()}
            style={{
              marginLeft: "auto", background: "transparent", border: "none",
              color: "var(--wc-text-muted)", cursor: "pointer", fontSize: 16, lineHeight: 1, padding: 4,
            }}
          >
            ✕
          </button>
        </div>

        {/* Body */}
        <div style={{ display: "flex", flex: 1, overflow: "hidden" }}>
          {/* Sidebar */}
          <div style={{ width: 150, background: "var(--wc-bg-deepest)", borderRight: "1px solid var(--wc-border)", padding: "8px 0", flexShrink: 0 }}>
            {CATEGORIES.map((cat) => (
              <button
                key={cat.id}
                onClick={() => setCategory(cat.id)}
                style={{
                  display: "flex", alignItems: "center", gap: 8,
                  width: "100%", padding: "7px 14px",
                  background: category === cat.id ? "var(--wc-accent)" : "transparent",
                  border: "none",
                  color: category === cat.id ? "var(--wc-accent-fg)" : "var(--wc-text-secondary)",
                  fontSize: 12, cursor: "pointer", textAlign: "left",
                }}
              >
                <svg width={16} height={16} viewBox="0 0 16 16" aria-hidden style={{ flexShrink: 0 }}>
                  {CATEGORY_ICONS[cat.id]}
                </svg>
                {cat.label}
              </button>
            ))}
          </div>

          {/* Content */}
          <div style={{ flex: 1, overflowY: "auto", padding: "18px 22px" }}>
            {draft === null ? (
              <div style={{ display: "flex", flexDirection: "column", gap: 10, alignItems: "center", justifyContent: "center", height: "100%", color: "var(--wc-text-muted)", fontSize: 13 }}>
                {initFailed ? (
                  <>
                    <span style={{ color: "#ef4444" }}>Failed to load preferences.</span>
                    <button style={btnStyle} onClick={() => loadInitial()}>Retry</button>
                  </>
                ) : (
                  "Loading…"
                )}
              </div>
            ) : (
              <>
                {category === "audio" && (
                  <AudioContent
                    machineConfig={draftMachineConfig}
                    audioPrefs={draft.audio}
                    onMachineConfigChange={setDraftMachineConfig}
                    onAudioPrefsChange={(audio) => setDraft({ ...draft, audio })}
                    availableBackends={availableBackends}
                    onImmediateApplyMachine={handleImmediateApplyMachine}
                  />
                )}
                {category === "general" && (
                  <GeneralContent
                    prefs={draft.general}
                    onChange={(general) => setDraft({ ...draft, general })}
                  />
                )}
                {category === "outputs" && <OutputsSection />}
                {category === "display" && (
                  <DisplayContent
                    outputScreen={draftOutputScreen}
                    onScreenChange={(s) => {
                      // Applies immediately: the backend repositions the output
                      // window (fullscreen on the screen / back to floating).
                      setDraftOutputScreen(s);
                      setOutputScreen_(s);
                      void setOutputScreen(s).catch(console.error);
                    }}
                    showOutputTimer={draftShowOutputTimer}
                    onTimerChange={setDraftShowOutputTimer}
                    timerOutput={draftTimerOutput}
                    onTimerOutputChange={setDraftTimerOutput}
                    timerFloating={draftTimerFloating}
                    onTimerFloatingChange={setDraftTimerFloating}
                    timerCountDown={draftTimerCountDown}
                    onTimerModeChange={setDraftTimerCountDown}
                    timerFont={draftTimerFont}
                    onTimerFontChange={setDraftTimerFont}
                    timerFontSize={draftTimerFontSize}
                    onTimerFontSizeChange={setDraftTimerFontSize}
                    timerPosition={draftTimerPosition}
                    onTimerPositionChange={setDraftTimerPosition}
                    timerShowMs={draftTimerShowMs}
                    onTimerShowMsChange={setDraftTimerShowMs}
                    timerMargin={draftTimerMargin}
                    onTimerMarginChange={setDraftTimerMargin}
                    timerPreview={timerPreview}
                    onTimerPreviewChange={setTimerPreview}
                    committedTimerStyle={{ font: timerFont, fontSize: timerFontSize, position: timerPosition, margin: timerMargin }}
                  />
                )}
                {category === "personalization" && (
                  <PersonalizationContent
                    theme={draftTheme}
                    onThemeChange={setDraftTheme}
                  />
                )}
                {category === "network" && (
                  <>
                    <NetworkInterfaceSection />
                    <SyncSection />
                    <RemoteSection />
                    <OscContent
                      config={oscConfig}
                      onChange={async (c) => {
                        setOscConfig_(c);
                        try { await setOscConfig(c); } catch (e) { console.error(e); }
                      }}
                    />
                    <TcPreferences />
                    <MidiTriggerPreferences />
                  </>
                )}
              </>
            )}
          </div>
        </div>

        {/* Footer */}
        <div style={{
          height: applyError ? "auto" : 46, display: "flex", flexDirection: "column",
          justifyContent: "center",
          borderTop: "1px solid var(--wc-border)", flexShrink: 0,
          background: "var(--wc-bg-app)",
        }}>
          {applyError && (
            <div style={{ padding: "6px 16px 0", fontSize: 11, color: "#ef4444" }}>
              {applyError}
            </div>
          )}
          <div style={{ display: "flex", alignItems: "center", justifyContent: "flex-end", gap: 8, padding: "8px 16px" }}>
            {justApplied && (
              <span style={{ fontSize: 11, color: "#4ade80", marginRight: 4 }}>
                ✓ Applied
              </span>
            )}
            <button
              onClick={() => void handleApply()}
              disabled={draft === null}
              style={{ ...btnStyle, padding: "5px 16px", fontSize: 12, background: "var(--wc-accent)", border: "1px solid var(--wc-accent-hover)", color: "var(--wc-accent-fg)", opacity: draft === null ? 0.5 : 1 }}
            >
              Apply
            </button>
            <button onClick={() => void requestClose()} style={{ ...btnStyle, padding: "5px 16px", fontSize: 12 }}>
              Close
            </button>
          </div>
        </div>
      </div>
    </>
  );

  return standalone ? inner : createPortal(inner, document.body);
}
