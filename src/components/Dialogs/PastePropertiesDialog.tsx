// Edit → Paste Cue Properties…: choose which properties of the copied cue to
// apply to the selected cues.
import { useState } from "react";
import { availableGroups, copiedCue, pasteProperties } from "../../lib/pasteProperties";

export function PastePropertiesDialog({ targetIds, onClose, onDone }: {
  targetIds: string[];
  onClose: () => void;
  onDone: () => void;
}) {
  const source = copiedCue();
  const groups = source ? availableGroups(source) : [];
  const [chosen, setChosen] = useState<string[]>(groups.filter((g) => g.id === "timing" || g.id === "levels").map((g) => g.id));
  const [result, setResult] = useState<string | null>(null);

  const apply = async () => {
    const n = await pasteProperties(targetIds, chosen).catch((e) => { setResult(String(e)); return -1; });
    if (n >= 0) { onDone(); onClose(); }
  };

  return (
    <div className="cued-dialog-backdrop" onMouseDown={onClose}>
      <div className="cued-dialog" role="dialog" aria-label="Paste cue properties" onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") onClose();
          if (e.key === "Enter" && source && chosen.length > 0 && targetIds.length > 0) { e.preventDefault(); void apply(); }
        }}>
        <h2>Paste cue properties</h2>
        {!source ? (
          <p>Copy a cue first (Ctrl+C), then select the cues to paste its properties onto.</p>
        ) : (
          <>
            <p>
              From <strong>{String(source.number ?? "")} {String(source.name ?? "")}</strong> onto {targetIds.length}{" "}
              selected {targetIds.length === 1 ? "cue" : "cues"}. Cues that don’t have a property keep their own.
            </p>
            <div className="cued-dialog-list">
              {groups.map((g) => (
                <label key={g.id}>
                  <input
                    type="checkbox"
                    checked={chosen.includes(g.id)}
                    onChange={(e) => setChosen((c) => (e.target.checked ? [...c, g.id] : c.filter((x) => x !== g.id)))}
                  />
                  {g.label}
                </label>
              ))}
            </div>
          </>
        )}
        {result && <p className="error">{result}</p>}
        <div className="cued-dialog-actions">
          <button className="cued-quick" onClick={onClose}>Cancel</button>
          <button className="cued-add-btn" disabled={!source || chosen.length === 0 || targetIds.length === 0} onClick={() => void apply()}>
            Paste properties
          </button>
        </div>
      </div>
    </div>
  );
}
