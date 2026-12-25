// Banner while Record Cue Sequence is running (QLab's Tools → Record cue
// sequence): every GO is noted; Finish adds a Group that replays them.

import { stopSequenceRecording } from "../../lib/commands";
import { useRecordStore } from "../../stores/recordStore";
import { useWorkspaceStore } from "../../stores/workspaceStore";

/** Finish (keep) or cancel the recording; selects the new Group. */
export async function finishRecording(keep: boolean, onRefresh: () => void) {
  const id = await stopSequenceRecording(keep).catch((e) => {
    console.error(e);
    return null;
  });
  onRefresh();
  if (id) {
    const { setSelectedCueId, setSelectedCueIds } = useWorkspaceStore.getState();
    setSelectedCueIds([id]);
    setSelectedCueId(id);
  }
}

export function RecordBanner({ onRefresh }: { onRefresh: () => void }) {
  const { recording, count } = useRecordStore();
  if (!recording) return null;
  return (
    <div className="cued-health" data-level="error" role="status">
      <span aria-hidden style={{ flexShrink: 0, fontSize: 10 }}>●</span>
      <span className="msg">
        Recording cue sequence — {count === 0 ? "press GO to start" : `${count} GO${count === 1 ? "" : "s"} recorded`}.
      </span>
      <button onClick={() => void finishRecording(true, onRefresh)} disabled={count === 0}>
        Finish
      </button>
      <button onClick={() => void finishRecording(false, onRefresh)}>Cancel</button>
    </div>
  );
}
