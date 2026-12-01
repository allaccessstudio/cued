// "Add cue" palette: one header button instead of a wrapping row of seventeen
// "+ type" buttons. Cue types are grouped by what they do; typing filters the
// list and Enter adds the first match, so an operator who knows what they want
// never reaches for the mouse. Every entry still arms drag-to-insert on press,
// exactly like the old buttons.

import { useEffect, useMemo, useRef, useState } from "react";
import type { CueType } from "../../lib/types";
import { CUE_TYPE_COLORS } from "../../lib/types";
import { CueTypeIcon } from "../icons/CueTypeIcon";

/** One addable cue type. */
export interface AddCueItem {
  type: CueType;
  label: string;
  hint: string;
  group: "Media" | "Control" | "Cues that act on cues" | "Show control";
  /** Extra words the filter matches ("tc", "network", "dmx"…). */
  keywords?: string;
  shortcut?: string;
  onAdd: () => void;
}

/** Two columns, each a stack of groups (balanced: 6+5 | 6+9 entries). */
const COLUMNS: AddCueItem["group"][][] = [
  ["Media", "Show control"],
  ["Control", "Cues that act on cues"],
];
const GROUP_ORDER: AddCueItem["group"][] = COLUMNS.flat();

export function matchesQuery(item: AddCueItem, q: string): boolean {
  const query = q.trim().toLowerCase();
  if (!query) return true;
  const hay = `${item.label} ${item.hint} ${item.keywords ?? ""} ${item.type}`.toLowerCase();
  return query.split(/\s+/).every((w) => hay.includes(w));
}

export function AddCuePalette({ items, onDragStart, label = "Add cue" }: {
  items: AddCueItem[];
  onDragStart: (type: CueType, e: React.MouseEvent) => void;
  label?: string;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);

  const filtered = useMemo(() => items.filter((i) => matchesQuery(i, query)), [items, query]);
  // Flat order used by the arrow keys = the visual order (grouped).
  const ordered = useMemo(
    () => GROUP_ORDER.flatMap((g) => filtered.filter((i) => i.group === g)),
    [filtered],
  );

  useEffect(() => {
    if (open) {
      setQuery("");
      setActive(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);
  useEffect(() => setActive(0), [query]);

  const close = () => {
    setOpen(false);
    buttonRef.current?.focus();
  };
  const add = (item: AddCueItem) => {
    setOpen(false);
    item.onAdd();
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    // Keep GO / Panic / hotkeys from firing while typing in the filter.
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(a + 1, ordered.length - 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(a - 1, 0));
    } else if (e.key === "Enter") {
      e.preventDefault();
      const item = ordered[active];
      if (item) add(item);
    }
  };

  return (
    <div style={{ position: "relative" }}>
      <button
        ref={buttonRef}
        className="cued-add-btn"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
        title={open ? undefined : "Add a cue after the selection — type to find it"}
      >
        <span aria-hidden style={{ fontSize: 15, lineHeight: 1, marginTop: -1 }}>+</span>
        {label}
      </button>
      {open && (
        <>
          <div style={{ position: "fixed", inset: 0, zIndex: 9990 }} onClick={close} />
          <div
            role="dialog"
            aria-label="Add cue"
            className="cued-palette"
            onKeyDown={onKeyDown}
          >
            <input
              ref={inputRef}
              className="cued-palette-filter"
              placeholder="Find a cue type…"
              aria-label="Find a cue type"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              spellCheck={false}
            />
            {ordered.length === 0 && (
              <div className="cued-palette-empty">No cue type matches “{query}”.</div>
            )}
            <div className="cued-palette-groups">
              {COLUMNS.map((col) => (
              <div key={col.join()} className="cued-palette-col">
              {col.map((g) => {
                const group = ordered.filter((i) => i.group === g);
                if (group.length === 0) return null;
                return (
                  <section key={g} className="cued-palette-group">
                    <h3>{g}</h3>
                    {group.map((item) => {
                      const idx = ordered.indexOf(item);
                      return (
                        <button
                          key={item.type}
                          className="cued-palette-item"
                          data-active={idx === active || undefined}
                          onMouseEnter={() => setActive(idx)}
                          onClick={() => add(item)}
                          // Arms drag-to-insert, like the old toolbar buttons. Must
                          // not close the palette (no mouseup → no click).
                          onMouseDown={(e) => { if (e.button === 0) onDragStart(item.type, e); }}
                          title={`${item.hint} — click to add after the selection, or drag into the list`}
                        >
                          <CueTypeIcon type={item.type} size={15} color={CUE_TYPE_COLORS[item.type]} />
                          <span className="label">{item.label}</span>
                          <span className="hint">{item.hint}</span>
                          {item.shortcut && <kbd>{item.shortcut}</kbd>}
                        </button>
                      );
                    })}
                  </section>
                );
              })}
              </div>
              ))}
            </div>
            <div className="cued-palette-foot">
              Enter adds the highlighted cue · drag an entry to drop it at a position
            </div>
          </div>
        </>
      )}
    </div>
  );
}
