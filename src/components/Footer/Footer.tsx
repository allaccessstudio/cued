// Workspace footer: Edit / Show mode, a count of what is in the workspace, a
// warnings button (only when something can't play), Preferences and the
// Inspector toggle.

import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import type { CueSummary } from "../../lib/types";
import { problemText } from "../../lib/cueProblems";
import { flattenCues } from "../../lib/cueTree";
import { StatusGlyph } from "../icons/CueTypeIcon";
import { AuditionPill } from "../Audition/AuditionPill";

/** The footer's "N problems": a list of each cue and what is wrong with it. */
function ProblemsButton({ problems, onReveal }: { problems: CueSummary[]; onReveal: (id: string) => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  const broken = problems.some((c) => c.is_broken);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); setOpen(false); } };
    document.addEventListener("mousedown", close);
    window.addEventListener("keydown", esc, true);
    return () => { document.removeEventListener("mousedown", close); window.removeEventListener("keydown", esc, true); };
  }, [open]);
  return (
    <div ref={ref} style={{ position: "relative" }}>
      <button
        className="cued-quick"
        aria-expanded={open}
        onClick={(e) => { e.currentTarget.blur(); setOpen((v) => !v); }}
        title="Show which cues have problems and why"
      >
        <StatusGlyph state={broken ? "broken" : "warning"} />
        {problems.length} {problems.length === 1 ? "problem" : "problems"}
      </button>
      {open && (
        <div className="cued-problems" role="dialog" aria-label="Problems">
          <div className="cued-problems-head">
            {problems.length} {problems.length === 1 ? "cue needs" : "cues need"} attention
          </div>
          <ul>
            {problems.map((c) => (
              <li key={c.id}>
                <button
                  onClick={(e) => { e.currentTarget.blur(); onReveal(c.id); setOpen(false); }}
                  title="Select this cue"
                >
                  <StatusGlyph state={c.is_broken ? "broken" : "warning"} />
                  <span className="num">{c.number ?? ""}</span>
                  <span className="name">{c.name || "Untitled cue"}</span>
                  <span className="why">{problemText(c)}</span>
                </button>
              </li>
            ))}
          </ul>
          <div className="cued-problems-foot">Click a cue to select it. File → Check Workspace runs a full check.</div>
        </div>
      )}
    </div>
  );
}

export function Footer({ showMode, onShowMode, inspectorOpen, onToggleInspector, onPreferences, onRevealCue }: {
  showMode: boolean;
  onShowMode: (on: boolean) => void;
  inspectorOpen: boolean;
  onToggleInspector: () => void;
  onPreferences: () => void;
  /** Select a cue and bring the Inspector up on it. */
  onRevealCue: (id: string) => void;
}) {
  const { cues, cueLists, flaggedIds } = useWorkspaceStore(useShallow((s) => ({ cues: s.cues, cueLists: s.cueLists, flaggedIds: s.flaggedIds })));
  const all = flattenCues(cues);
  const problems = all.filter((c) => c.is_broken || c.is_warning);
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
      {problems.length > 0 && <ProblemsButton problems={problems} onReveal={onRevealCue} />}
      {flaggedIds.size > 0 && (
        <button
          className="cued-quick"
          onClick={() => {
            const first = all.find((c) => flaggedIds.has(c.id));
            if (first) onRevealCue(first.id);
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
