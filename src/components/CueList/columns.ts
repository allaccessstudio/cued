// Column definitions and config helpers for the Cue List table.

export type ColumnId =
  | "playhead"
  | "led"
  | "number"
  | "name"
  | "waveform"
  | "notes"
  | "target"
  | "output"
  | "type"
  | "pre_wait"
  | "duration"
  | "post_wait"
  | "continue";

export interface ColumnDef {
  id: ColumnId;
  label: string;
  /** Default pixel width. */
  defaultWidth: number;
  /** Minimum drag width in px. */
  minWidth: number;
  /** Cannot be hidden or reordered. */
  fixed: boolean;
  /** Shows a resize drag handle on the right edge. */
  resizable: boolean;
  /** Sticks to the right edge of the scroll container — always visible. */
  stickyRight?: boolean;
}

export const DEFAULT_COLUMNS: ColumnDef[] = [
  { id: "playhead",  label: "▶",      defaultWidth: 28,  minWidth: 24, fixed: true,  resizable: false },
  { id: "led",       label: "",        defaultWidth: 22,  minWidth: 18, fixed: true,  resizable: false },
  { id: "type",      label: "",        defaultWidth: 30,  minWidth: 26, fixed: false, resizable: false },
  { id: "number",    label: "#",       defaultWidth: 60,  minWidth: 36, fixed: false, resizable: true  },
  { id: "name",      label: "Name",    defaultWidth: 280, minWidth: 80, fixed: true,  resizable: true  },
  { id: "waveform",  label: "Waveform", defaultWidth: 120, minWidth: 60, fixed: false, resizable: true },
  { id: "notes",     label: "Notes",   defaultWidth: 220, minWidth: 60, fixed: false, resizable: true  },
  { id: "target",    label: "Target",  defaultWidth: 180, minWidth: 80, fixed: false, resizable: true  },
  { id: "output",    label: "Output",  defaultWidth: 90,  minWidth: 50, fixed: false, resizable: true  },
  { id: "pre_wait",  label: "Pre-wait", defaultWidth: 76, minWidth: 48, fixed: false, resizable: true  },
  { id: "duration",  label: "Duration", defaultWidth: 76, minWidth: 48, fixed: false, resizable: true  },
  { id: "post_wait", label: "Post-wait", defaultWidth: 76, minWidth: 48, fixed: false, resizable: true  },
  { id: "continue",  label: "",       defaultWidth: 36,  minWidth: 28, fixed: false, resizable: true  },
];

const DEFAULT_ORDER: ColumnId[] = DEFAULT_COLUMNS.map((d) => d.id);

// ---------------------------------------------------------------------------
// Persisted config shape
// ---------------------------------------------------------------------------

export interface ColumnConfig {
  /** Per-column pixel width overrides (absent = use defaultWidth). */
  widths: Partial<Record<ColumnId, number>>;
  /** Columns explicitly hidden by the user. */
  hidden: Partial<Record<ColumnId, boolean>>;
  /** User-defined display order (all column IDs, including hidden). */
  order: ColumnId[];
}

export const DEFAULT_COLUMN_CONFIG: ColumnConfig = {
  widths: {},
  // A first-run list shows what running a show needs; Notes and Output are a
  // right-click away (column menu). Saved layouts are untouched.
  hidden: { notes: true, output: true },
  order: DEFAULT_ORDER,
};

const LS_KEY = "cued_column_config_v2";

export function loadColumnConfig(): ColumnConfig {
  try {
    const raw = localStorage.getItem(LS_KEY);
    if (!raw) return DEFAULT_COLUMN_CONFIG;
    const parsed = JSON.parse(raw) as Partial<ColumnConfig>;
    // Keep only IDs that still exist; append any new columns at the end.
    const savedOrder = ((parsed.order ?? []) as string[]).filter((id) =>
      DEFAULT_ORDER.includes(id as ColumnId),
    ) as ColumnId[];
    const missing = DEFAULT_ORDER.filter((id) => !savedOrder.includes(id));
    // A new Waveform column goes next to Name, not at the far right.
    const order: ColumnId[] = [...savedOrder];
    for (const id of missing) {
      const after = id === "waveform" ? order.indexOf("name") : -1;
      if (after >= 0) order.splice(after + 1, 0, id);
      else order.push(id);
    }

    // Ensure "led" always sits right after "playhead" (migration for older configs).
    const phPos = order.indexOf("playhead");
    const ldPos = order.indexOf("led");
    if (phPos >= 0 && ldPos >= 0 && ldPos !== phPos + 1) {
      order.splice(ldPos, 1);
      order.splice(phPos + 1, 0, "led");
    }

    return {
      widths: parsed.widths ?? {},
      hidden: parsed.hidden ?? {},
      order,
    };
  } catch {
    return DEFAULT_COLUMN_CONFIG;
  }
}

export function saveColumnConfig(c: ColumnConfig): void {
  try {
    localStorage.setItem(LS_KEY, JSON.stringify(c));
  } catch {
    // ignore (private / storage-full)
  }
}

// ---------------------------------------------------------------------------
// Derived helpers
// ---------------------------------------------------------------------------

/** All column defs in user-defined order (including hidden). */
export function getOrderedDefs(config: ColumnConfig): ColumnDef[] {
  return config.order
    .map((id) => DEFAULT_COLUMNS.find((d) => d.id === id))
    .filter((d): d is ColumnDef => d != null);
}

/** Visible column defs in user-defined order. */
export function getVisibleDefs(config: ColumnConfig): ColumnDef[] {
  return getOrderedDefs(config).filter((d) => !config.hidden[d.id]);
}

/** CSS grid-template-columns string — all pixel values, no fr units. */
export function buildGridCols(visibleDefs: ColumnDef[], config: ColumnConfig): string {
  return visibleDefs
    .map((d) => {
      const px = config.widths[d.id] ?? d.defaultWidth;
      // Name takes the spare width (its set width is the minimum), so the
      // list fills the window instead of leaving a dead area at the right.
      return d.id === "name" ? `minmax(${px}px, 1fr)` : `${px}px`;
    })
    .join(" ");
}
