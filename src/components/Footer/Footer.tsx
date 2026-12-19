// Workspace footer: Edit / Show mode, a count of what is in the workspace, a
// warnings button (only when something can't play), Preferences and the
// Inspector toggle.

import { useWorkspaceStore } from "../../stores/workspaceStore";
import { flattenCues } from "../../lib/cueTree";
import { StatusGlyph } from "../icons/CueTypeIcon";
import { AuditionPill } from "../Audition/AuditionPill";

export function Footer({ showMode, onShowMode, inspectorOpen, onToggleInspector, onPreferences }: {
  showMode: boolean;
  onShowMode: (on: boolean) => void;
  inspectorOpen: boolean;
  onToggleInspector: () => void;
  onPreferences: () => void;
}) {
  const { cues, cueLists, setSelectedCueId, flaggedIds } = useWorkspaceStore();
  const all = flattenCues(cues);
  const problems = all.filter((c) => c.is_broken || c.is_warning);
  const broken = problems.some((c) => c.is_broken);
  const lists = cueLists.length;

  return (
    <footer className="cued-footer">
      <div className="cued-segment" role="group" aria-label="Mode">
        <button aria-pressed={!showMode} onClick={() => onShowMode(false)} title="Edit mode: build and change the show">Edit</button>
        <button aria-pressed={showMode} onClick={() => onShowMode(true)} title="Show mode: run the show without editing (F5)">Show</button>
      </div>
      <span className="cued-footer-count">
        {all.length} {all.length === 1 ? "cue" : "cues"}
        {lists > 1 ? ` in ${lists} lists` : ""}
      </span>
      <div style={{ flex: 1 }} />
      <AuditionPill />
      {problems.length > 0 && (
        <button
          className="cued-quick"
          onClick={() => setSelectedCueId(problems[0].id)}
          title={`${problems.length} cue${problems.length === 1 ? " needs" : "s need"} attention — click to select the first`}
        >
          <StatusGlyph state={broken ? "broken" : "warning"} />
          {problems.length} {problems.length === 1 ? "problem" : "problems"}
        </button>
      )}
      {flaggedIds.size > 0 && (
        <button
          className="cued-quick"
          onClick={() => {
            const first = all.find((c) => flaggedIds.has(c.id));
            if (first) setSelectedCueId(first.id);
          }}
          title="Flagged cues — click to select the first"
        >
          <StatusGlyph state="flagged" />
          {flaggedIds.size} flagged
        </button>
      )}
      <button className="cued-quick" onClick={onPreferences} title="Preferences (Ctrl+,)">Preferences</button>
      <button className="cued-quick" aria-pressed={inspectorOpen} onClick={onToggleInspector} title="Show or hide the Inspector (Ctrl+I)">
        Inspector
      </button>
    </footer>
  );
}
