// TypeScript types mirroring the Rust backend serialised structs.

export type CueId = string; // UUID as string

export type CueType = "audio" | "memo" | "wait" | "group" | "fade" | "stop" | "devamp" | "video" | "image" | "osc" | "midi" | "midi_file" | "light" | "mic" | "timecode" | "text" | "camera" | "script" | "powerpoint" | CommandCueType;

/** Cues whose action is performed on *other* cues (QLab's control cues).
 *  Distinct types — own colour, own row label, 1:1 with QLab on import — over
 *  one shared Rust implementation. Grouped behind the toolbar's "+ Command". */
export type CommandCueType = "start" | "pause" | "resume" | "load" | "reset" | "goto" | "arm" | "disarm" | "target";

/** Hints are kept short enough to stay on one line in the toolbar dropdown —
 *  a wrapped row breaks the menu's rhythm. The inspector carries the longer
 *  explanation. */
export const COMMAND_CUE_TYPES: { type: CommandCueType; label: string; hint: string }[] = [
  { type: "start",  label: "Start",  hint: "Trigger the targets" },
  { type: "pause",  label: "Pause",  hint: "Pause the targets" },
  { type: "resume", label: "Resume", hint: "Resume the targets" },
  { type: "load",   label: "Load",   hint: "Bring them up paused" },
  { type: "reset",  label: "Reset",  hint: "Return them to standby" },
  { type: "goto",   label: "Goto",   hint: "Move the Playhead there" },
  { type: "arm",    label: "Arm",    hint: "Enable the targets" },
  { type: "disarm", label: "Disarm", hint: "Disable the targets" },
  { type: "target", label: "Target", hint: "Give a cue a new target" },
];

export const isCommandCueType = (t: CueType): t is CommandCueType =>
  COMMAND_CUE_TYPES.some((c) => c.type === t);

/** Accent color per cue type — the single source of truth for the toolbar
 *  buttons (App.tsx) and the cue-list context menu (CueListView.tsx). */
export const CUE_TYPE_COLORS: Record<CueType, string> = {
  audio:    "#3b82f6",          // blue
  video:    "#a78bfa",
  image:    "#86efac",
  stop:     "#ef4444",
  fade:     "#ec4899",
  wait:     "#fb923c",
  group:    "#fde047",
  midi:     "var(--wc-accent)", // the green audio used to be
  midi_file: "#2dd4bf",         // teal — a MIDI cue, but one that has a length
  osc:      "#06b6d4",
  light:    "#fbbf24",
  mic:      "#22d3ee",          // cyan
  timecode: "#ff2d9c",          // hot pink
  text:     "var(--wc-text-secondary)", // neutral: readable on dark and light
  memo:     "var(--wc-text-secondary)",
  camera:   "#34d399",          // emerald
  devamp:   "#facc15",          // amber — the "release the vamp" action
  // Command cues: one hue family so they read as a group in the cue list,
  // shaded by what they do — go, hold, restore, arm.
  start:    "#4ade80",
  resume:   "#4ade80",
  pause:    "#facc15",
  load:     "#eab308",
  reset:    "#38bdf8",
  goto:     "#0ea5e9",
  arm:      "#fb923c",
  disarm:   "#f97316",
  target:   "#c084fc",          // violet — rewires another cue
  script:   "#94a3b8",       // slate — a utility cue, not a stage element
  powerpoint: "#ea580c",     // burnt orange — slides
};

/** Kinds of fade curve. `linear` is the hand-editable one: points set where
 *  the curve goes, Alt-dragging a segment sets how it gets there. (An earlier
 *  build had a separate smoothing mode; Alt-bending replaced it.) */
export type CurveKind = "linear" | "s_curve" | "exponential" | "parametric";

/** One control point. Both axes normalised 0..1: `t` is elapsed fade time,
 *  `v` is progress towards the target. The (0,0) and (1,1) endpoints are
 *  implicit and never stored, so a curve always reaches its target. */
export interface CurvePoint {
  t: number;
  v: number;
}

/** One fade envelope. */
export interface CurveShape {
  kind: CurveKind;
  /** Shaping parameter for the parametric kind, roughly -10..10. */
  intensity: number;
  /** Control points, meaningful for the linear and custom kinds. */
  points: CurvePoint[];
  /** Per-segment bow, -1..1, one per gap between resolved points. Alt-drag on
   *  a segment sets it; 0 leaves the segment as the kind draws it. */
  bends: number[];
}

/** The rising and falling envelopes of one fade. QLab's lock button mirrors
 *  them; `mirrored` is that lock, and is the default because a single curve
 *  used to drive both directions. */
export interface FadeShapes {
  up: CurveShape;
  down: CurveShape;
  mirrored: boolean;
}

export const DEFAULT_CURVE_SHAPE: CurveShape = { kind: "s_curve", intensity: 0, points: [], bends: [] };

export const CURVE_KIND_LABELS: Record<CurveKind, string> = {
  s_curve: "S-Curve",
  linear: "Linear (editable)",
  parametric: "Parametric Curve",
  exponential: "Exponential",
};

/** Whether control points do anything for this kind. */
export const curveUsesPoints = (kind: CurveKind) => kind === "linear";

/** One line of the QLab import report: what a QLab cue became. */
export interface ImportedCue {
  qlab_class: string;
  cue_number: string | null;
  cue_name: string;
  cued_type: string;
  /** Set when the cue could not be represented faithfully. */
  note: string | null;
}

/** Outcome of importing a QLab workspace. */
export interface ImportReport {
  workspace_name: string;
  cue_count: number;
  cue_list_count: number;
  /** Cues needing a look — placeholders, or imported deliberately incomplete. */
  needs_attention: number;
  media_found: number;
  media_missing: string[];
  /** Extra video outputs created from QLab's stages / surfaces (names). */
  video_outputs: string[];
  cues: ImportedCue[];
  /** Workspace-level items to check (e.g. a rebuilt light patch). */
  notes?: string[];
}

/** Kinds of MIDI message that can fire a cue. */
export type MidiTriggerType = "note_on" | "note_off" | "control_change" | "program_change" | "key_pressure" | "channel_pressure";

/** A MIDI message bound to a cue. Stored on the Cue List, not the cue, so any
 *  cue type can carry one and it survives the rebuild every inspector edit does. */
export interface MidiTrigger {
  message_type: MidiTriggerType;
  /** 1–16, or 0 for any channel (omni). */
  channel: number;
  /** Note number, controller number, or program number. */
  data1: number;
  /** Fire on any note / controller / program (ignore data1). */
  any_data1?: boolean;
  /** Required velocity / value. `null` = any — right for a note, whereas a
   *  footswitch that also sends 0 on release wants 127. */
  data2: number | null;
}

/** Machine-level MIDI trigger settings: which input drives per-cue triggers. */
export interface MidiTriggerConfig {
  enabled: boolean;
  port: string | null;
  /** Obey MIDI Machine Control Play / Stop / Pause (opt-in). */
  mmc_transport?: boolean;
  /** MMC device ID 0–126 (127 = "all" is always accepted). */
  mmc_device_id?: number;
}

/** Memo Cue payload. A Memo performs no action; `memo_text` is its whole
 *  point — the note the operator reads in the cue list. */
/** What a PowerPoint cue does to the running slide show. */
export type PptAction = "next" | "previous" | "go_to_slide" | "first" | "last" | "start_show" | "end_show";

/** PowerPoint cue payload. */
export interface PowerPointCueData extends CueSummary {
  notes: string;
  ppt_action: PptAction;
  /** 1-based; used by "go_to_slide". */
  ppt_slide: number;
}

export interface MemoCueData extends CueSummary {
  notes: string;
  memo_text: string;
}

/** MIDI File Cue payload. `sequence_duration_ms`, `track_count`, `channels`
 *  and `parse_error` are read-only: the backend derives them from the file
 *  every time it is parsed, and ignores them on the way back in. */
export interface MidiFileCueData extends CueSummary {
  notes: string;
  file_path: string | null;
  port_name: string;
  playback_rate: number;
  sequence_duration_ms: number | null;
  track_count: number | null;
  channels: number[] | null;
  parse_error: string | null;
}

/** Script Cue payload. Arguments are pre-split: no shell is involved, so a
 *  path containing spaces is one argument and needs no quoting. */
export interface ScriptCueData extends CueSummary {
  notes: string;
  command: string;
  args: string[];
  working_dir: string | null;
  timeout_ms: number;
}

export type CueState = "standby" | "running" | "paused" | "completed";

export type ContinueMode = "do_not_continue" | "auto_continue" | "auto_follow";

export type CueColor =
  | "none"
  | "red"
  | "orange"
  | "yellow"
  | "green"
  | "cyan"
  | "blue"
  | "purple"
  | "pink"
  | "white"
  | "black";

export type FadeCurve = "linear" | "s_curve" | "exponential";

export type GroupMode = "simultaneous" | "sequential" | "playlist" | "start_random";

export interface FadeSpec {
  duration_ms: number;
  curve: FadeCurve;
}

/** Compact row data used to render the cue list table. */
export interface CueSummary {
  id: CueId;
  cue_type: CueType;
  name: string;
  number: string | null;
  notes: string;
  state: CueState;
  continue_mode: ContinueMode;
  color: CueColor;
  pre_wait_ms: number;
  post_wait_ms: number;
  duration_ms: number | null;
  file_path: string | null;
  /** Memo Cue only: the note shown in the Target column, where a media cue
   *  shows its filename. */
  memo_text?: string;
  /** Network cues: "patch  /address" for the Target column. */
  net_target?: string;
  /** Fade, Stop, Devamp and Command cues: the cues they act on (Target column). */
  target_ids?: CueId[];
  /** Targets given by cue number only (not yet resolved to an id). */
  target_numbers?: string[];
  /** True while the audio file is being decoded in a background thread. */
  is_loading: boolean;
  /** True when this cue is disabled — skipped by the transport on GO. */
  is_disabled: boolean;
  /** True when this cue's media file was assigned but is now missing from disk. */
  is_broken: boolean;
  /** True for non-critical problems (no file assigned, zero duration, empty group). */
  is_warning: boolean;
  /** True when the cue can be scrubbed while it plays (seekCue moves it). */
  seekable: boolean;
  /** Human-readable warning description, present when is_warning is true. */
  warning_message?: string;
  /** Output Patch name this cue plays through (explicit or workspace default).
   *  Absent for cue types with no audio output. */
  output_patch_name?: string;
  /** Duration of one loop iteration in ms (raw file duration, no loop multiplier). null for non-media cues. */
  file_duration_ms: number | null;
  /** For Group cues: direct child cue summaries (recursive). */
  children?: CueSummary[];
  /** For Group cues: playback mode. */
  group_mode?: GroupMode;
  /** For Playlist Group cues: whether the playlist loops (wraps last → first). */
  playlist_loop?: boolean;
  /** For running Sequential/Playlist Group cues: ID of the currently active child. */
  active_child_id?: string;
}

/** Full cue data returned by get_cue. */
/** Play count meaning "loop this slice forever" (a vamp) — u32::MAX. */
export const PLAY_COUNT_INFINITE = 4294967295;

/** QLab-style slices: markers split the clip into segments, each with a play
 *  count (PLAY_COUNT_INFINITE = vamp until a Devamp Cue releases it). */
export interface SliceList {
  /** Marker positions in ms from file start, sorted ascending. */
  markers: number[];
  /** Play count per segment (markers.length + 1 entries). */
  play_counts: number[];
}

export const EMPTY_SLICES: SliceList = { markers: [], play_counts: [1] };

export interface AudioCueData extends CueSummary {
  notes: string;
  volume_db: number;
  pan: number;
  /** Crosspoint levels in dB, `[input channel][patch channel]`. `null` = the
   *  cue routes with Pan instead. Replaces pan when set. */
  level_matrix?: number[][] | null;
  /** Gang letter per matrix column ("" = none). */
  level_gangs?: string[];
  /** Per-output trim in dB per matrix column (QLab output faders). */
  output_trims_db?: number[];
  /** Object audio position; the level matrix is computed from it. */
  object?: { x: number; y: number; spread: number; width: number } | null;
  fade_in_ms: number | null;
  fade_in_curve: FadeCurve | null;
  fade_out_ms: number | null;
  fade_out_curve: FadeCurve | null;
  start_time_ms: number | null;
  end_time_ms: number | null;
  loop_count: number;
  output_patch_id: string | null;
  rate: number;
  slices: SliceList;
}

/** How the source frame is mapped onto the output surface. */
export type FitMode = "fit" | "fill" | "stretch";

/** Per-cue visual geometry for Video and Image cues. */
export interface VideoGeometry {
  fit_mode: FitMode;
  /** Horizontal offset as a fraction of the scaled video width (−1..1). */
  pan_x: number;
  /** Vertical offset as a fraction of the scaled video height (−1..1). */
  pan_y: number;
  /** Linear scale factor (1.0 = 100%). */
  scale: number;
  /** Clockwise rotation in degrees (0–359). */
  rotation: number;
  /** Crop per edge as a fraction of the source size (0..0.45 each). */
  crop_left: number;
  crop_right: number;
  crop_top: number;
  crop_bottom: number;
}

/** Neutral geometry (engine defaults). */
export const DEFAULT_GEOMETRY: VideoGeometry = {
  fit_mode: "fit",
  pan_x: 0,
  pan_y: 0,
  scale: 1,
  rotation: 0,
  crop_left: 0,
  crop_right: 0,
  crop_top: 0,
  crop_bottom: 0,
};

/** How a visual cue's pixels combine with the layers below it. */
export type BlendMode =
  | "normal" | "add" | "multiply" | "screen" | "overlay"
  | "soft_light" | "hard_light" | "darken" | "lighten"
  | "color_dodge" | "color_burn" | "difference" | "exclusion" | "subtract";

/** Compositing properties of a visual cue (QLab layer model). */
export interface LayerStyle {
  /** Stacking order 1–1000 (higher = closer to the viewer). null = automatic (newest on top). */
  layer: number | null;
  /** Base opacity 0.0–1.0. */
  opacity: number;
  blend_mode: BlendMode;
  /** Colour correction; absent = unchanged. */
  color?: ColorAdjust;
}

/** Per-layer colour correction (applied on the GPU before blending). */
export interface ColorAdjust {
  /** −1 … 1, 0 = unchanged. */
  brightness: number;
  /** 0 … 2, 1 = unchanged. */
  contrast: number;
  /** 0 (greyscale) … 2, 1 = unchanged. */
  saturation: number;
  /** Degrees −180 … 180, 0 = unchanged. */
  hue: number;
  /** 0.2 … 5, 1 = unchanged (above 1 brightens mid-tones). */
  gamma: number;
  invert: boolean;
  /** Blur radius in output pixels, 0 … 64. */
  blur: number;
  key: KeyMode;
  /** Chroma key colour, RGB 0–1. */
  key_color: [number, number, number];
  /** 0 … 1. */
  key_threshold: number;
  /** 0 … 1. */
  key_softness: number;
  /** Sepia tone, 0 … 1. */
  sepia?: number;
  /** Levels per channel, 2 … 32 (0 = off). */
  posterize?: number;
  /** Block size in output pixels, 0 … 256 (0 = off). */
  pixelate?: number;
  /** Darken the edges, 0 … 1. */
  vignette?: number;
}

export type KeyMode = "none" | "chroma" | "luma";

export const DEFAULT_COLOR_ADJUST: ColorAdjust = {
  brightness: 0, contrast: 1, saturation: 1, hue: 0, gamma: 1, invert: false, blur: 0,
  key: "none", key_color: [0, 1, 0], key_threshold: 0.25, key_softness: 0.1,
  sepia: 0, posterize: 0, pixelate: 0, vignette: 0,
};

/** Default compositing (automatic layer, fully opaque, normal blending). */
export const DEFAULT_LAYER_STYLE: LayerStyle = {
  layer: null,
  opacity: 1,
  blend_mode: "normal",
};

/** Full cue data returned by get_cue for a Video Cue. */
export interface VideoCueData extends CueSummary {
  notes: string;
  volume_db: number;
  /** Crosspoint levels in dB for the video's audio track. See AudioCueData. */
  level_matrix?: number[][] | null;
  /** Gang letter per matrix column ("" = none). */
  level_gangs?: string[];
  /** Per-output trim in dB per matrix column (QLab output faders). */
  output_trims_db?: number[];
  /** Audio track fade-in. */
  fade_in_ms: number | null;
  fade_in_curve: FadeCurve | null;
  /** Audio track fade-out. */
  fade_out_ms: number | null;
  fade_out_curve: FadeCurve | null;
  /** Visual (GL overlay) fade-in — independent from audio. */
  video_fade_in_ms: number | null;
  video_fade_in_curve: FadeCurve | null;
  /** Visual (GL overlay) fade-out — independent from audio. */
  video_fade_out_ms: number | null;
  video_fade_out_curve: FadeCurve | null;
  start_time_ms: number | null;
  end_time_ms: number | null;
  loop_count: number;
  /** Video output to play on. null = the main output. */
  output_id: string | null;
  output_patch_id: string | null;
  /** Freeze on the last frame at natural EOF instead of cutting to black. */
  hold_last_frame: boolean;
  /** Playback speed, picture and sound together (1 = normal, 0.1–4). */
  rate?: number;
  geometry: VideoGeometry;
  layer_style: LayerStyle;
  slices: SliceList;
  /** Full media duration (serialized form only — summaries carry
   *  file_duration_ms instead). */
  cached_duration_ms?: number | null;
}

/** 9-point position grid for TextCue. */
export type TextPosition =
  | "top_left" | "top_center" | "top_right"
  | "middle_left" | "center" | "middle_right"
  | "bottom_left" | "bottom_center" | "bottom_right";

/** Full cue data returned by get_cue for a Text Cue. */
export interface TextCueData extends CueSummary {
  notes: string;
  /** Text content to display (multi-line supported). */
  text: string;
  /** Font family name. */
  font: string;
  /** Font size in mpv OSD/ASS points. */
  font_size: number;
  /** Text colour as "#RRGGBB". */
  text_color: string;
  /** Outline and drop shadow. */
  look?: TextLook;
  /** Position on the output surface. */
  position: TextPosition;
  /** Video output to show on. null = the main output. */
  output_id: string | null;
  /** Auto-complete after this duration in ms. null = hold until stopped. */
  display_duration_ms: number | null;
}

/** A Text cue's outline and drop shadow (sizes in ASS points). */
export interface TextLook {
  outline_width: number;
  outline_color: string;
  shadow: boolean;
  shadow_color: string;
  /** 0 – 1. */
  shadow_opacity: number;
  shadow_x: number;
  shadow_y: number;
  /** 0 = hard edge. */
  shadow_blur: number;
}

export const DEFAULT_TEXT_LOOK: TextLook = {
  outline_width: 2, outline_color: "#000000", shadow: true, shadow_color: "#000000",
  shadow_opacity: 1, shadow_x: 1, shadow_y: 1, shadow_blur: 0,
};

/** Full cue data returned by get_cue for an Image Cue. */
export interface ImageCueData extends CueSummary {
  notes: string;
  /** Video output to show on. null = the main output. */
  output_id: string | null;
  fade_in_ms: number | null;
  fade_in_curve: FadeCurve | null;
  fade_out_ms: number | null;
  fade_out_curve: FadeCurve | null;
  /** How long the image stays on screen in ms. null = infinite (hold until stopped). */
  display_duration_ms: number | null;
  geometry: VideoGeometry;
  layer_style: LayerStyle;
}

// ---------------------------------------------------------------------------
// Camera types
// ---------------------------------------------------------------------------

/** Where a Camera Cue's live feed comes from (matches the Rust enum tagging). */
export type CameraSource =
  | { kind: "device"; id: string; name: string }
  | { kind: "url"; url: string }
  /** An NDI® source on the network, by name ("MACHINE (Source)"). */
  | { kind: "ndi"; name: string };

/** One connected capture device (from list_camera_devices). */
export interface CameraDeviceInfo {
  id: string;
  name: string;
}

/** Full cue data returned by get_cue for a Camera Cue. */
export interface CameraCueData extends CueSummary {
  notes: string;
  /** Video output to show on. null = the main output. */
  output_id: string | null;
  source: CameraSource;
  /** Visual (GL overlay) fade-in from black. */
  video_fade_in_ms: number | null;
  video_fade_in_curve: FadeCurve | null;
  /** Visual (GL overlay) fade-out to black on stop. */
  video_fade_out_ms: number | null;
  video_fade_out_curve: FadeCurve | null;
  geometry: VideoGeometry;
  layer_style: LayerStyle;
  /** NDI sources: play the source's sound too. */
  ndi_audio?: boolean;
  /** Output Patch for that sound (null = the workspace default). */
  audio_output_patch_id?: string | null;
  /** Level of that sound, dB. */
  audio_volume_db?: number;
}

// ---------------------------------------------------------------------------
// MIDI types
// ---------------------------------------------------------------------------

export type MidiMessageType =
  | "note_on" | "note_off" | "control_change" | "program_change"
  | "key_pressure" | "channel_pressure" | "pitch_bend" | "msc" | "sysex";

/** MIDI Show Control command (MSC 1.0). */
export type MscCommand =
  | "go" | "stop" | "resume" | "load" | "set" | "fire"
  | "all_off" | "restore" | "reset" | "go_off";

export interface MidiMessage {
  port_name: string;
  message_type: MidiMessageType;
  /** MIDI channel 1–16 */
  channel: number;
  /** Note / CC number / program / pressure (0–127) */
  data1: number;
  /** Velocity / CC value / key pressure (0–127) */
  data2: number;
  /** Pitch bend −8192 … 8191 (pitch_bend only) */
  bend?: number;
  /** MSC device ID 0–127 (127 = all-call) */
  msc_device_id?: number;
  /** MSC command format (1 lighting, 16 sound, 127 all, …) */
  msc_command_format?: number;
  msc_command?: MscCommand;
  msc_q_number?: string;
  msc_q_list?: string;
  msc_q_path?: string;
  msc_macro?: number;
  msc_control?: number;
  msc_value?: number;
  /** Raw SysEx as hex (sysex only) */
  sysex_hex?: string;
  /** QLab MIDI fade: the value steps to `end_value` over the time
   *  (Control Change, pressures, pitch bend). */
  fade?: MidiFade | null;
}

export interface MidiFade {
  duration_ms: number;
  /** 0–127, or −8192…8191 for pitch bend. */
  end_value: number;
  curve: "linear" | "s_curve";
}

/** Full cue data returned by get_cue for a MIDI Cue. */
export interface MidiCueData extends CueSummary {
  notes: string;
  messages: MidiMessage[];
}

/** Full cue data returned by get_cue for a Fade Cue. */
export interface FadeCueData extends CueSummary {
  notes: string;
  /** UUIDs of cues to fade (empty = no-op). */
  target_cue_ids: string[];
  /** Display labels kept in sync with target_cue_ids. */
  target_cue_numbers: string[];
  /** Target audio volume in dB (−60 = silence, 0 = unity). */
  target_volume_db: number;
  /** Target visual brightness in percent (0 = black, 100 = fully visible). Independent from volume. */
  target_brightness_pct: number;
  /** Target stereo pan (-1 = left, +1 = right); null = leave pan untouched. */
  target_pan: number | null;
  /** When true (default) the fade drives volume toward target_volume_db; false = pan-only. */
  fade_volume: boolean;
  /** Fade duration in milliseconds. */
  fade_duration_ms: number;
  /** Legacy single-curve name. Still written for older builds; `fade_shapes`
   *  is what the engine uses. */
  fade_curve: FadeCurve;
  /** Rising and falling envelopes — QLab's Curve tab. */
  fade_shapes: FadeShapes;
  /** Stop the target cue(s) once the fade completes. */
  stop_at_end: boolean;
  /** Crossfade: a visual cue started by this Fade so the picture dissolves from
   *  the targets into it. null = plain fade. */
  crossfade_into_id: string | null;
  /** How the crossfade's new picture replaces the old one. */
  transition?: Transition;
  /** Wipe / iris edge softness, 0–1. */
  transition_softness?: number;
  /** Geometry fade on the visual targets (QLab's Geometry tab). null = none. */
  geometry: GeometryFade | null;
  /** When true (default) the fade drives the pictures' brightness toward
   *  target_brightness_pct; false = a geometry-only fade. */
  fade_opacity: boolean;
  /** Fade the targets' video effects to `target_effects`. */
  fade_effects?: boolean;
  target_effects?: ColorAdjust;
}

/** Curve-mode geometry targets; each null = not faded. */
export interface CurveGeometry {
  /** Layer offset [x, y] as a fraction of the output's width / height.
   *  Centre origin, **+Y = up** (QLab's convention). */
  translation: [number, number] | null;
  /** Scale factor (1 = unchanged). */
  scale: number | null;
  /** Rotation about the output centre, degrees clockwise. */
  rotation_deg: number | null;
}

/** A property one axis of a path drives. */
/** What a path axis drives: position (fractions of the output, + = right /
 *  up), scale (a factor, 1 = as set) or rotation (degrees, + = anticlockwise). */
export type PathParam = "translation_x" | "translation_y" | "scale" | "rotation";

/** Path-mode geometry (QLab 5.4): constant speed along the path; the fade's
 *  curve shapes do not apply. */
export interface PathGeometry {
  /** Points [x, y], start first, in the units of x_param / y_param — for
   *  translation, fractions of the output (centre origin, +Y = up). ≥ 2. */
  points: [number, number][];
  /** Catmull-Rom spline through the points (false = straight segments). */
  smooth: boolean;
  /** Fraction of the duration (0–1) spent joining the path from where the
   *  picture is; the path before that point is skipped. */
  merge: number;
  /** Repeat until the Fade is stopped (it then has no duration). */
  loop_path: boolean;
  x_param: PathParam;
  y_param: PathParam;
}

/** What a Fade Cue does to its pictures' geometry, tagged by mode. */
export type GeometryFade = ({ mode: "curve" } & CurveGeometry) | ({ mode: "path" } & PathGeometry);

/** Full cue data returned by get_cue for a Wait Cue. */
export interface WaitCueData extends CueSummary {
  notes: string;
  /** The configured wait duration in milliseconds. */
  wait_duration_ms: number;
}

/** Full cue data returned by get_cue for a Stop Cue. */
export interface StopCueData extends CueSummary {
  notes: string;
  /** UUIDs of cues to stop. Empty = stop all running cues. */
  target_cue_ids: string[];
  /** Display labels kept in sync with target_cue_ids. */
  target_cue_numbers: string[];
  /** true = immediate cut (no fade); false = soft stop with workspace fade-out. */
  hard_stop_mode: boolean;
  /** Target Cue only: the cue target given to the target cue on GO. */
  new_target_cue_ids?: string[];
  new_target_cue_numbers?: string[];
}

export interface DevampCueData extends CueSummary {
  notes: string;
  /** UUIDs of the cues to devamp. */
  target_cue_ids: string[];
  /** Display labels kept in sync with target_cue_ids. */
  target_cue_numbers: string[];
  /** true = the target stops at the end of its current slice. */
  stop_at_end: boolean;
}

/** Information about a connected monitor. */
export interface ScreenInfo {
  index: number;
  width: number;
  height: number;
  x: number;
  y: number;
  is_primary: boolean;
}

export interface DeviceInfo {
  id: string;
  name: string;
  channels: number;
  sample_rate: number;
}

export interface OutputPatch {
  id: string;
  name: string;
  device_id: string;
  channels: number[];
  /** Mixer fader in dB (0 = unity). */
  gain_db: number;
}

/** A named live-audio input mapping (Mic Cues). Mirror of OutputPatch, stored in the workspace. */
export interface InputPatch {
  id: string;
  name: string;
  device_id: string;
  /** Zero-based input device channel indices this patch exposes. */
  channels: number[];
}

/** Full cue data returned by get_cue for a Mic Cue. */
export interface MicCueData extends CueSummary {
  notes: string;
  input_patch_id: string | null;
  /** Device channel indices to take (empty = use the patch's own channels). */
  input_channels: number[];
  output_patch_id: string | null;
  volume_db: number;
  pan: number;
  fade_in_ms: number | null;
  fade_in_curve: FadeCurve | null;
  fade_out_ms: number | null;
  fade_out_curve: FadeCurve | null;
}

export type CueListMode = "sequential" | "cart";

export interface CueListSummary {
  id: string;
  name: string;
  mode: CueListMode;
}

export interface WorkspaceInfo {
  name: string;
  is_modified: boolean;
  file_path: string | null;
}

/** Metadata for an unsaved-work snapshot left by an abnormally-terminated session. */
export interface RecoveryInfo {
  name: string;
  original_path: string | null;
  modified_at: string | null;
  /** Other workspaces with unsaved work (each reopens in its own window). */
  other_workspaces?: number;
}

// --- Preflight (Check Workspace) -------------------------------------------

export type Severity = "error" | "warning";

export interface CueIssue {
  severity: Severity;
  message: string;
}

/** One cue's preflight result (only cues with at least one issue are returned). */
export interface CueValidation {
  cue_id: CueId;
  cue_number: string | null;
  cue_name: string;
  cue_type: CueType;
  issues: CueIssue[];
  /** The unresolved media path when the problem is a missing file (drives relink). */
  missing_file: string | null;
}

export interface RelinkResult {
  relinked: number;
}

// --- Logs ------------------------------------------------------------------

/** One line of the show log (what fired when). */
export interface ShowLogRow {
  /** Local time, `2026-12-27 19:30:05.120`. */
  at: string;
  /** Started, Ended, Paused, Resumed, Stop All or Panic. */
  event: string;
  number: string;
  name: string;
}

export interface LogLine {
  ts: string;
  level: string;
  target: string;
  message: string;
}

// --- Runtime health (device/network faults) --------------------------------

export type HealthLevel = "error" | "warning" | "info";

export interface HealthAlert {
  key: string;
  level: HealthLevel;
  message: string;
  /** Action id the banner maps to a command (e.g. "restore_audio_device"). */
  action: string | null;
  action_label: string | null;
}

export interface CollectReport {
  workspace_path: string;
  files_copied: number;
  files_skipped: number;
  files_missing: string[];
}

export interface WaveformData {
  peaks: number[];
  /** RMS per bin — the "body" of the sound, drawn inside the peak envelope. */
  rms: number[];
  file_duration_s: number;
}

// ---------------------------------------------------------------------------
// OSC types
// ---------------------------------------------------------------------------

export type OscArgType = "int" | "float" | "str" | "bool";

export type OscArg =
  | { type: "int";   value: number }
  | { type: "float"; value: number }
  | { type: "str";   value: string }
  | { type: "bool";  value: boolean };

/** What a Network-cue message sends: OSC, or a raw UDP datagram. */
export type NetMessageKind = "osc" | "udp_text" | "udp_hex" | "tcp_text" | "tcp_hex" | "pjlink";

export interface OscMessage {
  patch_id: string;
  address: string;
  args: OscArg[];
  /** Defaults to "osc" when absent (older workspaces). */
  kind?: NetMessageKind;
  /** Raw UDP payload — text (with \r \n \xHH escapes) or hex, per `kind`;
   *  for "pjlink", the command (e.g. "POWR 1"). */
  payload?: string;
  /** PJLink password (empty = none). */
  password?: string;
  /** OSC only: ramp numeric args to `end_args`. */
  fade?: NetFade | null;
}

/** Network fade: numeric args move from `args` to `end_args`. */
export interface NetFade {
  duration_ms: number;
  rate_hz: number;
  end_args: OscArg[];
  curve: "linear" | "s_curve";
  /** 2D path (QLab 5.4): two arguments follow a drawn path. */
  path?: NetPath | null;
}

/** Two of a Network message's arguments moving along a drawn path. */
export interface NetPath {
  /** [x, y] points, start first, in the arguments' own units. */
  points: [number, number][];
  smooth: boolean;
  /** Repeat until stopped (QLab 5.6); the cue then has no duration. */
  loop_path: boolean;
  x_arg: number;
  y_arg: number;
  /** Editor range [x_min, x_max, y_min, y_max]; playback ignores it. */
  view?: [number, number, number, number] | null;
}

export interface OscPatch {
  id: string;
  name: string;
  ip: string;
  port: number;
}

/** Full cue data returned by get_cue for an OSC Cue. */
export interface OscCueData extends CueSummary {
  notes: string;
  messages: OscMessage[];
}

export interface OscReceiveConfig {
  enabled: boolean;
  port: number;
  allowed_ips: string[];
  /** When set, senders must send `/connect <passcode>` first. Empty = none. */
  passcode?: string;
  /** OSC may run the show (GO, stop, start a cue). Default true. */
  allow_control?: boolean;
  /** OSC may change cues (name, waits, arm…). Default true. */
  allow_edit?: boolean;
  feedback_enabled: boolean;
  feedback_host: string;
  feedback_port: number;
  /** Send rate (Hz) for /cued/cue/{i}/progress|elapsed|remaining|duration.
   *  0 disables progress feedback. */
  feedback_progress_hz: number;
  /** Which open workspace feedback describes, by name. Empty / absent: the
   *  one in front. */
  feedback_workspace?: string;
}

/** One IPv4-capable network interface (Preferences → Network). */
export interface NetworkInterfaceInfo {
  name: string;
  ip: string;
  is_loopback: boolean;
}

/** Machine-level network interface selection. All-null = Automatic. */
export interface NetworkInterfaceConfig {
  interface_name: string | null;
  interface_ip: string | null;
}

// ---------------------------------------------------------------------------
// DMX / Lighting
// ---------------------------------------------------------------------------

export type OutputProtocol = "Sacn" | "ArtNet";

/** One workspace-level universe output mapping (matches `engine::dmx_sink::UniverseOutput`). */
export interface UniverseOutput {
  universe: number;
  protocol: OutputProtocol;
  /** Destination IP string, or null for the sACN multicast group. */
  destination: string | null;
  enabled: boolean;
  /** Art-Net only: Art-Net universe (port-address, counts from 0). Absent on
   *  outputs saved before this existed — those send to `universe`. */
  artnet_universe?: number | null;
}

/** Live output bytes of one universe, pushed via the `dmx-monitor` event. */
export interface DmxUniverseSnapshot {
  universe: number;
  channels: number[];
}

/** Resolution of one fixture parameter on the wire (matches `engine::dmx_engine::ChannelWidth`). */
export type ChannelWidth = "Bit8" | "Bit16";

/** What a fixture parameter controls. */
export type ParamKind =
  | "intensity"
  | "red"
  | "green"
  | "blue"
  | "white"
  | "amber"
  | "uv"
  | "pan"
  | "tilt"
  | "generic";

/** One controllable parameter of a fixture, offset from its base address. */
export interface FixtureParam {
  kind: ParamKind;
  name: string;
  channel_offset: number;
  width: ChannelWidth;
  default: number;
}

/** The channel layout of a kind of lighting instrument. */
export interface FixtureType {
  name: string;
  parameters: FixtureParam[];
}

/** A fixture placed at a DMX address in the workspace patch. */
export interface PatchedFixture {
  id: string;
  label: string;
  universe: number;
  base_address: number;
  fixture_type: FixtureType;
}

/** A detected address clash between two patched fixtures. */
export interface FixtureConflict {
  fixture_a: string;
  fixture_b: string;
  universe: number;
  message: string;
}

/** A named set of fixtures driven together by one Light Cue control. */
export interface FixtureGroup {
  id: string;
  label: string;
  fixture_ids: string[];
}

/** One thing a Light Cue drives: a fixture parameter, or a group parameter-kind. */
export type ParamTarget =
  | { kind: "fixture"; fixture_id: string; param_index: number; value: number }
  | { kind: "group"; group_id: string; param_kind: ParamKind; value: number };

/** Full cue data returned by get_cue for a Light Cue. */
export interface LightCueData extends CueSummary {
  notes: string;
  targets: ParamTarget[];
  fade: FadeSpec;
}

// ---------------------------------------------------------------------------
// Timecode
// ---------------------------------------------------------------------------

export type TcRate = "24" | "25" | "29.97" | "29.97df" | "30";

export type TcSource = "mtc" | "ltc";

export interface TcPosition {
  h: number;
  m: number;
  s: number;
  f: number;
  rate: TcRate;
}

export interface TcTrigger {
  /** SMPTE string HH:MM:SS:FF or HH:MM:SS;FF */
  position: string;
  /** true = position was entered as Real Time (ms) */
  real_time: boolean;
  rate: TcRate;
}

export type TcOnStop = "continue" | "pause" | "stop";

export interface CueListTcConfig {
  enabled: boolean;
  rate: TcRate;
  freewheel_ms: number;
  on_stop: TcOnStop;
}

export type TcOutputType = "mtc" | "ltc";

export interface TimecodeCueData extends CueSummary {
  tc_type: TcOutputType;
  midi_port: string | null;
  output_patch_id: string | null;
  rate: TcRate;
  /** SMPTE string */
  start_frame: TcPosition;
  end_frame: TcPosition | null;
}

export interface TcMachineConfig {
  enabled: boolean;
  receiver_config: {
    source: TcSource;
    midi_port: string | null;
    ltc_device_id: string | null;
  };
}

// ---------------------------------------------------------------------------
// Preferences
// ---------------------------------------------------------------------------

export type AudioBackend = "wasapi_shared" | "wasapi_exclusive" | "asio";

/** Hardware-specific settings — stored in %APPDATA%\Cued\audio.json, not in the workspace. */
export interface MachineAudioConfig {
  backend: AudioBackend;
  device_id: string | null;
  /** Friendly name of the selected output device, captured at selection time. */
  device_name: string | null;
  /** Selected audio input device for Mic Cues. null = system default input. */
  input_device_id: string | null;
  /** Samples. Only applied for WASAPI Exclusive. */
  buffer_size: number;
  /** ASIO output pair index (0 = Out 1-2, 1 = Out 3-4, …). */
  asio_out_pair: number;
}

export const DEFAULT_MACHINE_AUDIO_CONFIG: MachineAudioConfig = {
  backend: "wasapi_shared",
  device_id: null,
  device_name: null,
  input_device_id: null,
  buffer_size: 256,
  asio_out_pair: 0,
};

/** Show-specific audio defaults — travel with the .cued workspace file. */
export interface AudioPreferences {
  default_volume_db: number;
  default_fade_out_ms: number;
  default_fade_curve: FadeCurve;
}

export type CueRowHeight = "compact" | "normal" | "tall";

export interface GeneralPreferences {
  double_go_protection_ms: number;
  confirm_before_delete: boolean;
  auto_scroll_to_playhead: boolean;
  cue_row_height: CueRowHeight;
  /** When true, reordering cues rewrites all numbers to position; when false
   * (default), numbers are stable and resequencing is an explicit action. */
  auto_renumber_on_reorder: boolean;
  /** Holding the GO key fires one GO, not one per key repeat (QLab: "Require a key up before re-arming GO"). */
  go_requires_key_up: boolean;
  /** Cue number started when the workspace opens; null/empty = none. */
  start_cue_on_open: string | null;
  /** Cue number started just before the workspace closes; null/empty = none. */
  start_cue_on_close: string | null;
  /** Number new cues automatically (QLab: "Auto-number new cues"). */
  auto_number_new_cues: boolean;
  /** Step from the highest cue number for a new cue. */
  auto_number_increment: number;
  /** Clicking a cue moves the Playhead to it (QLab: "Lock playhead to selection"); on by default. */
  lock_playhead_to_selection: boolean;
}

export const DEFAULT_GENERAL_PREFS: GeneralPreferences = {
  double_go_protection_ms: 500,
  confirm_before_delete: false,
  auto_scroll_to_playhead: true,
  cue_row_height: "normal",
  auto_renumber_on_reorder: false,
  go_requires_key_up: true,
  start_cue_on_open: null,
  start_cue_on_close: null,
  auto_number_new_cues: true,
  auto_number_increment: 1,
  lock_playhead_to_selection: true,
};

export type TimerPosition = "center" | "top_left" | "top_right" | "bottom_left" | "bottom_right";

/** How a cue's colour tag is rendered in the Cue List. */
export type CueColorStyle = "stripe" | "full_row";

export interface DisplayPreferences {
  /** Monitor index for the unified output surface. null = floating window. */
  output_screen: number | null;
  /** When true, a countdown timer is shown on the output window. */
  show_output_timer: boolean;
  /** When true the timer counts down (remaining); when false it counts up (elapsed). */
  timer_count_down: boolean;
  /** Font family for the OSD timer (e.g. "Arial"). */
  timer_font: string;
  /** Font size in mpv OSD points for the timer (default 120). */
  timer_font_size: number;
  /** Position of the timer on the output window. */
  timer_position: TimerPosition;
  /** When true, milliseconds are shown (e.g. 00:00.000). */
  timer_show_ms: boolean;
  /** Margin in pixels from the edge for corner positions. */
  timer_margin: number;
  /** When true (and show_output_timer is true), show timer as floating Win32 window instead of OSD overlay. */
  timer_floating: boolean;
  /** UI colour theme: "dark" (Modern), "graphite", "navy", "light", or "system". */
  theme: "dark" | "graphite" | "navy" | "light" | "system";
  /** How a cue's colour tag is rendered in the Cue List. */
  cue_color_style: CueColorStyle;
  /** Projector-alignment transform of the main output. */
  output_transform?: OutputTransform;
  /** Video output that shows the on-output timer. null = the main output. */
  timer_output?: string | null;
}

/** Global projector-alignment transform (Preferences → Display). */
export interface OutputTransform {
  /** Horizontal offset as a fraction of the output width (−1..1). */
  pan_x: number;
  /** Vertical offset as a fraction of the output height (−1..1). */
  pan_y: number;
  /** Linear scale factor (1.0 = 100%). */
  scale: number;
  /** Clockwise rotation in degrees — fractional values supported (0.1° steps). */
  rotation: number;
  /**
   * Corner-pin offsets in fractions of the output size, storage order
   * TL, TR, BL, BR; positive = right/down. Applied after scale/rotation/pan.
   */
  corners: [[number, number], [number, number], [number, number], [number, number]];
  /** Edge blend widths (fraction of the output, 0–0.5): left, right, top, bottom. */
  edge_blend?: [number, number, number, number];
  /** Gamma of the blend ramp (about 2.2). */
  blend_gamma?: number;
  /** PNG mask over the output (white shows, black/transparent hides). */
  mask_path?: string | null;
}

/** Identity transform (engine defaults). */
export const DEFAULT_OUTPUT_TRANSFORM: OutputTransform = {
  pan_x: 0,
  pan_y: 0,
  scale: 1,
  rotation: 0,
  corners: [[0, 0], [0, 0], [0, 0], [0, 0]],
  edge_blend: [0, 0, 0, 0],
  blend_gamma: 2.2,
  mask_path: null,
};

/** Built-in calibration patterns; custom_image carries the file path. */
export type TestPatternKind =
  | "grid" | "smpte_bars" | "rgb_test" | "test_card"
  | "white" | "gray" | "black" | "custom_image";

/** Serialised form matching the Rust `TestPattern` enum (tag + content). */
export interface TestPattern {
  kind: TestPatternKind;
  /** Only for custom_image. */
  path?: string;
}

export const DEFAULT_DISPLAY_PREFS: Pick<DisplayPreferences, "theme" | "cue_color_style"> = {
  theme: "system",
  cue_color_style: "stripe",
};

export interface AppPreferences {
  audio: AudioPreferences;
  general: GeneralPreferences;
  network: Record<string, never>;
  display: DisplayPreferences;
}

// ---------------------------------------------------------------------------
// Events emitted by the backend
export interface CueListsChangedEvent {
  cue_lists: CueListSummary[];
  active_cue_list_id: string;
}

export interface CueStateChangedEvent {
  cue_id: CueId;
  old_state: CueState;
  new_state: CueState;
}

export interface PlayheadMovedEvent {
  cue_id: CueId | null;
}

export interface WorkspaceModifiedEvent {
  /* empty */
}

export interface DeviceChangedEvent {
  devices: DeviceInfo[];
}

/** Key pressed while the output window has focus, forwarded by the backend. */
export interface OutputKeyEvent {
  key: string;
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
}

export interface CueTimeUpdateEvent {
  cue_id: CueId;
  elapsed_ms: number;
  action_elapsed_ms: number;
  remaining_ms: number;
}

/** One video output (a window on a screen). The main output comes first. */
export interface VideoOutputInfo {
  /** The main output's id is the nil UUID. */
  id: string;
  name: string;
  is_main: boolean;
  /** Monitor index (0 = primary); null = a floating window. */
  screen: number | null;
  transform: OutputTransform;
}

/** Id of the main output. */
export const MAIN_OUTPUT_ID = "00000000-0000-0000-0000-000000000000";

/** A cue's wall-clock trigger (QLab "Wall Clock"). */
/** A crossfade's transition (see `output_engine/types.rs` Transition). */
export type Transition =
  | "dissolve" | "wipe_right" | "wipe_left" | "wipe_up" | "wipe_down" | "iris" | "barn_doors";

/** A Cue List's tempo grid (see `show/tempo.rs`). */
export interface TempoGrid {
  bpm: number;
  beats_per_bar: number;
  /** Beat 1 is when this cue's action starts. */
  anchor_cue: string | null;
}
export type Quantize = "beat" | "bar";
export interface BeatSettings {
  quantize: Quantize | null;
  tempo: TempoGrid | null;
  /** The anchor cue is playing, so the grid runs. */
  running: boolean;
}

/** Start a cue when an input gets loud (see `show/level_trigger.rs`). */
export interface LevelTrigger {
  input_patch_id: string;
  /** Channel within the patch (0-based); null = any of them. */
  channel: number | null;
  /** Fires at or above this peak level, dBFS. */
  threshold_db: number;
  /** Quiet time (6 dB under the threshold) before it can fire again. */
  rearm_ms: number;
}

export interface WallClockTrigger {
  /** Seconds after local midnight (0–86399). */
  seconds: number;
  /** Days it fires: bit 0 = Monday … bit 6 = Sunday. */
  days: number;
}

/** Main/Backup role of this computer. */
export type SyncRole = "off" | "main" | "backup" | "editor";

/** Machine-level Main/Backup settings. */
export interface SyncConfig {
  role: SyncRole;
  port: number;
  main_host: string;
  passcode: string;
}

/** Someone else editing the show, and the cue they have selected (`collab-presence`). */
export interface CollabPeer {
  name: string;
  cue: string | null;
}

/** Main/Backup sync status (pushed as `sync-status`). */
export type SyncStatus =
  | { state: "off" }
  | { state: "serving"; backups: number; editors: string[] }
  | { state: "connecting"; main: string }
  | { state: "following"; main: string; files_pending: number }
  | { state: "main_lost"; main: string }
  | { state: "in_control" }
  | { state: "editing"; main: string; files_pending: number; others: string[] }
  | { state: "editor_offline"; main: string }
  | { state: "error"; message: string };

/** A release file for this computer (commands/update_cmds.rs). */
export interface UpdateAsset {
  name: string;
  url: string;
  size: number;
  kind: "appimage" | "deb" | "rpm" | "nsis" | "msi" | "dmg";
  /** From the release's SHA256SUMS.txt; without it Cued won't install the file. */
  sha256: string | null;
}

/** GitHub's latest published Cued release, compared with this version. */
export interface LatestRelease {
  version: string;
  current: string;
  newer: boolean;
  notes: string | null;
  page_url: string;
  asset: UpdateAsset | null;
}

/** A kind of show-control traffic Override Controls can switch off. */
export type OverrideChannel =
  | "midi_in" | "osc_in" | "timecode_in"
  | "midi_out" | "network_out" | "light_out" | "timecode_out";

/** One override switch: `enabled` false = that traffic is blocked. */
export interface OverrideState {
  channel: OverrideChannel;
  enabled: boolean;
}

/** One entry of a native menu (commands/menu_cmds.rs). */
export type NativeMenuEntry =
  | { kind: "item"; id: string; label: string; enabled?: boolean; accelerator?: string }
  | { kind: "check"; id: string; label: string; checked: boolean; enabled?: boolean }
  | { kind: "separator" }
  | { kind: "submenu"; label: string; items: NativeMenuEntry[] }
  | { kind: "predefined"; name: "about" | "services" | "hide" | "hide_others" | "show_all" | "minimize" | "maximize" | "fullscreen" | "close_window" | "bring_all_to_front" | "undo" | "redo" | "cut" | "copy" | "paste" | "select_all" };

/** A top-level menu. On macOS the first is the application menu. */
export interface NativeTopMenu {
  label: string;
  items: NativeMenuEntry[];
}
