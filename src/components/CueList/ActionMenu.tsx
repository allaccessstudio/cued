// "Action" menu-bar dropdown — operations that act on the cue list as a whole
// rather than on the current selection (those live in the Edit menu).

import { useState } from "react";
import { useRecordStore } from "../../stores/recordStore";
import { finishRecording } from "./RecordBanner";
import { startSequenceRecording } from "../../lib/commands";

import {
  clearAllCueNumbers,
  clearSelectionNumbers,
  jumpToSelectionTargets,
  movePlayheadToSelection,
  targetsOfSelection,
  renumberAll,
  renumberSelection,
} from "../../lib/cueOperations";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { MenuBarMenu, type MenuBarItem } from "../MenuBar/MenuBarMenu";
import { RenumberDialog } from "./RenumberDialog";

export function ActionMenu({ onDone }: { onDone: () => void }) {
  const [renumberOpen, setRenumberOpen] = useState(false);
  const selectionCount = useWorkspaceStore((s) => s.selectedCueIds.length);
  const hasSelection = useWorkspaceStore((s) => s.selectedCueId !== null);
  const recording = useRecordStore((s) => s.recording);
  const hasTargets = useWorkspaceStore(
    (s) => targetsOfSelection(s.cues, s.selectedCueIds).length > 0,
  );

  const items: MenuBarItem[] = [
    { type: "item", label: "Renumber All Cues", onClick: () => void renumberAll(onDone) },
    { type: "item", label: "Renumber Selected…", disabled: selectionCount === 0,
      onClick: () => setRenumberOpen(true) },
    { type: "item", label: "Delete Numbers of Selected Cues", disabled: selectionCount === 0,
      onClick: () => void clearSelectionNumbers(onDone) },
    { type: "item", label: "Clear All Cue Numbers", onClick: () => void clearAllCueNumbers(onDone) },
    { type: "separator" },
    { type: "item", label: "Set Playhead to Selected", disabled: !hasSelection,
      onClick: () => void movePlayheadToSelection(onDone) },
    recording
      ? { type: "item", label: "Finish Recording Cue Sequence", onClick: () => { void finishRecording(true, onDone); } }
      : { type: "item", label: "Record Cue Sequence", onClick: () => { void startSequenceRecording().catch(console.error); onDone(); } },
    { type: "item", label: "Jump to Selected Cues' Targets", disabled: !hasTargets,
      onClick: () => { jumpToSelectionTargets(); onDone(); } },
  ];

  return (
    <>
      <MenuBarMenu label="Action" title="Cue-list actions" items={items} minWidth={220} />
      {renumberOpen && (
        <RenumberDialog
          cueCount={selectionCount}
          onCancel={() => setRenumberOpen(false)}
          onConfirm={(start, increment) => {
            setRenumberOpen(false);
            void renumberSelection(start, increment, onDone);
          }}
        />
      )}
    </>
  );
}
