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
const str = (value: string): OscArg => ({ type: "str", value });
const tcp = (payload: string): Partial<OscMessage> => ({ kind: "tcp_text", payload, address: "", args: [] });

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
  {
    id: "grandma3", name: "grandMA3", port: 8000,
    note: "OSC over UDP. In the console’s In & Out → OSC, add a line on this port with prefix “gma3” and Receive Command on.",
    presets: [
      { label: "Command: Go Sequence 1", message: osc("/gma3/cmd", str("Go Sequence 1")) },
      { label: "Command: Off Sequence 1", message: osc("/gma3/cmd", str("Off Sequence 1")) },
      { label: "Executor 201 fader (page 1)", message: osc("/gma3/Page1/Fader201", i(100)) },
    ],
  },
  {
    id: "magicq", name: "ChamSys MagicQ", port: 8000,
    note: "OSC over UDP. MagicQ has no OSC port until you set one in Setup → View Settings → Network; use the same number here.",
    presets: [
      { label: "GO on playback 1", message: osc("/pb/1/go") },
      { label: "Playback 1 fader (0–100)", message: osc("/pb/1", i(100)) },
      { label: "Release playback 1", message: osc("/pb/1/release") },
      { label: "Jump playback 1 to cue 1", message: osc("/pb/1/1") },
    ],
  },
  {
    id: "disguise", name: "disguise (d3)", port: 7401,
    note: "OSC over UDP to the OSC device’s receive port (7401 by default), with an OSC transport engaged in Designer.",
    presets: [
      { label: "Play", message: osc("/d3/showcontrol/play") },
      { label: "Stop", message: osc("/d3/showcontrol/stop") },
      { label: "Next track", message: osc("/d3/showcontrol/nexttrack") },
      { label: "Go to cue 1.0.0", message: osc("/d3/showcontrol/cue", i(1), i(0), i(0)) },
    ],
  },
  {
    id: "companion", name: "Bitfocus Companion", port: 12321,
    note: "OSC over UDP. Turn on the OSC listener in Companion’s settings. Rows and columns count from 0.",
    presets: [
      { label: "Press page 1, row 0, column 0", message: osc("/location/1/0/0/press") },
      { label: "Set custom variable “cue”", message: osc("/custom-variable/cue/value", str("intro")) },
    ],
  },
  {
    id: "ableton", name: "Ableton Live (AbletonOSC)", port: 11000,
    note: "OSC over UDP through the free AbletonOSC control surface (Live → Preferences → Link / Tempo / MIDI). Tracks and clips count from 0.",
    presets: [
      { label: "Start playing", message: osc("/live/song/start_playing") },
      { label: "Stop playing", message: osc("/live/song/stop_playing") },
      { label: "Fire track 1, clip 1", message: osc("/live/clip/fire", i(0), i(0)) },
      { label: "Stop all clips", message: osc("/live/song/stop_all_clips") },
    ],
  },
  {
    id: "reaper", name: "REAPER", port: 8000,
    note: "OSC over UDP. Add an OSC control surface in Preferences → Control/OSC/web, mode Local port, Default pattern config.",
    presets: [
      { label: "Play", message: osc("/play") },
      { label: "Stop", message: osc("/stop") },
      { label: "Record", message: osc("/record") },
    ],
  },
  {
    id: "ardour", name: "Ardour", port: 3819,
    note: "OSC over UDP. Turn OSC on in Preferences → Control Surfaces.",
    presets: [
      { label: "Play", message: osc("/transport_play") },
      { label: "Stop", message: osc("/transport_stop") },
      { label: "Go to start", message: osc("/goto_start") },
      { label: "Locate to marker 1", message: osc("/marker", i(1)) },
    ],
  },
  {
    id: "qsys", name: "Q-SYS Core (ECP)", port: 1702,
    note: "External Control Protocol: text over TCP, one command per line. Controls must be Named Controls in Q-SYS Designer.",
    presets: [
      { label: "Set a control’s value", message: tcp("csv MainGain -10\\n") },
      { label: "Trigger a control", message: tcp("ct PlayButton\\n") },
      { label: "Ramp a control (2 s)", message: tcp("csvr MainGain -40 2\\n") },
    ],
  },
  {
    id: "watchout7", name: "WATCHOUT 7", port: 8000,
    note: "OSC over UDP to a node (TCP 8001 also listens). Timelines by number; send messages one at a time — no bundles.",
    presets: [
      { label: "Play timeline 1", message: osc("/wo/play/1") },
      { label: "Pause timeline 1", message: osc("/wo/pause/1") },
      { label: "Stop timeline 1", message: osc("/wo/stop/1") },
      { label: "Jump timeline 1 to cue 1", message: osc("/wo/play/1/1") },
      { label: "Jump timeline 1 to 10 s", message: osc("/wo/play/1", f(10)) },
    ],
  },
  {
    id: "totalmix", name: "RME TotalMix FX", port: 7001,
    note: "OSC over UDP; enable OSC in TotalMix’s settings. Every value is a float 0.0–1.0, and faders follow the row selected with /1/busInput, /1/busPlayback or /1/busOutput.",
    presets: [
      { label: "Main volume", message: osc("/1/mastervolume", f(0.8)) },
      { label: "Fader 1 of the selected row", message: osc("/1/volume1", f(0.8)) },
      { label: "Select the input row", message: osc("/1/busInput", f(1)) },
      { label: "Main mono on", message: osc("/1/mainMono", f(1)) },
    ],
  },
  {
    id: "hog4", name: "Hog 4", port: 7001,
    note: "OSC over UDP to the HogNet port (no broadcasts). Enable OSC In in the console’s Open Sound Control settings; ETC suggests input port 7001.",
    presets: [
      { label: "Go cuelist 1", message: osc("/hog/playback/go/0", i(1)) },
      { label: "Halt cuelist 1", message: osc("/hog/playback/halt/0", i(1)) },
      { label: "Release cuelist 1", message: osc("/hog/playback/release/0", i(1)) },
      { label: "Go scene 1", message: osc("/hog/playback/go/1", i(1)) },
      { label: "Go macro 1", message: osc("/hog/playback/go/2", i(1)) },
    ],
  },
  {
    id: "lisa", name: "L-ISA Controller", port: 8880,
    note: "OSC over UDP; L-ISA Controller always listens on 8880. Snapshots are fired by their OSC ID (set in the snapshot list). Values are floats 0.0–1.0.",
    presets: [
      { label: "Fire snapshot 1 (OSC ID)", message: osc("/ext/snap/1/f") },
      { label: "Fire next snapshot", message: osc("/ext/snap/n/f") },
      { label: "Fire previous snapshot", message: osc("/ext/snap/p/f") },
      { label: "Refire current snapshot", message: osc("/ext/snap/c/f") },
      { label: "Master gain", message: osc("/ext/master/gain", f(0.8)) },
      { label: "Source 1 pan", message: osc("/ext/src/1/p", f(0.5)) },
    ],
  },
  {
    id: "ontime", name: "Ontime", port: 8888,
    note: "OSC over UDP. Turn on OSC input in Ontime (Editor → Settings → Automation); 8888 is its default input port.",
    presets: [
      { label: "Start loaded event", message: osc("/ontime/start") },
      { label: "Start next event", message: osc("/ontime/start/next") },
      { label: "Start event at index 1", message: osc("/ontime/start/index", i(1)) },
      { label: "Pause", message: osc("/ontime/pause") },
      { label: "Stop", message: osc("/ontime/stop") },
      { label: "Load next event", message: osc("/ontime/load/next") },
      { label: "Load previous event", message: osc("/ontime/load/previous") },
      { label: "Reload current event", message: osc("/ontime/reload") },
      { label: "Roll mode", message: osc("/ontime/roll") },
    ],
  },
  {
    id: "galaxy", name: "Meyer Sound GALAXY", port: 25004,
    note: "OSC over UDP; a GALAXY always listens on 25004 (a virtual GALAXY from 50504).",
    presets: [
      { label: "Recall snapshot 3", message: osc("/recall_snapshot", i(3)) },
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
