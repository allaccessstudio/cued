// Edit → Find and Replace…: change text across cue names and/or notes in the
// active Cue List, as one undoable edit.
import { useMemo, useState } from "react";
import { updateCues, type CueEdit } from "../../lib/commands";
import { flattenCues } from "../../lib/cueTree";
import { useWorkspaceStore } from "../../stores/workspaceStore";

/** Replace every occurrence of `find` in `text` (optionally ignoring case). */
export function replaceAll(text: string, find: string, replace: string, matchCase: boolean): string {
  if (!find) return text;
  const escaped = find.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return text.replace(new RegExp(escaped, matchCase ? "g" : "gi"), () => replace);
}

export function FindReplaceDialog({ onClose, onDone }: { onClose: () => void; onDone: () => void }) {
  const cues = flattenCues(useWorkspaceStore((s) => s.cues));
  const [find, setFind] = useState("");
  const [replace, setReplace] = useState("");
  const [names, setNames] = useState(true);
  const [notes, setNotes] = useState(true);
  const [matchCase, setMatchCase] = useState(false);

  const edits = useMemo<CueEdit[]>(() => {
    if (!find) return [];
    const out: CueEdit[] = [];
    for (const c of cues) {
      const props: Record<string, string> = {};
      if (names) { const n = replaceAll(c.name, find, replace, matchCase); if (n !== c.name) props.name = n; }
      if (notes) { const n = replaceAll(c.notes ?? "", find, replace, matchCase); if (n !== (c.notes ?? "")) props.notes = n; }
      if (Object.keys(props).length) out.push({ cue_id: c.id, properties: props });
    }
    return out;
  }, [cues, find, replace, names, notes, matchCase]);

  const apply = async () => {
    if (edits.length) await updateCues(edits).catch(console.error);
    onDone();
    onClose();
  };

  return (
    <div className="cued-dialog-backdrop" onMouseDown={onClose}>
      <div className="cued-dialog" role="dialog" aria-label="Find and replace" onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") onClose();
          if (e.key === "Enter" && edits.length > 0) { e.preventDefault(); void apply(); }
        }}>
        <h2>Find and replace</h2>
        <div className="cued-dialog-fields">
          <label>Find<input autoFocus value={find} onChange={(e) => setFind(e.target.value)} spellCheck={false} /></label>
          <label>Replace with<input value={replace} onChange={(e) => setReplace(e.target.value)} spellCheck={false} /></label>
        </div>
        <div className="cued-dialog-list horizontal">
          <label><input type="checkbox" checked={names} onChange={(e) => setNames(e.target.checked)} />Cue names</label>
          <label><input type="checkbox" checked={notes} onChange={(e) => setNotes(e.target.checked)} />Notes</label>
          <label><input type="checkbox" checked={matchCase} onChange={(e) => setMatchCase(e.target.checked)} />Match case</label>
        </div>
        <p>{find ? `${edits.length} ${edits.length === 1 ? "cue" : "cues"} will change.` : "Type what to find."}</p>
        <div className="cued-dialog-actions">
          <button className="cued-quick" onClick={onClose}>Cancel</button>
          <button className="cued-add-btn" disabled={edits.length === 0} onClick={() => void apply()}>
            Replace in {edits.length} {edits.length === 1 ? "cue" : "cues"}
          </button>
        </div>
      </div>
    </div>
  );
}
