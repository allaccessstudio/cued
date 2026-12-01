// Masthead toolbar: one-click buttons for the cue types used most, grouped by
// kind (holding, media, lighting, fades, show control, cues that act on cues),
// with every type — searchable — behind "All cue types". Each button also arms
// drag-to-insert, like dragging a cue into the list.

import type { CueType } from "../../lib/types";
import { CUE_TYPE_COLORS } from "../../lib/types";
import { CueTypeIcon } from "../icons/CueTypeIcon";
import { AddCuePalette, type AddCueItem } from "./AddCuePalette";

const GROUPS: CueType[][] = [
  ["group"],
  ["audio", "video", "image", "text", "camera", "mic"],
  ["light"],
  ["fade"],
  ["osc", "midi", "midi_file", "timecode", "powerpoint", "script"],
  ["start", "stop", "pause", "goto", "wait", "devamp", "target", "memo"],
];

export function CueToolbar({ items, onDragStart }: {
  items: AddCueItem[];
  onDragStart: (type: CueType, e: React.MouseEvent) => void;
}) {
  const byType = new Map(items.map((i) => [i.type, i]));
  return (
    <div className="cued-toolbar" role="toolbar" aria-label="Add a cue">
      {GROUPS.map((group, gi) => (
        <div key={gi} className="cued-toolbar-group">
          {group.map((type) => {
            const item = byType.get(type);
            if (!item) return null;
            return (
              <button
                key={type}
                className="cued-tool"
                aria-label={`Add ${item.label} cue`}
                title={`${item.label} — ${item.hint}${item.shortcut ? ` (${item.shortcut})` : ""}. Click to add after the selection, or drag into the list.`}
                onClick={() => item.onAdd()}
                onMouseDown={(e) => { if (e.button === 0) onDragStart(type, e); }}
              >
                <CueTypeIcon type={type} size={17} color={CUE_TYPE_COLORS[type]} />
              </button>
            );
          })}
        </div>
      ))}
      <div style={{ flex: 1 }} />
      <AddCuePalette items={items} onDragStart={onDragStart} label="All cue types" />
    </div>
  );
}
