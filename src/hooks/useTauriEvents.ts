// Hook that subscribes to backend Tauri events and updates the Zustand stores.
// Set up once at the App level.

import { useAlwaysAuditionStore } from "../stores/alwaysAuditionStore";
import { useShallow } from "zustand/react/shallow";
import { useEffect } from "react";
import { useOverrideStore } from "../stores/overrideStore";
import { useRecordStore } from "../stores/recordStore";
import type { OverrideState } from "../lib/types";
import { listenHere as listen } from "../lib/windowEvents";
import { useWorkspaceStore } from "../stores/workspaceStore";
import { useTransportStore } from "../stores/transportStore";
import { useTimingStore } from "../stores/timingStore";
import { go, stopAll, hardStopAll, setPlayhead, pauseCue, resumeCue } from "../lib/commands";
import { confirmScriptCues } from "../lib/scriptTrust";
import { useNoticeStore } from "../stores/noticeStore";
import type { CueSummary } from "../lib/types";
import type {
  CueListsChangedEvent,
  CueStateChangedEvent,
  CueTimeUpdateEvent,
  DeviceChangedEvent,
  OutputKeyEvent,
  PlayheadMovedEvent,
} from "../lib/types";

interface TauriEventsOptions {
  onLoadError?: (cueId: string, error: string) => void;
}

export function useTauriEvents({ onLoadError }: TauriEventsOptions = {}) {
  // Only the stores' actions (stable): subscribing to whole stores here would
  // re-render App — and the whole cue list — on every meter and timing update.
  const { refreshCues, refreshWorkspaceInfo, refreshValidation, refreshVideoOutputs, refreshHealth, loadDisplayPrefs, loadGeneralPrefs, setPlayheadCueId, updateCueState, setCueLists } =
    useWorkspaceStore(useShallow((s) => ({
      refreshCues: s.refreshCues, refreshWorkspaceInfo: s.refreshWorkspaceInfo, refreshValidation: s.refreshValidation,
      refreshVideoOutputs: s.refreshVideoOutputs, refreshHealth: s.refreshHealth, loadDisplayPrefs: s.loadDisplayPrefs,
      loadGeneralPrefs: s.loadGeneralPrefs, setPlayheadCueId: s.setPlayheadCueId, updateCueState: s.updateCueState,
      setCueLists: s.setCueLists,
    })));
  const { updateMasterLevels, markOscActivity, addOscLog } = useTransportStore(useShallow((s) => ({
    updateMasterLevels: s.updateMasterLevels, markOscActivity: s.markOscActivity, addOscLog: s.addOscLog,
  })));
  const { setTiming, clearTiming } = useTimingStore(useShallow((s) => ({ setTiming: s.setTiming, clearTiming: s.clearTiming })));

  // Mirror the selection to the backend so OSC `/cue/selected/...` reads work.
  useEffect(() => {
    let last = "";
    const push = (ids: string[]) => {
      const key = ids.join(",");
      if (key === last) return;
      last = key;
      import("../lib/commands").then((c) => c.setOscSelection(ids)).catch(() => {});
    };
    const pick = (s: { selectedCueIds: string[]; selectedCueId: string | null }) =>
      s.selectedCueIds.length ? s.selectedCueIds : s.selectedCueId ? [s.selectedCueId] : [];
    push(pick(useWorkspaceStore.getState()));
    return useWorkspaceStore.subscribe((s) => push(pick(s)));
  }, []);

  useEffect(() => {
    let cancelled = false;
    const unlisteners: (() => void)[] = [];
    // Re-validate the workspace after edits settle (avoids running the full
    // preflight — incl. MIDI port enumeration — on every keystroke).
    let validationTimer: ReturnType<typeof setTimeout> | undefined;
    const scheduleValidation = () => {
      if (validationTimer) clearTimeout(validationTimer);
      validationTimer = setTimeout(() => { void refreshValidation(); }, 1200);
    };

    const setup = async () => {
      // Another machine (a collaborator, or the main this backup mirrors)
      // added or changed a Script cue's command: the backend has blocked all
      // Script cues; ask the operator, exactly as when opening a file.
      // The backend explains a GO that couldn't fire (e.g. audio still loading).
      unlisteners.push(
        await listen<{ message: string }>("transport-notice", (e) => {
          useNoticeStore.getState().show(e.payload.message);
        })
      );
      unlisteners.push(
        await listen<{ source: string }>("script-trust-needed", (e) => {
          void confirmScriptCues(`${e.payload.source}:remote`, true);
        })
      );
      unlisteners.push(
        await listen<CueStateChangedEvent>("cue-state-changed", (e) => {
          updateCueState(e.payload.cue_id, e.payload.new_state);
          // Only clear timing when the cue fully stops — not on pause, so the
          // progress bar and inspector counter freeze at the paused position.
          if (e.payload.new_state === "standby" || e.payload.new_state === "completed") {
            clearTiming(e.payload.cue_id);
          }
        })
      );

      unlisteners.push(
        await listen<CueTimeUpdateEvent>("cue-time-update", (e) => {
          setTiming(e.payload.cue_id, {
            elapsed_ms: e.payload.elapsed_ms,
            action_elapsed_ms: e.payload.action_elapsed_ms,
            remaining_ms: e.payload.remaining_ms,
          });
        })
      );

      unlisteners.push(
        await listen<PlayheadMovedEvent>("playhead-moved", (e) => {
          setPlayheadCueId(e.payload.cue_id);
        })
      );

      unlisteners.push(
        await listen<CueListsChangedEvent>("cue-lists-changed", async (e) => {
          setCueLists(e.payload.cue_lists, e.payload.active_cue_list_id);
          await refreshCues();
        })
      );

      unlisteners.push(
        await listen("workspace-modified", async () => {
          await refreshCues();
          await refreshWorkspaceInfo();
          await refreshVideoOutputs();
          scheduleValidation();
        })
      );

      unlisteners.push(
        await listen("cue-list-refresh", async () => {
          await refreshCues();
        })
      );

      unlisteners.push(
        await listen("health-changed", async () => {
          await refreshHealth();
        })
      );

      unlisteners.push(
        await listen<{ peak_l: number; peak_r: number }>("master-level", (e) => {
          updateMasterLevels(e.payload.peak_l, e.payload.peak_r);
        })
      );

      unlisteners.push(
        await listen<DeviceChangedEvent>("device-changed", () => {
          // Optionally re-fetch device list; handled by device settings panel.
        })
      );

      unlisteners.push(
        await listen<{ cue_id: string; error: string }>("cue-load-error", (e) => {
          onLoadError?.(e.payload.cue_id, e.payload.error);
        })
      );

      unlisteners.push(
        await listen("preferences-applied", async () => {
          await loadDisplayPrefs();
          await loadGeneralPrefs();
        })
      );

      unlisteners.push(
        await listen<{ recording: boolean; count: number | null }>("sequence-recording", (e) => {
          useRecordStore.getState().apply(e.payload.recording, e.payload.count);
        })
      );
      unlisteners.push(
        await (async () => { void useAlwaysAuditionStore.getState().load(); return listen<{ on: boolean }>("always-audition-changed", (e) => {
          useAlwaysAuditionStore.getState().apply(e.payload.on);
        }); })()
      );

      unlisteners.push(
        await listen<OverrideState[]>("overrides-changed", (e) => {
          useOverrideStore.getState().apply(e.payload);
        })
      );

      // Preferences live in the workspace: another show opened (or a new one
      // started) brings its own — GO protection, row height, display, etc.
      unlisteners.push(
        await listen("workspace-replaced", async () => {
          await loadDisplayPrefs();
          await loadGeneralPrefs();
        })
      );

      unlisteners.push(
        await listen<OutputKeyEvent>("output-keydown", (e) => {
          // Keys pressed while the output window has focus — replay them into
          // the regular window-level shortcut handler.
          window.dispatchEvent(
            new KeyboardEvent("keydown", {
              key: e.payload.key,
              ctrlKey: e.payload.ctrl,
              altKey: e.payload.alt,
              shiftKey: e.payload.shift,
              metaKey: e.payload.meta,
            })
          );
        })
      );

      unlisteners.push(
        await listen("osc-activity", () => {
          markOscActivity();
        })
      );

      unlisteners.push(
        await listen<{ addr: string; args: string[]; matched: boolean; out?: boolean; target?: string }>("osc-debug", (e) => {
          const now = new Date();
          const ts = now.toTimeString().slice(0, 8) + "." + String(now.getMilliseconds()).padStart(3, "0");
          addOscLog({ ts, addr: e.payload.addr, args: e.payload.args, matched: e.payload.matched, out: e.payload.out, target: e.payload.target });
        })
      );

      unlisteners.push(
        await listen<{ command: string; cue_number?: string; seek_mode?: string; value?: number | boolean; field?: string; properties?: Record<string, unknown>; x?: number | null; y?: number | null; live?: boolean; output?: number }>("osc-command", async (e) => {
          const { command, cue_number, seek_mode } = e.payload;
          const value = typeof e.payload.value === "number" ? e.payload.value : undefined;
          try {
            switch (command) {
              // QLab `/cue/{n}/sliderLevel/live 0 {dB}`: the playing cue only.
              case "cue_live_level": {
                if (value == null) break;
                const cmds = await import("../lib/commands");
                for (const t of oscCueTargets(cue_number)) {
                  const data = (await cmds.getCue(t.id)) as unknown as { pan?: number };
                  await cmds.setLiveLevel(t.id, value, data.pan ?? 0);
                }
                break;
              }
              // QLab output faders `/cue/{n}/sliderLevel {out} {dB}` (out ≥ 1).
              // QLab `/cue/{n}/fileTarget {path}`: assign a media file.
              // `/cued/patch/{name}/mute|solo|level`: the Mixer by OSC.
              case "patch_mix": {
                const p = e.payload as { patch?: string; field?: string; value?: unknown };
                if (!p.patch || !p.field) break;
                const cmds = await import("../lib/commands");
                const table = await cmds.getOutputPatchTable();
                const key = p.patch.toLowerCase();
                const patch =
                  table.patches.find((x) => x.id === p.patch) ??
                  table.patches.find((x) => x.name.toLowerCase() === key);
                if (!patch) break;
                if (p.field === "level" && typeof p.value === "number") {
                  await cmds.setOutputPatchGain(patch.id, p.value);
                } else if (p.field === "mute" || p.field === "solo") {
                  const list = (p.field === "mute" ? table.muted : table.soloed) ?? [];
                  const on = typeof p.value === "boolean" ? p.value : !list.includes(patch.id);
                  await cmds.setOutputPatchMix(
                    patch.id,
                    p.field === "mute" ? { muted: on } : { solo: on },
                  );
                }
                break;
              }
              case "cue_file_target": {
                const path = (e.payload as { path?: string }).path;
                if (!path) break;
                const cmds = await import("../lib/commands");
                for (const t of oscCueTargets(cue_number)) {
                  const set =
                    t.cue_type === "audio" ? cmds.setAudioFile
                    : t.cue_type === "video" ? cmds.setVideoFile
                    : t.cue_type === "image" ? cmds.setImageFile
                    : t.cue_type === "midi_file" ? cmds.setMidiFile
                    : null;
                  if (set) await set(t.id, path).catch(console.error);
                }
                await useWorkspaceStore.getState().refreshCues();
                break;
              }
              case "cue_output_trim": {
                const out = e.payload.output;
                if (out == null || value == null) break;
                const cmds = await import("../lib/commands");
                let edited = false;
                for (const t of oscCueTargets(cue_number)) {
                  if (e.payload.live) {
                    await cmds.setLiveOutputTrim(t.id, out, value);
                    continue;
                  }
                  const data = (await cmds.getCue(t.id)) as unknown as { level_matrix?: unknown; output_trims_db?: number[] };
                  if (data.level_matrix === undefined) continue; // not an Audio/Video cue
                  const trims = [...(data.output_trims_db ?? [])];
                  while (trims.length <= out) trims.push(0);
                  trims[out] = value;
                  await cmds.updateCue(t.id, { output_trims_db: trims } as never);
                  edited = true;
                }
                if (edited) await useWorkspaceStore.getState().refreshCues();
                break;
              }
              // QLab `/cue/{n}/translation[/x|/y][/live]` (pixels).
              case "cue_translation": {
                const cmds = await import("../lib/commands");
                const { x = null, y = null, live = false } = e.payload;
                let edited = false;
                for (const t of oscCueTargets(cue_number)) {
                  const pan = await cmds.cueTranslation(t.id, x, y, live);
                  if (!live && pan) {
                    const data = (await cmds.getCue(t.id)) as unknown as { geometry?: Record<string, unknown> };
                    if (data.geometry) {
                      await cmds.updateCue(t.id, { geometry: { ...data.geometry, pan_x: pan[0], pan_y: pan[1] } } as never);
                      edited = true;
                    }
                  }
                }
                if (edited) await useWorkspaceStore.getState().refreshCues();
                break;
              }
              case "cue_live_rate":
              case "cue_live_opacity":
              case "cue_live_scale": {
                if (value == null) break;
                const cmds = await import("../lib/commands");
                for (const t of oscCueTargets(cue_number)) {
                  if (command === "cue_live_rate") await cmds.setLiveRate(t.id, value);
                  else if (command === "cue_live_scale") await cmds.setLiveScale(t.id, value);
                  else await cmds.setLiveOpacity(t.id, value);
                }
                break;
              }
              // QLab `/cue/{n}/name|number|notes|preWait|postWait|continueMode|colorName {value}`.
              case "cue_set_properties": {
                const props = e.payload.properties;
                if (!props) break;
                const cmds = await import("../lib/commands");
                const dotted = Object.keys(props).filter((k) => k.includes("."));
                for (const t of oscCueTargets(cue_number)) {
                  const patch: Record<string, unknown> = { ...props };
                  if (dotted.length) {
                    // "layer_style.opacity": merge into the cue's current object
                    // so its other settings stay.
                    const data = (await cmds.getCue(t.id)) as unknown as Record<string, unknown>;
                    for (const key of dotted) {
                      delete patch[key];
                      const [outer, inner] = key.split(".", 2);
                      const current = data[outer];
                      if (current && typeof current === "object") {
                        patch[outer] = { ...(patch[outer] as object ?? current), [inner]: props[key] };
                      }
                    }
                  }
                  if (Object.keys(patch).length) await cmds.updateCue(t.id, patch as never);
                }
                await useWorkspaceStore.getState().refreshCues();
                break;
              }
              // QLab 5.6 `/cue/{n}/pathLoop|pathSmooth {bool}`: a Fade cue's path flags.
              case "cue_set_path_flag": {
                const field = e.payload.field;
                if ((field !== "loop_path" && field !== "smooth") || typeof e.payload.value !== "boolean") break;
                const cmds = await import("../lib/commands");
                for (const t of oscCueTargets(cue_number)) {
                  if (t.cue_type !== "fade") continue;
                  const data = (await cmds.getCue(t.id)) as unknown as { geometry?: Record<string, unknown> | null };
                  const g = data.geometry;
                  if (!g || g.mode !== "path") continue;
                  await cmds.updateCue(t.id, { geometry: { ...g, [field]: e.payload.value } } as never);
                }
                await useWorkspaceStore.getState().refreshCues();
                break;
              }
              // QLab-dictionary per-cue commands (`/cue/{n}/start` etc.).
              case "cue_start":
              case "cue_hard_stop":
              case "cue_pause":
              case "cue_resume":
              case "cue_toggle_pause":
              case "cue_load_at":
              case "cue_set_armed": {
                const targets = oscCueTargets(cue_number);
                const cmds = await import("../lib/commands");
                for (const t of targets) {
                  if (command === "cue_start") await cmds.startCue(t.id);
                  else if (command === "cue_hard_stop") await cmds.hardStopCue(t.id);
                  else if (command === "cue_pause") await cmds.pauseCue(t.id);
                  else if (command === "cue_resume") await cmds.resumeCue(t.id);
                  else if (command === "cue_toggle_pause") {
                    if (t.state === "running") await cmds.pauseCue(t.id);
                    else if (t.state === "paused") await cmds.resumeCue(t.id);
                  } else if (command === "cue_load_at" && value != null) {
                    await cmds.loadCueToTime(t.id, Math.max(0, Math.round(value * 1000)));
                  } else if (command === "cue_set_armed" && typeof e.payload.value === "boolean") {
                    await cmds.updateCue(t.id, { is_disabled: !e.payload.value });
                  }
                }
                if (command === "cue_set_armed") await useWorkspaceStore.getState().refreshCues();
                break;
              }
              case "go":
                await go();
                break;
              case "stop_all":
                await stopAll();
                break;
              case "hard_stop_all":
                await hardStopAll();
                break;
              case "pause_all": {
                const running = useWorkspaceStore.getState().cues.filter(c => c.state === "running");
                for (const c of running) {
                  const { pauseCue } = await import("../lib/commands");
                  await pauseCue(c.id);
                }
                break;
              }
              case "resume_all": {
                const paused = useWorkspaceStore.getState().cues.filter(c => c.state === "paused");
                for (const c of paused) {
                  const { resumeCue } = await import("../lib/commands");
                  await resumeCue(c.id);
                }
                break;
              }
              case "cue_go": {
                const target = oscCueTargets(cue_number)[0];
                if (target) {
                  await setPlayhead(target.id);
                  await go();
                }
                break;
              }
              case "cue_select": {
                const target = oscCueTargets(cue_number)[0];
                if (target) await setPlayhead(target.id);
                break;
              }
              case "cue_stop": {
                const { stopCue } = await import("../lib/commands");
                for (const t of oscCueTargets(cue_number)) await stopCue(t.id);
                break;
              }
              case "cue_seek": {
                const target = oscCueTargets(cue_number)[0];
                if (!target || value == null) break;
                // Positions are clip-relative (same convention as the scrub
                // bar): one loop iteration when looping, else total duration.
                const fileDur = target.file_duration_ms ?? null;
                const totalDur = target.duration_ms ?? null;
                const isLooping = fileDur != null && (totalDur == null || fileDur < totalDur);
                const clipDur = isLooping ? fileDur : (totalDur ?? fileDur);
                let posMs: number;
                if (seek_mode === "percent") {
                  if (clipDur == null) break; // live feed — nothing to map
                  posMs = Math.max(0, Math.min(1, value)) * clipDur;
                } else if (seek_mode === "relative") {
                  const current = useTimingStore.getState().timings[target.id]?.action_elapsed_ms ?? 0;
                  posMs = current + value * 1000;
                } else {
                  posMs = value * 1000;
                }
                posMs = Math.max(0, clipDur != null ? Math.min(posMs, clipDur) : posMs);
                const { seekCue } = await import("../lib/commands");
                await seekCue(target.id, Math.round(posMs));
                break;
              }
              case "pause_toggle": {
                const cues = useWorkspaceStore.getState().cues;
                const running = cues.filter(c => c.state === "running");
                const paused  = cues.filter(c => c.state === "paused");
                if (running.length > 0) {
                  for (const c of running) await pauseCue(c.id);
                } else if (paused.length > 0) {
                  for (const c of paused) await resumeCue(c.id);
                }
                break;
              }
              case "select_next": {
                const { cues, playheadCueId } = useWorkspaceStore.getState();
                const idx = cues.findIndex(c => c.id === playheadCueId);
                const next = idx >= 0 ? cues[idx + 1] : cues[0];
                if (next) await setPlayhead(next.id);
                break;
              }
              case "select_previous": {
                const { cues, playheadCueId } = useWorkspaceStore.getState();
                const idx = cues.findIndex(c => c.id === playheadCueId);
                if (idx === -1) {
                  // Playhead past end — go to last cue
                  const last = cues[cues.length - 1];
                  if (last) await setPlayhead(last.id);
                } else if (idx > 0) {
                  await setPlayhead(cues[idx - 1].id);
                }
                break;
              }
            }
          } catch (err) {
            console.error("OSC command error:", err);
          }
        })
      );
    };

    setup()
      .then(() => {
        // The cleanup below can run while the listen() promises are still
        // pending (React StrictMode dev double-mount): those listeners land in
        // the array *after* the sweep and would stay subscribed forever — every
        // backend event then fires its handler twice (seen as F9 hiding and
        // instantly re-showing the output window). Sweep again once setup
        // settles.
        if (cancelled) unlisteners.splice(0).forEach((u) => u());
      })
      .catch(console.error);

    return () => {
      cancelled = true;
      if (validationTimer) clearTimeout(validationTimer);
      unlisteners.splice(0).forEach((u) => u());
    };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
}

/** The cues an OSC cue address names: a cue number (found inside groups
 *  too), or QLab's special names `selected`, `playhead` /
 *  `playbackPosition` and `active` (every running or paused cue). */
export function oscCueTargets(number: string | undefined): CueSummary[] {
  if (!number) return [];
  const { cues, playheadCueId, selectedCueIds, selectedCueId } = useWorkspaceStore.getState();
  const all: CueSummary[] = [];
  const walk = (list: CueSummary[]) => {
    for (const c of list) {
      all.push(c);
      if (c.children) walk(c.children);
    }
  };
  walk(cues);
  switch (number) {
    case "selected": {
      const ids = selectedCueIds?.length ? selectedCueIds : selectedCueId ? [selectedCueId] : [];
      return all.filter((c) => ids.includes(c.id));
    }
    case "playhead":
    case "playbackPosition":
      return all.filter((c) => c.id === playheadCueId);
    case "active":
      return all.filter((c) => c.state === "running" || c.state === "paused");
    default: {
      const hit = all.find((c) => c.number === number);
      return hit ? [hit] : [];
    }
  }
}
