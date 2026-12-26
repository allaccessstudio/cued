// Window → Workspace Status (QLab's Workspace Status window): one place that
// says whether the workspace is ready to run — the cues with problems, the
// audio devices behind each Output Patch, the video screens, show control
// (OSC, MIDI, timecode), Override Controls and Main / Backup sync.
//
// Everything here is read from commands that already exist; the window only
// gathers them, refreshes on focus and when devices change, and links each
// line to the place where it can be fixed.

import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { useOverrideStore } from "../../stores/overrideStore";
import { useAlwaysAuditionStore } from "../../stores/alwaysAuditionStore";
import { flattenCues } from "../../lib/cueTree";
import { problemText } from "../../lib/cueProblems";
import { StatusGlyph } from "../icons/CueTypeIcon";
import {
  getMidiTriggerConfig, getOscConfig, getOutputPatchTable, getSyncStatus,
  listMidiInputPorts, listOutputDevices, listVideoOutputs, listVideoScreens,
} from "../../lib/commands";
import type { OverrideChannel } from "../../lib/types";

export type StatusLevel = "ok" | "warn" | "error" | "off";

export interface StatusLine {
  level: StatusLevel;
  text: string;
  detail?: string;
  /** Click target: a cue to select, or a window to open. */
  cueId?: string;
  open?: "preferences" | "overrides" | "check";
}

export interface StatusSection { title: string; lines: StatusLine[] }

const OVERRIDE_LABELS: Record<OverrideChannel, string> = {
  midi_in: "MIDI input", osc_in: "OSC input", timecode_in: "Timecode input",
  midi_out: "MIDI output", network_out: "Network output", light_out: "Light output",
  timecode_out: "Timecode output",
};

/** Worst level in a list of lines, for the section's heading glyph. */
export function worstLevel(lines: StatusLine[]): StatusLevel {
  if (lines.some((l) => l.level === "error")) return "error";
  if (lines.some((l) => l.level === "warn")) return "warn";
  if (lines.every((l) => l.level === "off")) return "off";
  return "ok";
}

/** Output Patches whose device is not connected. Pure, for tests. */
export function patchLines(
  patches: { name: string; device_id: string }[],
  devices: { id: string; name: string }[],
): StatusLine[] {
  if (patches.length === 0) return [{ level: "ok", text: "Default audio device", detail: "No Output Patches set up" }];
  return patches.map((p) => {
    const dev = devices.find((d) => d.id === p.device_id || d.name === p.device_id);
    if (!p.device_id) return { level: "warn", text: p.name, detail: "No device chosen", open: "preferences" };
    return dev
      ? { level: "ok", text: p.name, detail: dev.name }
      : { level: "error", text: p.name, detail: `Device not connected: ${p.device_id}`, open: "preferences" };
  });
}

async function gather(): Promise<StatusSection[]> {
  const ws = useWorkspaceStore.getState();
  const all = flattenCues(ws.cues);
  const sections: StatusSection[] = [];

  // Cues
  const cueLines: StatusLine[] = all
    .filter((c) => c.is_broken || c.is_warning)
    .map((c) => ({
      level: c.is_broken ? "error" : "warn",
      text: `${c.number ? c.number + "  " : ""}${c.name || "Untitled cue"}`,
      detail: problemText(c) ?? undefined,
      cueId: c.id,
    }));
  sections.push({
    title: "Cues",
    lines: cueLines.length ? cueLines : [{ level: "ok", text: `${all.length} ${all.length === 1 ? "cue" : "cues"}, no problems` }],
  });

  const safe = async <T,>(p: Promise<T>): Promise<T | null> => p.catch(() => null);
  const [table, devices, outputs, screens, osc, midi, midiPorts, sync] = await Promise.all([
    safe(getOutputPatchTable()), safe(listOutputDevices()), safe(listVideoOutputs()),
    safe(listVideoScreens()), safe(getOscConfig()), safe(getMidiTriggerConfig()),
    safe(listMidiInputPorts()), safe(getSyncStatus()),
  ]);

  // Audio
  const audio: StatusLine[] = devices && devices.length === 0
    ? [{ level: "error", text: "No audio output device", detail: "Connect a device or choose one in Preferences", open: "preferences" }]
    : patchLines(table?.patches ?? [], devices ?? []);
  // "Default audio device" is only good news if nothing says otherwise.
  if (ws.healthAlerts.length && (table?.patches ?? []).length === 0) audio.length = 0;
  for (const a of ws.healthAlerts) {
    audio.push({ level: a.level === "error" ? "error" : "warn", text: a.message });
  }
  sections.push({ title: "Audio", lines: audio });

  // Video
  const video: StatusLine[] = (outputs ?? []).map((o) => {
    if (o.screen == null) return { level: "ok", text: o.name, detail: "Floating window" };
    const scr = screens?.find((s) => s.index === o.screen);
    return scr
      ? { level: "ok", text: o.name, detail: `Screen ${o.screen + 1} — ${scr.width}×${scr.height}` }
      : { level: "error", text: o.name, detail: `Screen ${o.screen + 1} is not connected`, open: "preferences" };
  });
  if (video.length === 0) video.push({ level: "off", text: "No video outputs" });
  sections.push({ title: "Video", lines: video });

  // Show control
  const control: StatusLine[] = [];
  if (osc) {
    control.push(osc.enabled
      ? { level: "ok", text: "OSC input", detail: `Listening on port ${osc.port}` }
      : { level: "off", text: "OSC input", detail: "Off" });
  }
  if (midi) {
    if (!midi.enabled) control.push({ level: "off", text: "MIDI triggers", detail: "Off" });
    else if (midi.port && midiPorts && !midiPorts.includes(midi.port)) {
      control.push({ level: "error", text: "MIDI triggers", detail: `Port not connected: ${midi.port}`, open: "preferences" });
    } else control.push({ level: "ok", text: "MIDI triggers", detail: midi.port ?? "All ports" });
  }
  if (control.length) sections.push({ title: "Show control", lines: control });

  // Overrides
  const off = useOverrideStore.getState().overrides.filter((o) => !o.enabled);
  sections.push({
    title: "Override Controls",
    lines: off.length
      ? off.map((o) => ({ level: "warn" as const, text: `${OVERRIDE_LABELS[o.channel]} is off`, open: "overrides" as const }))
      : [{ level: "ok", text: "Everything is on" }],
  });

  if (useAlwaysAuditionStore.getState().on) {
    sections[sections.length - 1].lines.unshift({
      level: "warn", text: "Always Audition is on", detail: "Cue sound plays on the audition output only",
    });
  }

  // Main / Backup
  if (sync && sync.state !== "off") {
    const bad = sync.state === "main_lost" || sync.state === "editor_offline" || sync.state === "connecting";
    const text: Record<string, string> = {
      serving: "This is the Main", connecting: "Connecting to the Main", following: "Following the Main",
      main_lost: "Lost the Main", in_control: "Backup in control", editing: "Editing with the Main",
      editor_offline: "Editor offline",
    };
    sections.push({ title: "Main / Backup", lines: [{ level: bad ? "error" : "ok", text: text[sync.state] ?? sync.state }] });
  }

  return sections;
}

const GLYPH: Record<StatusLevel, "broken" | "warning" | null> = { error: "broken", warn: "warning", ok: null, off: null };

export function WorkspaceStatusDialog({ onClose, onRevealCue, onOpenPreferences, onOpenOverrides, onCheckWorkspace }: {
  onClose: () => void;
  onRevealCue: (id: string) => void;
  onOpenPreferences: () => void;
  onOpenOverrides: () => void;
  onCheckWorkspace: () => void;
}) {
  const [sections, setSections] = useState<StatusSection[] | null>(null);
  const cues = useWorkspaceStore((s) => s.cues);
  const health = useWorkspaceStore((s) => s.healthAlerts);
  const overrides = useOverrideStore((s) => s.overrides);
  const auditionOn = useAlwaysAuditionStore((s) => s.on);

  const refresh = useCallback(() => { void gather().then(setSections); }, []);
  useEffect(refresh, [refresh, cues, health, overrides, auditionOn]);
  useEffect(() => {
    window.addEventListener("focus", refresh);
    const un = listen("device-changed", refresh);
    return () => { window.removeEventListener("focus", refresh); void un.then((u) => u()); };
  }, [refresh]);

  const lines = sections?.flatMap((s) => s.lines) ?? [];
  const errors = lines.filter((l) => l.level === "error").length;
  const warns = lines.filter((l) => l.level === "warn").length;

  const act = (l: StatusLine) => {
    if (l.cueId) { onRevealCue(l.cueId); onClose(); }
    else if (l.open === "preferences") onOpenPreferences();
    else if (l.open === "overrides") { onOpenOverrides(); onClose(); }
  };

  return (
    <div className="cued-dialog-backdrop" onClick={onClose} role="presentation">
      <div
        className="cued-dialog cued-status"
        role="dialog"
        aria-label="Workspace status"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}
      >
        <h2>Workspace status</h2>
        <p className={errors ? "cued-status-summary bad" : warns ? "cued-status-summary warn" : "cued-status-summary good"}>
          {sections == null ? "Checking…"
            : errors ? `${errors} ${errors === 1 ? "thing needs" : "things need"} fixing before the show${warns ? `, ${warns} to look at` : ""}.`
            : warns ? `Ready to run, ${warns} ${warns === 1 ? "thing" : "things"} to look at.`
            : "Ready to run."}
        </p>
        {sections?.map((s) => {
          const worst = worstLevel(s.lines);
          return (
            <section key={s.title} className="cued-status-section">
              <h3>
                <span className={`cued-status-dot ${worst}`} aria-hidden />
                {s.title}
              </h3>
              <ul>
                {s.lines.map((l, i) => {
                  const clickable = !!(l.cueId || l.open);
                  const body = (
                    <>
                      {GLYPH[l.level] ? <StatusGlyph state={GLYPH[l.level]!} /> : <span className={`cued-status-dot ${l.level}`} aria-hidden />}
                      <span className="what">{l.text}</span>
                      {l.detail && <span className={`why ${l.level}`}>{l.detail}</span>}
                    </>
                  );
                  return (
                    <li key={i}>
                      {clickable
                        ? <button onClick={() => act(l)} title={l.cueId ? "Select this cue" : "Open the settings for this"}>{body}</button>
                        : <div>{body}</div>}
                    </li>
                  );
                })}
              </ul>
            </section>
          );
        })}
        <div className="cued-dialog-actions">
          <button className="cued-quick outlined" onClick={() => { onCheckWorkspace(); onClose(); }}>
            Check Workspace…
          </button>
          <button className="cued-quick outlined" onClick={refresh}>Refresh</button>
          <button className="cued-quick outlined" onClick={onClose} ref={(b) => b?.focus({ preventScroll: true })}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
