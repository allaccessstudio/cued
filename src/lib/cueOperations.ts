// Edit operations on the cue list, shared by the keyboard shortcuts and the
// Edit / Action menus.
//
// They live here rather than inside `useKeyboardShortcuts` so a menu entry and
// its shortcut cannot drift apart: "Delete" asking for confirmation in one
// place but not the other is exactly the kind of divergence this prevents.
// Each reads the current selection from the store itself, so callers only pass
// what they cannot know (the refresh callback, the confirm-before-delete
// preference).

import { rememberCopiedCue } from "./pasteProperties";
import { confirm } from "@tauri-apps/plugin-dialog";

import type { BatchEdit, CueJson, TargetingPreset } from "./batchEdit";
import { planBatch } from "./batchEdit";
import {
  addTargetingCue,
  clearCueNumbers,
  clearSelectedCueNumbers,
  copyCue,
  duplicateCue,
  getCue,
  duplicateCues,
  groupCues,
  pasteCue,
  redo,
  removeCue,
  removeCues,
  renumberCues,
  renumberSelectedCues,
  setPlayhead,
  undo,
  ungroup,
  updateCues,
} from "./commands";
import { useWorkspaceStore } from "../stores/workspaceStore";
import { flattenCues } from "./cueTree";
import type { CueId, CueSummary } from "./types";

type Refresh = () => void;

export async function undoAction(onRefresh: Refresh) {
  await undo().catch(console.error);
  onRefresh();
}

export async function redoAction(onRefresh: Refresh) {
  await redo().catch(console.error);
  onRefresh();
}

export async function copySelection() {
  const { selectedCueId } = useWorkspaceStore.getState();
  if (!selectedCueId) return;
  await copyCue(selectedCueId).catch(console.error);
  // Also keep its properties for Edit → Paste Cue Properties.
  rememberCopiedCue((await getCue(selectedCueId).catch(() => null)) as Record<string, unknown> | null);
}

export async function pasteAfterSelection(onRefresh: Refresh) {
  const { selectedCueId } = useWorkspaceStore.getState();
  await pasteCue(selectedCueId).catch(console.error);
  onRefresh();
}

export async function duplicateSelection(onRefresh: Refresh) {
  const { selectedCueId, selectedCueIds } = useWorkspaceStore.getState();
  if (!selectedCueId) return;
  if (selectedCueIds.length > 1) {
    await duplicateCues(selectedCueIds).catch(console.error);
  } else {
    await duplicateCue(selectedCueId).catch(console.error);
  }
  onRefresh();
}

/** Returns false when the operator cancelled the confirmation dialog. */
export async function deleteSelection(onRefresh: Refresh, confirmFirst: boolean) {
  const { selectedCueId, selectedCueIds, setSelectedCueId, setSelectedCueIds } =
    useWorkspaceStore.getState();
  if (!selectedCueId) return false;

  const multiple = selectedCueIds.length > 1;
  if (confirmFirst) {
    const message = multiple ? `Delete ${selectedCueIds.length} cues?` : "Delete this cue?";
    const ok = await confirm(message, { title: "Confirm Delete", kind: "warning" });
    if (!ok) return false;
  }
  if (multiple) {
    await removeCues(selectedCueIds).catch(console.error);
  } else {
    await removeCue(selectedCueId).catch(console.error);
  }
  setSelectedCueId(null);
  setSelectedCueIds([]);
  onRefresh();
  return true;
}

export function selectAllCues() {
  const { cues, setSelectedCueIds } = useWorkspaceStore.getState();
  setSelectedCueIds(cues.map((c) => c.id));
}

export async function groupSelection(onRefresh: Refresh) {
  const { selectedCueIds, setSelectedCueId, setSelectedCueIds } = useWorkspaceStore.getState();
  if (selectedCueIds.length === 0) return;
  const newGroupId = await groupCues(selectedCueIds).catch(() => null);
  if (!newGroupId) return;
  // Selecting the fresh group leaves the operator on what they just made,
  // rather than on cues that are now one level down.
  setSelectedCueId(newGroupId);
  setSelectedCueIds([newGroupId]);
  onRefresh();
}

export async function ungroupSelection(onRefresh: Refresh) {
  const { selectedCueId, setSelectedCueId, setSelectedCueIds } = useWorkspaceStore.getState();
  if (!selectedCueId) return;
  await ungroup(selectedCueId).catch(console.error);
  setSelectedCueId(null);
  setSelectedCueIds([]);
  onRefresh();
}

/** `true` when the current selection is a single Group cue. */
export function selectionIsGroup(): boolean {
  const { cues, selectedCueId, selectedCueIds } = useWorkspaceStore.getState();
  if (!selectedCueId || selectedCueIds.length > 1) return false;
  return cues.find((c) => c.id === selectedCueId)?.cue_type === "group";
}

/**
 * Point the Playhead at the selected cue. Selection and Playhead are
 * independent by design, so re-aligning them is an explicit action.
 */
export async function movePlayheadToSelection(onRefresh: Refresh) {
  const { selectedCueId, setPlayheadCueId } = useWorkspaceStore.getState();
  if (!selectedCueId) return;
  await setPlayhead(selectedCueId).catch(console.error);
  setPlayheadCueId(selectedCueId);
  onRefresh();
}

export async function renumberAll(onRefresh: Refresh) {
  await renumberCues().catch(console.error);
  onRefresh();
}

export async function renumberSelection(start: number, increment: number, onRefresh: Refresh) {
  const { selectedCueIds } = useWorkspaceStore.getState();
  if (selectedCueIds.length === 0) return;
  await renumberSelectedCues(selectedCueIds, start, increment).catch(console.error);
  onRefresh();
}

/** QLab's "Delete numbers of selected cues". */
export async function clearSelectionNumbers(onRefresh: Refresh) {
  const { selectedCueIds } = useWorkspaceStore.getState();
  if (selectedCueIds.length === 0) return;
  await clearSelectedCueNumbers(selectedCueIds).catch(console.error);
  onRefresh();
}

/**
 * The cues the selected Fade / Stop / Devamp / Start-type cues act on, in
 * list order — what QLab's "Jump to selected cues' targets" selects.
 */
export function targetsOfSelection(cues: CueSummary[], selected: CueId[]): CueId[] {
  const all = flattenCues(cues);
  const wanted = new Set(
    all.filter((c) => selected.includes(c.id)).flatMap((c) => c.target_ids ?? []),
  );
  return all.filter((c) => wanted.has(c.id)).map((c) => c.id);
}

/**
 * QLab's "Highlight related cues": the cues the selection acts on, plus the
 * cues that act on anything selected (a Fade or Stop aimed at it), not
 * counting the selection itself.
 */
export function relatedCues(cues: CueSummary[], selected: CueId[]): Set<CueId> {
  const sel = new Set(selected);
  const related = new Set<CueId>();
  for (const c of flattenCues(cues)) {
    const targets = c.target_ids ?? [];
    if (sel.has(c.id)) targets.forEach((t) => related.add(t));
    if (targets.some((t) => sel.has(t))) related.add(c.id);
  }
  sel.forEach((id) => related.delete(id));
  return related;
}

/** Select the targets of the selected cues (QLab's "Jump to selected cues' targets"). */
export function jumpToSelectionTargets(): boolean {
  const { cues, selectedCueIds, setSelectedCueIds, setSelectedCueId } = useWorkspaceStore.getState();
  const targets = targetsOfSelection(cues, selectedCueIds);
  if (targets.length === 0) return false;
  setSelectedCueIds(targets);
  setSelectedCueId(targets[0]);
  return true;
}

export async function clearAllCueNumbers(onRefresh: Refresh) {
  await clearCueNumbers().catch(console.error);
  onRefresh();
}

/** Full serialised data of `ids`, in order — what batch edits plan against. */
export async function loadCueJson(ids: string[]): Promise<CueJson[]> {
  const cues = await Promise.all(ids.map((id) => getCue(id) as Promise<unknown>));
  return cues as CueJson[];
}

/** Apply one edit to every cue of `ids` it fits, as a single undo step. */
export async function applyBatchEdit(ids: string[], edit: BatchEdit, onRefresh: Refresh) {
  const cues = await loadCueJson(ids).catch((e) => { console.error(e); return []; });
  const edits = planBatch(edit, cues);
  if (edits.length === 0) return;
  await updateCues(edits).catch(console.error);
  onRefresh();
}

/** Create a cue aimed at `ids` (a Fade Out for the selection…) and select it. */
export async function createTargetingCue(ids: string[], preset: TargetingPreset, onRefresh: Refresh) {
  if (ids.length === 0) return;
  const newId = await addTargetingCue(preset.cueType, ids, preset.properties).catch((e) => {
    console.error(e);
    return null;
  });
  if (!newId) return;
  const { setSelectedCueId, setSelectedCueIds } = useWorkspaceStore.getState();
  setSelectedCueId(newId);
  setSelectedCueIds([newId]);
  onRefresh();
}
