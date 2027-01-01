// Typed wrappers around Tauri invoke() calls.
// All backend communication goes through this file.

import { invoke } from "@tauri-apps/api/core";
import type {
  AppPreferences,
  AudioCueData,
  AudioPreferences,
  CameraDeviceInfo,
  CollectReport,
  CueValidation,
  MachineAudioConfig,
  CueId,
  CueListMode,
  CueListSummary,
  CueSummary,
  CueType,
  DeviceInfo,
  DisplayPreferences,
  DmxUniverseSnapshot,
  FixtureConflict,
  FixtureGroup,
  FixtureType,
  GeneralPreferences,
  CueListTcConfig,
  GroupMode,
  HealthAlert,
  ImportReport,
  InputPatch,
  LogLine,
  ShowLogRow,
  MidiTrigger,
  MidiTriggerConfig,
  MidiMessage,
  OscPatch,
  TcMachineConfig,
  TcPosition,
  TcTrigger,
  OscReceiveConfig,
  OutputPatch,
  OutputTransform,
  ParamTarget,
  PatchedFixture,
  RecoveryInfo,
  RelinkResult,
  ScreenInfo,
  VideoOutputInfo,
  TestPattern,
  UniverseOutput,
  VideoCueData,
  WaveformData,
  WorkspaceInfo,
  WallClockTrigger,
  LevelTrigger,
  BeatSettings,
  Quantize,
  TempoGrid,
  SyncConfig,
  SyncStatus,
  LatestRelease,
  OverrideChannel,
  NativeTopMenu,
  OverrideState,
} from "./types";

// ---------------------------------------------------------------------------
// Transport
// ---------------------------------------------------------------------------

export const go = () => invoke<void>("go");
export const goCue = (cueId: CueId) => invoke<void>("go_cue", { cueId });
/** Mirror the window's selection to the backend, for OSC reads of `selected`. */
export const setOscSelection = (cueIds: CueId[]) => invoke<void>("set_osc_selection", { cueIds });
/** Start one cue without moving the Playhead (QLab `/cue/{n}/start`). */
export const startCue = (cueId: CueId) => invoke<void>("start_cue", { cueId });
export const setMasterVolume = (db: number) => invoke<void>("set_master_volume", { db });
export const stopAll = () => invoke<void>("stop_all");
export const hardStopAll = () => invoke<void>("hard_stop_all");
export const stopCue = (cueId: CueId) => invoke<void>("stop_cue", { cueId });
export const hardStopCue = (cueId: CueId) => invoke<void>("hard_stop_cue", { cueId });
export const pauseCue = (cueId: CueId) => invoke<void>("pause_cue", { cueId });
export const seekCue = (cueId: CueId, positionMs: number) =>
  invoke<void>("seek_cue", { cueId, positionMs });
export const resumeCue = (cueId: CueId) =>
  invoke<void>("resume_cue", { cueId });

// ---------------------------------------------------------------------------
// Cue management
// ---------------------------------------------------------------------------

export const getAllCues = () => invoke<CueSummary[]>("get_all_cues");
export const getCue = (cueId: CueId) =>
  invoke<AudioCueData | VideoCueData>("get_cue", { cueId });
export const addCue = (cueType: CueType, position = -1) =>
  invoke<CueId>("add_cue", { cueType, position });
export const removeCue = (cueId: CueId) =>
  invoke<void>("remove_cue", { cueId });
export const removeCues = (ids: CueId[]) =>
  invoke<void>("remove_cues", { ids });
export const moveCue = (cueId: CueId, newPosition: number) =>
  invoke<void>("move_cue", { cueId, newPosition });
export const moveCues = (ids: CueId[], beforeId: CueId | null) =>
  invoke<void>("move_cues", { ids, beforeId });
export const renumberCues = () =>
  invoke<void>("renumber_cues");
/** Resequence only `ids`, in list order, from `start` stepping by `increment`. */
export const renumberSelectedCues = (ids: CueId[], start: number, increment: number) =>
  invoke<void>("renumber_selected_cues", { ids, start, increment });
/** Clear the numbers of just these cues (QLab's "Delete numbers of selected cues"). */
export const clearSelectedCueNumbers = (ids: CueId[]) =>
  invoke<void>("clear_selected_cue_numbers", { ids });
/** The cue General preferences start when the workspace opens / before it closes. */
export const workspaceHookCue = (open: boolean) =>
  invoke<CueId | null>("workspace_hook_cue", { open });
export const clearCueNumbers = () =>
  invoke<void>("clear_cue_numbers");

// Live level edits — engine only, no workspace write and no undo entry. Used
// while a slider or a matrix cell is being dragged; the value is persisted
// once on release with the ordinary updateCue.
export const setLiveLevel = (cueId: CueId, volumeDb: number, pan: number) =>
  invoke<void>("set_live_level", { cueId, volumeDb, pan });
/** Live only (QLab `rate/live`): a playing Audio cue's rate, not saved. */
export const setLiveRate = (cueId: CueId, rate: number) => invoke<void>("set_live_rate", { cueId, rate });
/** Live only (QLab `opacity/live`): a playing visual cue's opacity, not saved. */
export const setLiveOpacity = (cueId: CueId, opacity: number) =>
  invoke<void>("set_live_opacity", { cueId, opacity });
/** Live only (QLab `scale/live`): a playing visual cue's scale, not saved. */
export const setLiveScale = (cueId: CueId, scale: number) => invoke<void>("set_live_scale", { cueId, scale });
/** QLab `translation` in pixels: `live` moves the playing picture; otherwise
 *  returns the [pan_x, pan_y] to save on the cue (null for non-visual cues). */
export const cueTranslation = (cueId: CueId, x: number | null, y: number | null, live: boolean) =>
  invoke<[number, number] | null>("cue_translation", { cueId, x, y, live });
/** Live only (QLab `sliderLevel/{n}/live`): a playing cue's output trim. */
export const setLiveOutputTrim = (cueId: CueId, output: number, gainDb: number) =>
  invoke<void>("set_live_output_trim", { cueId, output, gainDb });
export const setLiveCrosspoint = (cueId: CueId, input: number, output: number, gainDb: number) =>
  invoke<void>("set_live_crosspoint", { cueId, input, output, gainDb });

export const groupCues = (ids: CueId[]) =>
  invoke<CueId>("group_cues", { ids });
export const ungroup = (groupId: CueId) =>
  invoke<void>("ungroup", { groupId });
export const setGroupMode = (groupId: CueId, mode: GroupMode) =>
  invoke<void>("set_group_mode", { groupId, mode });
export const setPlaylistLoop = (groupId: CueId, loopOn: boolean) =>
  invoke<void>("set_playlist_loop", { groupId, loopOn });
export const addCueToGroup = (cueId: CueId, groupId: CueId, position = -1) =>
  invoke<void>("add_cue_to_group", { cueId, groupId, position });
export const removeCueFromGroup = (groupId: CueId, cueId: CueId) =>
  invoke<void>("remove_cue_from_group", { groupId, cueId });
export const moveToTopLevel = (cueId: CueId, beforeId: CueId | null) =>
  invoke<void>("move_to_top_level", { cueId, beforeId });
export const duplicateCue = (cueId: CueId) =>
  invoke<CueId>("duplicate_cue", { cueId });
export const duplicateCues = (ids: CueId[]) =>
  invoke<CueId[]>("duplicate_cues", { ids });

// ---------------------------------------------------------------------------
// Undo / Redo / Copy / Paste
// ---------------------------------------------------------------------------

export const undo = () => invoke<void>("undo");
export const redo = () => invoke<void>("redo");
export const canUndo = () => invoke<boolean>("can_undo");
export const canRedo = () => invoke<boolean>("can_redo");
export const copyCue = (cueId: CueId) => invoke<void>("copy_cue", { cueId });
export const pasteCue = (afterCueId?: CueId | null) =>
  invoke<CueId>("paste_cue", { afterCueId: afterCueId ?? null });
/** Properties merged into a cue. Deliberately loose: the backend merges this
 *  JSON into the cue's serialised form and rebuilds it, so every cue type's
 *  fields are valid here — typing it as one concrete cue was always a fiction. */
export type CueProperties = Record<string, unknown>;

/** Armed Script cues in every list — checked after opening a workspace. */
export const listArmedScriptCues = () =>
  invoke<{ id: string; number: string | null; name: string; command: string; args: string[] }[]>(
    "list_armed_script_cues",
  );
/** Disarm every Script cue (the operator did not trust the workspace). */
export const disarmScriptCues = () => invoke<number>("disarm_script_cues");

/** Lift the backend Script cue lock set when a workspace is opened. */
export const allowScriptCues = () => invoke<void>("allow_script_cues");

export const updateCue = (cueId: CueId, properties: CueProperties) =>
  invoke<void>("update_cue", { cueId, properties });

/** One cue's share of a batch edit. */
export interface CueEdit {
  cue_id: CueId;
  properties: CueProperties;
}

/** Edit many cues in one undo step; keys a cue does not have are skipped.
 *  Resolves to the number of cues that changed. */
export const updateCues = (edits: CueEdit[]) =>
  invoke<number>("update_cues", { edits });

/** Create a cue (Fade, Stop, Devamp, Start…) aimed at `targetIds`, inserted
 *  after the last target. Resolves to the new cue's id. */
export const addTargetingCue = (cueType: CueType, targetIds: CueId[], properties: CueProperties = {}) =>
  invoke<CueId>("add_targeting_cue", { cueType, targetIds, properties });
export const setAudioFile = (cueId: CueId, filePath: string) =>
  invoke<void>("set_audio_file", { cueId, filePath });
export const setVideoFile = (cueId: CueId, filePath: string) =>
  invoke<void>("set_video_file", { cueId, filePath });
export const getWaveformPeaks = (cueId: CueId, bins: number) =>
  invoke<WaveformData>("get_waveform_peaks", { cueId, bins });
export const getNormalizeDb = (cueId: CueId) =>
  invoke<number>("get_normalize_db", { cueId });
export const getMediaThumbnail = (path: string, seekInto: boolean) =>
  invoke<string>("get_media_thumbnail", { path, seekInto });
export const getVideoFilmstrip = (path: string, tiles: number, tileWidth: number) =>
  invoke<string[]>("get_video_filmstrip", { path, tiles, tileWidth });
export const getVideoFilmstripRange = (
  path: string, startS: number, endS: number, tiles: number, tileWidth: number,
) =>
  invoke<string[]>("get_video_filmstrip_range", { path, startS, endS, tiles, tileWidth });
export const listVideoScreens = () => invoke<ScreenInfo[]>("list_video_screens");
export const listCameraDevices = () =>
  invoke<CameraDeviceInfo[]>("list_camera_devices");
export const identifyOutputScreen = (screenIndex: number | null, outputId?: string | null) =>
  invoke<void>("identify_output_screen", { screenIndex, outputId: outputId ?? null });
export const getOutputTransform = (outputId?: string | null) =>
  invoke<OutputTransform>("get_output_transform", { outputId: outputId ?? null });
export const setOutputTransform = (transform: OutputTransform, outputId?: string | null) =>
  invoke<void>("set_output_transform", { transform, outputId: outputId ?? null });
export const showTestPattern = (pattern: TestPattern, outputId?: string | null) =>
  invoke<void>("show_test_pattern", { pattern, outputId: outputId ?? null });
export const clearTestPattern = (outputId?: string | null) =>
  invoke<void>("clear_test_pattern", { outputId: outputId ?? null });

// ---------------------------------------------------------------------------
// Video outputs
// ---------------------------------------------------------------------------

export const listVideoOutputs = () => invoke<VideoOutputInfo[]>("list_video_outputs");
export const addVideoOutput = (name: string) =>
  invoke<VideoOutputInfo>("add_video_output", { name });
export const renameVideoOutput = (outputId: string, name: string) =>
  invoke<void>("rename_video_output", { outputId, name });
/** Put an output on a monitor (null = floating window). Omit the id for the main output. */
export const setVideoOutputScreen = (outputId: string | null, screen: number | null) =>
  invoke<void>("set_video_output_screen", { outputId, screen });
export const deleteVideoOutput = (outputId: string) =>
  invoke<void>("delete_video_output", { outputId });
export const listSystemFonts  = () => invoke<string[]>("list_system_fonts");
export const previewOutputTimer = (
  font: string, fontSize: number, position: string, margin: number, text: string | null,
) => invoke<void>("preview_output_timer", { font, fontSize: fontSize, position, margin, text });
export const setImageFile = (cueId: CueId, filePath: string) =>
  invoke<void>("set_image_file", { cueId, filePath });
export const setMidiFile = (cueId: CueId, filePath: string) =>
  invoke<void>("set_midi_file", { cueId, filePath });

export const previewCue = (cueId: CueId, startMs?: number, endMs?: number) =>
  invoke<string>("preview_cue", {
    cueId,
    startMs: startMs != null ? Math.round(startMs) : null,
    endMs: endMs != null ? Math.round(endMs) : null,
  });

export const stopPreview = (voiceId: string) =>
  invoke<void>("stop_preview", { voiceId });

// ---------------------------------------------------------------------------
// Playhead
// ---------------------------------------------------------------------------

export const setPlayhead = (cueId: CueId | null) =>
  invoke<void>("set_playhead", { cueId });
export const getPlayhead = () => invoke<CueId | null>("get_playhead");

// ---------------------------------------------------------------------------
// Workspace
// ---------------------------------------------------------------------------

export const newWorkspace = () => invoke<void>("new_workspace");
export const saveWorkspace = (path: string) =>
  invoke<void>("save_workspace", { path });
export const loadWorkspace = (path: string) =>
  invoke<void>("load_workspace", { path });
/** Render a PowerPoint deck's slides (with transitions and animations) via
 *  PowerPoint and append them as cues. Resolves to the number of slides. */
export const importPowerpoint = (path: string) => invoke<number>("import_powerpoint", { path, options: null });
/** Whether this OS can drive PowerPoint (Windows / macOS). */
export const powerpointSupported = () => invoke<boolean>("powerpoint_supported");

export const importQlabWorkspace = (path: string) =>
  invoke<ImportReport>("import_qlab_workspace", { path });
export const getWorkspaceInfo = () => invoke<WorkspaceInfo>("get_workspace_info");
export const collectAndSave = (targetDir: string) =>
  invoke<CollectReport>("collect_and_save_workspace", { targetDir });

/** Returns snapshot metadata if a previous session ended without a clean exit. */
export const checkRecovery = () => invoke<RecoveryInfo | null>("check_recovery");
export const restoreRecovery = () => invoke<void>("restore_recovery");
export const discardRecovery = () => invoke<void>("discard_recovery");

// ---------------------------------------------------------------------------
// Preflight (Check Workspace) + relink
// ---------------------------------------------------------------------------

/** Validate the whole workspace; returns one entry per cue that has problems. */
export const checkWorkspace = () => invoke<CueValidation[]>("check_workspace");
/** Re-point a cue's missing media file (and any sibling missing files in the same folder). */
export const relinkMedia = (cueId: CueId, newPath: string) =>
  invoke<RelinkResult>("relink_media", { cueId, newPath });

// ---------------------------------------------------------------------------
// Logs
// ---------------------------------------------------------------------------

export const getRecentLogs = (limit?: number) =>
  invoke<LogLine[]>("get_recent_logs", { limit });
export const clearLogs = () => invoke<void>("clear_logs");
/** The show log of this window's workspace. */
export const getShowLog = () => invoke<ShowLogRow[]>("get_show_log");
export const clearShowLog = () => invoke<void>("clear_show_log");
export const saveShowLog = (path: string) => invoke<void>("save_show_log", { path });
export const openLogsFolder = () => invoke<void>("open_logs_folder");
/** Show a file selected in Finder / File Explorer / the file manager (its folder if it is gone). */
export const revealInFileManager = (path: string) => invoke<void>("reveal_in_file_manager", { path });

// ---------------------------------------------------------------------------
// Runtime health (device/network faults)
// ---------------------------------------------------------------------------

export const getHealthAlerts = () => invoke<HealthAlert[]>("get_health_alerts");
export const restoreAudioDevice = () => invoke<void>("restore_audio_device");

// ---------------------------------------------------------------------------
// Cue Lists
// ---------------------------------------------------------------------------

export const getCueLists = () => invoke<CueListSummary[]>("get_cue_lists");
export const addCueList = (name: string) =>
  invoke<string>("add_cue_list", { name });
export const removeCueList = (id: string) =>
  invoke<void>("remove_cue_list", { id });
export const renameCueList = (id: string, name: string) =>
  invoke<void>("rename_cue_list", { id, name });
export const setActiveCueList = (id: string) =>
  invoke<void>("set_active_cue_list", { id });
export const setCueListMode = (id: string, mode: CueListMode) =>
  invoke<void>("set_cue_list_mode", { id, mode });

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Preferences
// ---------------------------------------------------------------------------

export const getPreferences = () => invoke<AppPreferences>("get_preferences");
export const getAvailableBackends = () =>
  invoke<string[]>("get_available_backends");
export const getAsioOutputPairs = () =>
  invoke<number>("get_asio_output_pairs");
export const getMachineAudioConfig = () =>
  invoke<MachineAudioConfig>("get_machine_audio_config");
export const updateMachineAudioConfig = (config: MachineAudioConfig) =>
  invoke<void>("update_machine_audio_config", { config });
export const updateAudioPreferences = (prefs: AudioPreferences) =>
  invoke<void>("update_audio_preferences", { prefs });
export const updateGeneralPreferences = (prefs: GeneralPreferences) =>
  invoke<void>("update_general_preferences", { prefs });
export const updateDisplayPreferences = (prefs: DisplayPreferences) =>
  invoke<void>("update_display_preferences", { prefs });
export async function listAudioDevices(backend?: string): Promise<DeviceInfo[]> {
  return invoke<DeviceInfo[]>("list_audio_devices", { backend: backend ?? null });
}
export const testAudioDevice = (deviceId: string, backend: string) =>
  invoke<void>("test_audio_device", { deviceId, backend });
export const getOutputScreen = () =>
  invoke<number | null>("get_output_screen");
export const setOutputScreen = (screen: number | null) =>
  invoke<void>("set_output_screen", { screen });
export const toggleOutputWindow = () => invoke<void>("toggle_output_window");
export const getOutputWindowVisible = () => invoke<boolean>("get_output_window_visible");
export const openPreferencesWindow = () => invoke<void>("open_preferences_window");

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

/** Devices an Output Patch may target. Pass the backend currently selected in
 *  Preferences to see its device universe before it has been applied. */
export const listOutputDevices = (backend?: string) =>
  invoke<DeviceInfo[]>("list_output_devices", { backend: backend ?? null });

/** Workspace Output Patch table + default patch id. */
export interface OutputPatchTable {
  patches: OutputPatch[];
  default_patch_id: string | null;
  /** Mixer state (not saved with the show): ids of muted / soloed patches. */
  muted?: string[];
  soloed?: string[];
}

export const getOutputPatchTable = () =>
  invoke<OutputPatchTable>("get_output_patches");
/** Flat patch list — convenience for patch-selector dropdowns. */
export const getOutputPatches = () =>
  getOutputPatchTable().then((t) => t.patches);
export const setOutputPatch = (
  patchId: string | null,
  name: string,
  deviceId: string,
  channels: number[]
) => invoke<string>("set_output_patch", { patchId, name, deviceId, channels });
export const removeOutputPatch = (patchId: string) =>
  invoke<void>("remove_output_patch", { patchId });
export const setOutputPatchGain = (patchId: string, gainDb: number) =>
  invoke<void>("set_output_patch_gain", { patchId, gainDb });
/** Mixer mute / solo (leave one undefined to keep it). */
export const setOutputPatchMix = (patchId: string, mix: { muted?: boolean; solo?: boolean }) =>
  invoke<void>("set_output_patch_mix", { patchId, muted: mix.muted ?? null, solo: mix.solo ?? null });
export const openMixerWindow = () => invoke<void>("open_mixer_window");
export const setDefaultOutputPatch = (patchId: string | null) =>
  invoke<void>("set_default_output_patch", { patchId });
export const refreshDevices = () => invoke<void>("refresh_devices");

// ---------------------------------------------------------------------------
// Timecode
// ---------------------------------------------------------------------------

export const listTcMidiInputPorts = () => invoke<string[]>("list_tc_midi_input_ports");
export const getTcConfig = () => invoke<TcMachineConfig>("get_tc_config");
export const setTcConfig = (config: TcMachineConfig) => invoke<void>("set_tc_config", { config });
export const getTcPosition = () => invoke<TcPosition | null>("get_tc_position");
export const getCueTcTrigger = (cueId: string) => invoke<TcTrigger | null>("get_cue_tc_trigger", { cueId });
export const setCueTcTrigger = (
  cueId: string,
  positionStr: string | null,
  rateStr: string | null,
  realTime: boolean,
) => invoke<void>("set_cue_tc_trigger", { cueId, positionStr, rateStr, realTime });
export const getCuelistTcConfig = () => invoke<CueListTcConfig | null>("get_cuelist_tc_config");
export const setCuelistTcConfig = (config: CueListTcConfig) =>
  invoke<void>("set_cuelist_tc_config", { config });

// ---------------------------------------------------------------------------
// Audio inputs + Input Patches (Mic Cues)
// ---------------------------------------------------------------------------

export const listInputDevices = () => invoke<DeviceInfo[]>("list_input_devices");
export const getCueLevelTrigger = (cueId: CueId) =>
  invoke<LevelTrigger | null>("get_cue_level_trigger", { cueId });
export const setCueLevelTrigger = (cueId: CueId, trigger: LevelTrigger | null) =>
  invoke<void>("set_cue_level_trigger", { cueId, trigger });
export const levelTriggerInputUnavailable = (inputPatchId: string) =>
  invoke<boolean>("level_trigger_input_unavailable", { inputPatchId });
export const getCueBeatSettings = (cueId: CueId) =>
  invoke<BeatSettings | null>("get_cue_beat_settings", { cueId });
export const setCueQuantize = (cueId: CueId, quantize: Quantize | null) =>
  invoke<void>("set_cue_quantize", { cueId, quantize });
export const setCueListTempo = (tempo: TempoGrid | null) =>
  invoke<void>("set_cue_list_tempo", { tempo });
export const listInputPatches = () => invoke<InputPatch[]>("list_input_patches");
export const addInputPatch = (name: string, deviceId: string, channels: number[]) =>
  invoke<InputPatch>("add_input_patch", { name, deviceId, channels });
export const updateInputPatch = (patch: InputPatch) =>
  invoke<void>("update_input_patch", { patch });
export const removeInputPatch = (patchId: string) =>
  invoke<void>("remove_input_patch", { patchId });

// ---------------------------------------------------------------------------
// OSC Patches
// ---------------------------------------------------------------------------

export const listOscPatches = () => invoke<OscPatch[]>("list_osc_patches");
export const addOscPatch = (name: string, ip: string, port: number) =>
  invoke<OscPatch>("add_osc_patch", { name, ip, port });
export const updateOscPatch = (patch: OscPatch) =>
  invoke<void>("update_osc_patch", { patch });
export const removeOscPatch = (patchId: string) =>
  invoke<void>("remove_osc_patch", { patchId });

// ---------------------------------------------------------------------------
// OSC Receive Config
// ---------------------------------------------------------------------------

export const getOscConfig = () => invoke<OscReceiveConfig>("get_osc_config");
/** Whether OSC input has its port. Updates: `osc-port-status`. */
export interface OscPortStatus { enabled: boolean; port: number; listening: boolean; error: string | null }
export const getOscPortStatus = () => invoke<OscPortStatus>("get_osc_port_status");
/** Try the OSC port again now. */
export const retryOscPort = () => invoke<void>("retry_osc_port");
export const setOscConfig = (config: OscReceiveConfig) =>
  invoke<void>("set_osc_config", { config });
export const sendOscTest = (patchId: string, message: import("./types").OscMessage) =>
  invoke<string>("send_osc_test", { patchId, message });

// ---------------------------------------------------------------------------
// Network interface selection
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// External links (http/https only; opened by the system browser)
// ---------------------------------------------------------------------------

export const openExternalUrl = (url: string) => invoke<void>("open_external_url", { url });

// ── Record Cue Sequence ──
export const startSequenceRecording = () => invoke<void>("start_sequence_recording");
/** keep=true adds the replay Group and returns its id; false cancels. */
export const stopSequenceRecording = (keep: boolean) =>
  invoke<CueId | null>("stop_sequence_recording", { keep });

// ── Native menu bar ──
export const menuInstall = (menus: NativeTopMenu[]) => invoke<void>("menu_install", { menus });
export const menuUpdate = (changes: { id: string; checked?: boolean; enabled?: boolean; label?: string }[]) =>
  invoke<void>("menu_update", { changes });

// ── Override Controls ──
export const getOverrides = () => invoke<OverrideState[]>("get_overrides");
export const setOverride = (channel: OverrideChannel, enabled: boolean) =>
  invoke<void>("set_override", { channel, enabled });

// ── Updates from GitHub releases (builds without the signed updater) ──
export const checkLatestRelease = () => invoke<LatestRelease>("check_latest_release");
/** Downloads to the Downloads folder and checks the SHA-256; returns the path. */
export const downloadUpdate = (url: string, name: string, sha256: string) =>
  invoke<string>("download_update", { url, name, sha256 });
export const installUpdate = (path: string) =>
  invoke<"restarting" | "opened">("install_update", { path });

export const listNetworkInterfaces = () =>
  invoke<import("./types").NetworkInterfaceInfo[]>("list_network_interfaces");
export const getNetworkConfig = () =>
  invoke<import("./types").NetworkInterfaceConfig>("get_network_config");
export const setNetworkConfig = (config: import("./types").NetworkInterfaceConfig) =>
  invoke<void>("set_network_config", { config });

// ---------------------------------------------------------------------------
// MIDI
// ---------------------------------------------------------------------------

export const listMidiOutputPorts = () => invoke<string[]>("list_midi_output_ports");
export const sendMidiTest = (
  portName: string,
  messageType: string,
  channel: number,
  data1: number,
  data2: number,
) => invoke<void>("send_midi_test", { portName, messageType, channel, data1, data2 });

/** Send any MIDI message (incl. MSC / SysEx) — Inspector "Test" button. */
export const sendMidiMessageTest = (message: MidiMessage) =>
  invoke<void>("send_midi_message_test", { message });

// Per-cue hotkey triggers
export const getCueHotkey = (cueId: CueId) => invoke<string | null>("get_cue_hotkey", { cueId });
export const setCueHotkey = (cueId: CueId, key: string | null) =>
  invoke<void>("set_cue_hotkey", { cueId, key });

/** Wall-clock trigger: seconds after local midnight; days bit 0 = Mon … bit 6 = Sun. */
export const getCueWallclockTrigger = (cueId: CueId) =>
  invoke<WallClockTrigger | null>("get_cue_wallclock_trigger", { cueId });
export const setCueWallclockTrigger = (cueId: CueId, trigger: WallClockTrigger | null) =>
  invoke<void>("set_cue_wallclock_trigger", { cueId, trigger });
export const listHotkeyTriggers = () =>
  invoke<{ cue_id: string; key: string }[]>("list_hotkey_triggers");

// Per-cue MIDI triggers
export const listMidiInputPorts = () => invoke<string[]>("list_midi_input_ports");
export const getMidiTriggerConfig = () =>
  invoke<MidiTriggerConfig>("get_midi_trigger_config");
export const setMidiTriggerConfig = (config: MidiTriggerConfig) =>
  invoke<void>("set_midi_trigger_config", { config });
export const getCueMidiTrigger = (cueId: CueId) =>
  invoke<MidiTrigger | null>("get_cue_midi_trigger", { cueId });
export const setCueMidiTrigger = (cueId: CueId, trigger: MidiTrigger | null) =>
  invoke<void>("set_cue_midi_trigger", { cueId, trigger });
export const learnMidiTrigger = () => invoke<MidiTrigger | null>("learn_midi_trigger");
export const clearMidiLearn = () => invoke<void>("clear_midi_learn");

// ---------------------------------------------------------------------------
// DMX / Lighting
// ---------------------------------------------------------------------------

export const dmxSetOutputs = (outputs: UniverseOutput[]) =>
  invoke<void>("dmx_set_outputs", { outputs });
export const dmxGetOutputs = () => invoke<UniverseOutput[]>("dmx_get_outputs");
export const dmxSetChannel = (universe: number, address: number, value: number) =>
  invoke<void>("dmx_set_channel", { universe, address, value });
export const dmxSetBlackout = (on: boolean) => invoke<void>("dmx_set_blackout", { on });
export const dmxGetBlackout = () => invoke<boolean>("dmx_get_blackout");
export const dmxGetSnapshot = () => invoke<DmxUniverseSnapshot[]>("dmx_get_snapshot");

// ---------------------------------------------------------------------------
// DMX / Fixtures
// ---------------------------------------------------------------------------

/** Fixture types (one per mode) read from an Open Fixture Library file. */
export const importFixtureFile = (path: string) => invoke<FixtureType[]>("import_fixture_file", { path });
export const listBuiltinFixtureTypes = () =>
  invoke<FixtureType[]>("list_builtin_fixture_types");
export const listFixtures = () => invoke<PatchedFixture[]>("list_fixtures");
export const addFixture = (
  label: string,
  universe: number,
  baseAddress: number,
  fixtureType: FixtureType,
) => invoke<PatchedFixture>("add_fixture", { label, universe, baseAddress, fixtureType });
export const updateFixture = (fixture: PatchedFixture) =>
  invoke<void>("update_fixture", { fixture });
export const removeFixture = (fixtureId: string) =>
  invoke<void>("remove_fixture", { fixtureId });
export const getFixtureConflicts = () =>
  invoke<FixtureConflict[]>("get_fixture_conflicts");
export const dmxTestFixture = (fixtureId: string, on: boolean) =>
  invoke<void>("dmx_test_fixture", { fixtureId, on });

// Live Dashboard
export const dmxSetFixtureParam = (fixtureId: string, paramIndex: number, value: number) =>
  invoke<void>("dmx_set_fixture_param", { fixtureId, paramIndex, value });
export const dmxClearFixtures = () => invoke<void>("dmx_clear_fixtures");
export const captureLiveTargets = () => invoke<ParamTarget[]>("capture_live_targets");

// Fixture groups
export const listFixtureGroups = () => invoke<FixtureGroup[]>("list_fixture_groups");
export const addFixtureGroup = (label: string, fixtureIds: string[]) =>
  invoke<FixtureGroup>("add_fixture_group", { label, fixtureIds });
export const updateFixtureGroup = (group: FixtureGroup) =>
  invoke<void>("update_fixture_group", { group });
export const removeFixtureGroup = (groupId: string) =>
  invoke<void>("remove_fixture_group", { groupId });

// ---------------------------------------------------------------------------
// Main / Backup redundancy
// ---------------------------------------------------------------------------

export const getSyncConfig = () => invoke<SyncConfig>("get_sync_config");
export const setSyncConfig = (config: SyncConfig) => invoke<void>("set_sync_config", { config });
export const getSyncStatus = () => invoke<SyncStatus>("get_sync_status");
export const syncTakeControl = () => invoke<void>("sync_take_control");
export const syncFollowAgain = () => invoke<void>("sync_follow_again");

// ---------------------------------------------------------------------------
// Flagged cues
// ---------------------------------------------------------------------------

export const listFlaggedCues = () => invoke<string[]>("list_flagged_cues");
export const setCuesFlagged = (cueIds: string[], flagged: boolean) =>
  invoke<void>("set_cues_flagged", { cueIds, flagged });

// ---------------------------------------------------------------------------
// Cue templates
// ---------------------------------------------------------------------------

/** Make a cue's settings the template for new cues of its type; returns the type. */
export const setCueTemplateFrom = (cueId: CueId) => invoke<string>("set_cue_template_from", { cueId });
export const clearCueTemplate = (cueType: string) => invoke<void>("clear_cue_template", { cueType });
export const listCueTemplates = () => invoke<string[]>("list_cue_templates");

/** Load to Time: start the cue, pause it and move it to `positionMs`. */
export const loadCueToTime = (cueId: CueId, positionMs: number) =>
  invoke<void>("load_cue_to_time", { cueId, positionMs: Math.round(positionMs) });

/** Phone / tablet remote settings (machine-level). */
export interface RemoteConfig { enabled: boolean; port: number; passcode: string }
export const getRemoteConfig = () => invoke<RemoteConfig>("get_remote_config");
/** Whether the phone remote is serving (and why not). Updates: `remote-status`. */
export interface RemoteStatus { enabled: boolean; port: number; serving: boolean; error: string | null }
export const getRemoteStatus = () => invoke<RemoteStatus>("get_remote_status");
export const setRemoteConfig = (config: RemoteConfig) => invoke<void>("set_remote_config", { config });
export const remoteUrls = (port: number) => invoke<string[]>("remote_urls", { port });

/** Audition output (machine-level): where Audition plays. */
export interface AuditionConfig { device_id: string | null; level_db: number }
export const getAuditionConfig = () => invoke<AuditionConfig>("get_audition_config");
export const setAuditionConfig = (config: AuditionConfig) => invoke<void>("set_audition_config", { config });
/** Play a cue's audio on the audition output only; returns the voice ID. */
export const auditionCue = (cueId: CueId, startMs?: number) =>
  invoke<string>("audition_cue", { cueId, startMs: startMs === undefined ? null : Math.round(startMs) });

/** Object audio (see engine/object_audio.rs). */
export interface AudioObject { x: number; y: number; spread: number; width: number }
export interface ObjectAudioPlan {
  patch_id: string | null;
  patch_name: string;
  speakers: [number, number][];
  channel_numbers: number[];
  source_channels: number;
}
export const objectAudioPlan = (cueId: CueId) => invoke<ObjectAudioPlan>("object_audio_plan", { cueId });
export const objectAudioMatrix = (cueId: CueId, object: AudioObject) =>
  invoke<number[][]>("object_audio_matrix", { cueId, object });
export const setOutputPatchSpeakers = (patchId: string, speakers: [number, number][]) =>
  invoke<void>("set_output_patch_speakers", { patchId, speakers });

/** Spout / Syphon sharing of video outputs. */
export interface VideoShareInfo { id: string; name: string; shared: boolean; status: string | null }
/** NDI® output through the user-installed NDI Runtime. */
export interface NdiShareInfo { enabled: boolean; runtime: string | null; download: string }
export const videoShareStatus = () =>
  invoke<{ platform: string | null; outputs: VideoShareInfo[]; ndi: NdiShareInfo }>("video_share_status");
export const setShareNdi = (on: boolean) => invoke<void>("set_share_ndi", { on });
export const setOutputShared = (outputId: string, shared: boolean) =>
  invoke<void>("set_output_shared", { outputId, shared });

/** CLAP / VST3 plug-ins on the main output (run in a separate helper process). */
export interface PluginInfo { id: string; name: string; vendor: string; version: string; features: string[]; path: string; format: string }
export interface InsertSpec { path: string; id: string; name: string; params: Record<string, number>; bypass: boolean }
export interface PluginParam { id: number; name: string; min: number; max: number; default: number; value: number }
export interface OutputInserts {
  inserts: InsertSpec[];
  params: PluginParam[][];
  errors: (string | null)[];
  running: boolean;
  started: boolean;
  late_blocks: number;
  known: PluginInfo[];
}
export const scanPlugins = () =>
  invoke<{ plugins: PluginInfo[]; problems: [string, string][]; dirs: string[] }>("scan_plugins");
/** Where a plug-in chain lives. */
export type InsertTarget = { kind: "output" } | { kind: "patch"; id: string } | { kind: "cue"; id: string };
export const getInserts = (target: InsertTarget) => invoke<OutputInserts>("get_inserts", { target });
export const setInserts = (target: InsertTarget, chain: InsertSpec[]) =>
  invoke<{ params: PluginParam[][]; errors: (string | null)[] }>("set_inserts", { target, chain });
export const setInsertParam = (target: InsertTarget, slot: number, id: number, value: number) =>
  invoke<void>("set_insert_param", { target, slot, id, value });
export const setInsertBypass = (target: InsertTarget, slot: number, on: boolean) =>
  invoke<void>("set_insert_bypass", { target, slot, on });
export const restartPlugins = () => invoke<unknown>("restart_plugins");
/** Open an insert's own editor window (shown by the plug-in helper). */
export const openInsertEditor = (target: InsertTarget, slot: number) =>
  invoke<void>("open_insert_editor", { target, slot });

/** Tell the other people editing which cue is selected here (main/editor only). */
export const collabSelect = (cueId: string | null): Promise<void> =>
  invoke("collab_select", { cueId });

/** Black out every screen but the main window's (View → Black Out Desktop
 *  Backgrounds). Returns how many screens are blacked out. */
export const setDesktopBlackout = (enabled: boolean) => invoke<number>("set_desktop_blackout", { enabled });

/** Live fade preview: give a Fade cue's playing targets its levels now.
 *  Resolves to how many voices changed. */
export const liveFadePreview = (cueId: string) => invoke<number>("live_fade_preview", { cueId });

/** Tools → Always Audition: all cue sound on the audition output. */
export interface AlwaysAudition { on: boolean; device_id: string | null }
export const getAlwaysAudition = () => invoke<AlwaysAudition>("get_always_audition");
export const setAlwaysAudition = (enabled: boolean) => invoke<AlwaysAudition>("set_always_audition", { enabled });

// ── Several workspaces open at once (each in its own window) ────────────────

/** One open workspace (Window menu). */
export interface OpenWorkspace {
  number: number;
  id: string;
  label: string;
  name: string;
  modified: boolean;
  file_path: string | null;
  front: boolean;
}
export const listOpenWorkspaces = () => invoke<OpenWorkspace[]>("list_open_workspaces");
export const focusWorkspaceWindow = (label: string) => invoke<void>("focus_workspace_window", { label });
/** File → New: an empty workspace in a new window. */
export const newWorkspaceWindow = () => invoke<number>("new_workspace_window");
/** File → Open with a show already open: open `path` in a new window. */
export const openWorkspaceInNewWindow = (path: string) => invoke<number>("open_workspace_in_new_window", { path });
/** The file this window was opened for (once), to finish opening it here. */
export const takeWindowOpenRequest = () => invoke<string | null>("take_window_open_request");
/** Quit: every workspace window closes through its own close path. */
export const closeAllWorkspaceWindows = () => invoke<void>("close_all_workspace_windows");

/** A cue's live output peak (linear, L/R) since the last read. */
export interface CueMeter { peak_l: number; peak_r: number }
/** Peaks of the given cues since the last call; cues not playing are absent. */
export const cueMeters = (cueIds: string[]) => invoke<Record<string, CueMeter>>("cue_meters", { cueIds });

/** NDI sources on the network (the backend listens ~1.5 s). */
export interface NdiSources { sources: string[]; error: string | null; download_url: string | null }
export const listNdiSources = () => invoke<NdiSources>("list_ndi_sources");
