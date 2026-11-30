// Command Cue main tab: the cues this one acts on.
//
// The action is fixed by the cue type (a Goto Cue always gotos), so there is
// nothing to choose but the targets — and, for Goto, exactly one of them.

import { COMMAND_CUE_TYPES, type CommandCueType, type StopCueData } from "../../lib/types";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { Section } from "./Field";
import { CueTargetPicker } from "./CueTargetPicker";

export function CommandTab({
  cue,
  onSave,
}: {
  cue: StopCueData;
  onSave: (p: Partial<StopCueData>) => void;
}) {
  const allCues = useWorkspaceStore((s) => s.cues);
  const targetIds: string[] = cue.target_cue_ids ?? [];
  const meta = COMMAND_CUE_TYPES.find((c) => c.type === (cue.cue_type as CommandCueType));
  const singleTarget = cue.cue_type === "goto" || cue.cue_type === "target";
  const isRetarget = cue.cue_type === "target";
  const newTargetIds: string[] = cue.new_target_cue_ids ?? [];
  const numbersOf = (ids: string[]) =>
    ids.map((id) => allCues.find((c) => c.id === id)?.number).filter((n): n is string => n != null);

  return (
    <>
    <Section title={isRetarget ? "Cue to retarget" : singleTarget ? "Target" : "Targets"}>
      <div style={{ fontSize: 12, color: "var(--wc-text-secondary)", marginBottom: 10 }}>
        {isRetarget
          ? "On GO, the cue below gets the new target chosen underneath (Fade, Stop, Devamp or a Command cue)."
          : meta?.hint ?? "Acts on the cues below."}
        {singleTarget && !isRetarget && " — only the first target is used."}
      </div>

      <CueTargetPicker
        allCues={allCues}
        selfId={cue.id}
        selectedIds={targetIds}
        onChange={(ids) => {
          const kept = singleTarget ? ids.slice(-1) : ids;
          const nums = kept
            .map((id) => allCues.find((c) => c.id === id)?.number)
            .filter((n): n is string => n != null);
          onSave({ target_cue_ids: kept, target_cue_numbers: nums });
        }}
      />

      {targetIds.length === 0 && (
        <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 8 }}>
          No target — this cue will do nothing.
        </div>
      )}
    </Section>
    {isRetarget && (
      <Section title="New target">
        <CueTargetPicker
          allCues={allCues}
          selfId={cue.id}
          selectedIds={newTargetIds}
          onChange={(ids) => {
            const kept = ids.slice(-1);
            onSave({ new_target_cue_ids: kept, new_target_cue_numbers: numbersOf(kept) });
          }}
        />
        {newTargetIds.length === 0 && (
          <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 8 }}>
            No new target — GO will leave the cue above with no target.
          </div>
        )}
      </Section>
    )}
    </>
  );
}
