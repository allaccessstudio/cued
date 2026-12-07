// Script cue trust (security).
//
// A Script cue runs a program on this computer when it fires, so a workspace
// received from someone else could run anything. After a workspace is opened,
// Cued lists its armed Script cues and asks before allowing them; declining
// disarms them. A "yes" is remembered for that file *and that exact set of
// commands*, so editing a script — or someone swapping the file — asks again.
//
// The backend blocks every Script cue from the moment a file is opened until
// this module calls `allowScriptCues` — so a MIDI/timecode/OSC/hotkey trigger
// firing while the dialog is up cannot run anything. If listing fails the
// lock simply stays on (safe default).

import { ask } from "@tauri-apps/plugin-dialog";
import { allowScriptCues, disarmScriptCues, listArmedScriptCues } from "./commands";

const STORAGE_KEY = "cued.trustedScriptWorkspaces";

type ScriptCue = Awaited<ReturnType<typeof listArmedScriptCues>>[number];

/** Stable fingerprint of what a workspace's Script cues would run. */
export function scriptFingerprint(cues: Pick<ScriptCue, "command" | "args">[]): string {
  return cues
    .map((c) => JSON.stringify([c.command, c.args ?? []]))
    .sort()
    .join("\n");
}

function loadTrusted(): Record<string, string> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const parsed = raw ? JSON.parse(raw) : {};
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}

function saveTrusted(map: Record<string, string>) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(map));
  } catch {
    /* storage unavailable: the operator is simply asked again next time */
  }
}

/**
 * Ask before a just-opened workspace may run programs. Never throws.
 * `fromSync`: the Script cues arrived from another computer (a collaborator
 * or the main), so the question names that instead of a file.
 */
export async function confirmScriptCues(path: string, fromSync = false): Promise<void> {
  let cues: ScriptCue[];
  try {
    cues = await listArmedScriptCues();
  } catch {
    return;
  }
  if (cues.length === 0) {
    await allowScriptCues().catch(console.error);
    return;
  }

  const fingerprint = scriptFingerprint(cues);
  const trusted = loadTrusted();
  if (trusted[path] === fingerprint) {
    await allowScriptCues().catch(console.error);
    return;
  }

  const lines = cues.slice(0, 8).map((c) => {
    const label = c.number ? `${c.number} ${c.name}` : c.name;
    const cmd = [c.command, ...(c.args ?? [])].join(" ").trim() || "(no program set yet)";
    return `• ${label}: ${cmd}`;
  });
  if (cues.length > 8) lines.push(`…and ${cues.length - 8} more`);

  const n = cues.length;
  const cuesText = `${n} Script cue${n === 1 ? "" : "s"} that run${n === 1 ? "s" : ""} programs on this computer when ${n === 1 ? "it fires" : "they fire"}`;
  const allow = await ask(
    (fromSync
      ? `Another computer connected to this show added or changed a Script cue. ` +
        `The show now has ${cuesText}:\n\n${lines.join("\n")}\n\n` +
        `Only allow this if you trust every machine connected through sync. `
      : `This workspace contains ${cuesText}:\n\n${lines.join("\n")}\n\n` +
        `Only allow this if you trust where the workspace came from. `) +
      `If you don't, they'll be disarmed (you can re-arm them in the Inspector).`,
    { title: "Allow Script cues?", kind: "warning", okLabel: "Allow", cancelLabel: "Disarm them" },
  ).catch(() => false);

  if (allow) {
    trusted[path] = fingerprint;
    saveTrusted(trusted);
  } else {
    await disarmScriptCues().catch(console.error);
  }
  // Disarmed cues stay disarmed; re-arming one in the Inspector is a deliberate act.
  await allowScriptCues().catch(console.error);
}
