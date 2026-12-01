// Network device library: default ports and ready-made messages for common
// show gear. Ports are the vendors' documented defaults; every one can be
// changed on the device, so the patch stays editable.
import type { OscArg, OscMessage } from "./types";

export interface DevicePreset {
  label: string;
  /** Fields copied into the message (patch_id is kept). */
  message: Partial<OscMessage>;
}

export interface DeviceProfile {
  id: string;
  name: string;
  port: number;
  /** One line shown under the picker. */
  note: string;
  presets: DevicePreset[];
}

const osc = (address: string, ...args: OscArg[]): Partial<OscMessage> => ({ kind: "osc", address, args, payload: "" });
const f = (value: number): OscArg => ({ type: "float", value });
const i = (value: number): OscArg => ({ type: "int", value });

export const DEVICE_LIBRARY: DeviceProfile[] = [
  {
    id: "qlab", name: "QLab", port: 53000,
    note: "OSC over UDP. Turn on OSC access in QLab’s workspace settings.",
    presets: [
      { label: "GO", message: osc("/go") },
      { label: "Stop all", message: osc("/stop") },
      { label: "Panic", message: osc("/panic") },
      { label: "Start cue 1", message: osc("/cue/1/start") },
    ],
  },
  {
    id: "eos", name: "ETC Eos", port: 8000,
    note: "OSC over UDP to the console’s OSC UDP RX port (ETC suggests 8000). Enable OSC RX in Setup → Show Control.",
    presets: [
      { label: "GO (main playback)", message: osc("/eos/key/go_0") },
      { label: "Fire cue 1", message: osc("/eos/cue/1/fire") },
      { label: "Fire list 1, cue 1", message: osc("/eos/cue/1/1/fire") },
      { label: "Submaster 1 level", message: osc("/eos/sub/1", f(1)) },
    ],
  },
  {
    id: "x32", name: "Behringer X32 / Midas M32", port: 10023,
    note: "OSC over UDP. Faders take 0.0–1.0; fade them with “Fade the numbers”.",
    presets: [
      { label: "Channel 1 fader", message: osc("/ch/01/mix/fader", f(0.75)) },
      { label: "Channel 1 mute (0 = muted)", message: osc("/ch/01/mix/on", i(0)) },
      { label: "Main LR fader", message: osc("/main/st/mix/fader", f(0.75)) },
    ],
  },
  {
    id: "resolume", name: "Resolume Arena / Avenue", port: 7000,
    note: "OSC over UDP. Turn on OSC input in Preferences → OSC.",
    presets: [
      { label: "Launch column 1", message: osc("/composition/columns/1/connect", i(1)) },
      { label: "Next column", message: osc("/composition/connectnextcolumn", i(1)) },
      { label: "Layer 1, clip 1", message: osc("/composition/layers/1/clips/1/connect", i(1)) },
      { label: "Layer 1 opacity", message: osc("/composition/layers/1/video/opacity", f(1)) },
    ],
  },
  {
    id: "millumin", name: "Millumin", port: 5000,
    note: "OSC over UDP to Millumin’s OSC input port.",
    presets: [
      { label: "Launch column 1", message: osc("/millumin/action/launchColumn", i(1)) },
      { label: "Pause timeline", message: osc("/millumin/action/pauseTimeline") },
    ],
  },
  {
    id: "watchout", name: "WATCHOUT (production)", port: 3040,
    note: "Text over TCP; each command ends with a carriage return. WATCHOUT 7 Director and display clusters use port 3039.",
    presets: [
      { label: "Run main timeline", message: { kind: "tcp_text", payload: "run\\r", address: "", args: [] } },
      { label: "Halt main timeline", message: { kind: "tcp_text", payload: "halt\\r", address: "", args: [] } },
      { label: "Run aux timeline", message: { kind: "tcp_text", payload: "run \"Timeline\"\\r", address: "", args: [] } },
    ],
  },
  {
    id: "pjlink", name: "Projector (PJLink)", port: 4352,
    note: "PJLink class 1 over TCP. Set the password on the message if the projector has one.",
    presets: [
      { label: "Power on", message: { kind: "pjlink", payload: "POWR 1", address: "", args: [] } },
      { label: "Power off", message: { kind: "pjlink", payload: "POWR 0", address: "", args: [] } },
      { label: "Shutter close", message: { kind: "pjlink", payload: "AVMT 31", address: "", args: [] } },
      { label: "Shutter open", message: { kind: "pjlink", payload: "AVMT 30", address: "", args: [] } },
    ],
  },
];

/** The library entry a patch was made from (by name), if any. */
export function deviceForPatch(patchName: string | undefined): DeviceProfile | undefined {
  if (!patchName) return undefined;
  const n = patchName.toLowerCase();
  return DEVICE_LIBRARY.find((d) => n.startsWith(d.name.toLowerCase()));
}

/** `msg` with a preset applied (destination kept, fade cleared). */
export function applyPreset(msg: OscMessage, preset: DevicePreset): OscMessage {
  return { ...msg, address: "", args: [], payload: "", ...preset.message, fade: null, patch_id: msg.patch_id };
}
