// Script cue trust (security).
//
// A Script cue runs a program on this computer when it fires, so a workspace
// received from someone else could run anything. After a workspace is opened,
// Cued lists its armed Script cues and asks before allowing them; declining
// disarms them. A "yes" is remembered for that file *and that exact set of
// commands*, so editing a script — or someone swapping the file — asks again.

import { ask } from "@tauri-apps/plugin-dialog";
import { disarmScriptCues, listArmedScriptCues } from "./commands";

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

/** Ask before a just-opened workspace may run programs. Never throws. */
export async function confirmScriptCues(path: string): Promise<void> {
  let cues: ScriptCue[];
  try {
    cues = await listArmedScriptCues();
  } catch {
    return;
  }
  if (cues.length === 0) return;

  const fingerprint = scriptFingerprint(cues);
  const trusted = loadTrusted();
  if (trusted[path] === fingerprint) return;

  const lines = cues.slice(0, 8).map((c) => {
    const label = c.number ? `${c.number} ${c.name}` : c.name;
    const cmd = [c.command, ...(c.args ?? [])].join(" ");
    return `• ${label}: ${cmd}`;
  });
  if (cues.length > 8) lines.push(`…and ${cues.length - 8} more`);

  const allow = await ask(
    `This workspace contains ${cues.length} Script cue${cues.length === 1 ? "" : "s"} that run programs ` +
      `on this computer when they fire:\n\n${lines.join("\n")}\n\n` +
      `Only allow this if you trust where the workspace came from. ` +
      `If you don't, they'll be disarmed (you can re-arm them in the Inspector).`,
    { title: "Allow Script cues?", kind: "warning", okLabel: "Allow", cancelLabel: "Disarm them" },
  ).catch(() => false);

  if (allow) {
    trusted[path] = fingerprint;
    saveTrusted(trusted);
  } else {
    await disarmScriptCues().catch(console.error);
  }
}
