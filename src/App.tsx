// Root application layout — mirrors QLab's three-zone layout.

import { useEffect, useState, useCallback, useRef } from "react";
import { useShallow } from "zustand/react/shallow";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { CueListView } from "./components/CueList/CueListView";
import { ActionMenu } from "./components/CueList/ActionMenu";
import { EditMenu } from "./components/MenuBar/EditMenu";
import { CartView } from "./components/CueList/CartView";
import { ShowModeView } from "./components/ShowMode/ShowModeView";
import { ActiveCuesView } from "./components/ActiveCues/ActiveCuesView";
import { CueListTabs } from "./components/CueList/CueListTabs";
import { InspectorPanel } from "./components/Inspector/InspectorPanel";
import { ClipEditorDock } from "./components/Editor/ClipEditorDock";
import { CurveEditorDock } from "./components/Curve/CurveEditorDock";
import { TransportBar } from "./components/Transport/TransportBar";
import { useTauriEvents } from "./hooks/useTauriEvents";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { useWorkspaceStore } from "./stores/workspaceStore";
import { openExternalUrl, openMixerWindow, addCue, goCue, workspaceHookCue, collectAndSave, importQlabWorkspace, importPowerpoint, powerpointSupported, saveWorkspace, loadWorkspace, setPlayhead, toggleOutputWindow, getOutputWindowVisible, openPreferencesWindow, getCueLists, checkRecovery, restoreRecovery, discardRecovery, setDesktopBlackout, newWorkspaceWindow, openWorkspaceInNewWindow, listOpenWorkspaces, focusWorkspaceWindow, takeWindowOpenRequest, closeAllWorkspaceWindows, type OpenWorkspace, revealInFileManager } from "./lib/commands";
import { REVEAL_LABEL } from "./lib/platform";
import { AboutDialog } from "./components/About/AboutDialog";
import { UpdateDialog } from "./components/Update/UpdateDialog";
import { CAN_CHECK_FOR_UPDATES, useUpdateStore } from "./stores/updateStore";
import { CuedMark } from "./components/common/CuedMark";
import { PreflightModal } from "./components/Preflight/PreflightModal";
import { LogViewerModal } from "./components/Logs/LogViewerModal";
import { ShowLogModal } from "./components/Logs/ShowLogModal";
import { HealthBanner } from "./components/Health/HealthBanner";
import { AlwaysAuditionBanner, OverridesBanner, OverridesPanel } from "./components/Overrides/OverridesPanel";
import { useAlwaysAuditionStore } from "./stores/alwaysAuditionStore";
import { useOverrideStore } from "./stores/overrideStore";
import { RecordBanner } from "./components/CueList/RecordBanner";
import { useViewPrefsStore } from "./stores/viewPrefsStore";
import { PanicButton, WallClock } from "./components/Header/HeaderClock";
import { ShortcutsDialog } from "./components/Dialogs/ShortcutsDialog";
import { WorkspaceStatusDialog } from "./components/Dialogs/WorkspaceStatusDialog";
import { useNativeMenu } from "./hooks/useNativeMenu";
import { clickSectionItem, useNativeMenuStore } from "./stores/nativeMenuStore";
import type { MenuBarItem } from "./components/MenuBar/MenuBarMenu";
import type { NativeMenuEntry, NativeTopMenu } from "./lib/types";
import { movePlayheadToSelection } from "./lib/cueOperations";

const IS_MAC = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
/** This window's label: "main" for the first workspace, "workspace-N" after. */
const WINDOW_LABEL: string =
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  (window as any).__TAURI_INTERNALS__?.metadata?.currentWindow?.label ?? "main";
/** Once-per-launch work (crash recovery, the update check) runs in the first window. */
const IS_FIRST_WINDOW = WINDOW_LABEL === "main";

/** On macOS the Edit menu also has the standard text items; the cue items
 *  that share their names are labelled apart. */
const MAC_CUE_LABELS: Record<string, string> = {
  Undo: "Undo Cue Change",
  Redo: "Redo Cue Change",
  Copy: "Copy Cues",
  Paste: "Paste Cues",
  "Select All": "Select All Cues",
};

/** Move the Playhead one cue forward (1) or back (-1) in the active list. */
import { stepPlayhead } from "./lib/playhead";
import type { CollectReport, ImportReport, RecoveryInfo, CueType } from "./lib/types";
import { QlabImportDialog } from "./components/Import/QlabImportDialog";
import { confirmScriptCues } from "./lib/scriptTrust";
import type { CueSummary } from "./lib/types";
import { COMMAND_CUE_TYPES } from "./lib/types";
import type { AddCueItem } from "./components/Toolbar/AddCuePalette";
import { SyncPill } from "./components/Sync/SyncPill";
import { CueToolbar } from "./components/Toolbar/CueToolbar";
import { Footer } from "./components/Footer/Footer";
import { LoadToTimeDialog } from "./components/Dialogs/LoadToTimeDialog";
import { TransportNotice } from "./components/Transport/TransportNotice";

// ---------------------------------------------------------------------------
// Recent files
// ---------------------------------------------------------------------------

const RECENT_FILES_KEY = "cued_recent_files";
const MAX_RECENT = 8;

function loadRecentFiles(): string[] {
  try { return JSON.parse(localStorage.getItem(RECENT_FILES_KEY) ?? "[]") as string[]; }
  catch { return []; }
}

function pushRecentFile(path: string): string[] {
  const list = loadRecentFiles().filter((p) => p !== path);
  list.unshift(path);
  const trimmed = list.slice(0, MAX_RECENT);
  try { localStorage.setItem(RECENT_FILES_KEY, JSON.stringify(trimmed)); } catch { /* ignore */ }
  return trimmed;
}

// ---------------------------------------------------------------------------
// Window control buttons (minimize / maximize / close)
// ---------------------------------------------------------------------------

function WindowControls() {
  const [hovered, setHovered] = useState<"min" | "max" | "close" | null>(null);

  const handleMin   = () => void getCurrentWindow().minimize();
  const handleMax   = () => void getCurrentWindow().toggleMaximize();
  // Close goes through the normal close path so onCloseRequested fires.
  const handleClose = () => void getCurrentWindow().close();

  const btn = (
    key: "min" | "max" | "close",
    label: string,
    color: string,
    hoverColor: string,
    onClick: () => void,
  ) => (
    <button
      key={key}
      title={label}
      onClick={onClick}
      onMouseEnter={() => setHovered(key)}
      onMouseLeave={() => setHovered(null)}
      style={{
        width: 13, height: 13, borderRadius: "50%", border: "none",
        background: hovered === key ? hoverColor : color,
        cursor: "pointer", display: "flex", alignItems: "center",
        justifyContent: "center", padding: 0, flexShrink: 0,
        fontSize: 8,
        color: hovered === key ? "rgba(0,0,0,0.6)" : "transparent",
        transition: "background 0.1s",
      }}
    >
      {hovered === key ? label : ""}
    </button>
  );

  return (
    <div style={{ display: "flex", gap: 7, alignItems: "center", flexShrink: 0 }}>
      {btn("close", "✕", "#ef4444", "#dc2626", handleClose)}
      {btn("min",   "–", "#f59e0b", "#d97706", handleMin)}
      {btn("max",   "▢", "#22c55e", "#16a34a", handleMax)}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Unsaved-changes close confirmation dialog
// ---------------------------------------------------------------------------

function CloseConfirmDialog({
  onSave,
  onDiscard,
  onCancel,
}: {
  onSave: () => void;
  onDiscard: () => void;
  onCancel: () => void;
}) {
  return (
    <div
      style={{
        position: "fixed", inset: 0, zIndex: 99999,
        background: "rgba(0,0,0,0.6)",
        display: "flex", alignItems: "center", justifyContent: "center",
      }}
    >
      <div
        style={{
          background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
          borderRadius: 10, padding: "28px 32px", width: 360,
          boxShadow: "0 16px 48px rgba(0,0,0,0.8)",
        }}
      >
        <div style={{ fontSize: 15, fontWeight: 600, color: "var(--wc-text-bright)", marginBottom: 8 }}>
          Unsaved Changes
        </div>
        <div style={{ fontSize: 13, color: "var(--wc-text-secondary)", marginBottom: 24 }}>
          Do you want to save your workspace before continuing?
        </div>
        <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
          <DialogBtn label="Cancel"    onClick={onCancel}  />
          <DialogBtn label="Don't Save" onClick={onDiscard} danger />
          <DialogBtn label="Save"       onClick={onSave}    primary />
        </div>
      </div>
    </div>
  );
}

function DialogBtn({
  label, onClick, primary, danger,
}: {
  label: string; onClick: () => void; primary?: boolean; danger?: boolean;
}) {
  const [hov, setHov] = useState(false);
  const bg = primary
    ? hov ? "var(--wc-accent-hover)" : "var(--wc-accent)"
    : danger
      ? hov ? "#dc2626" : "#b91c1c"
      : hov ? "var(--wc-bg-hover)" : "var(--wc-bg-surface)";
  const color = primary ? "var(--wc-accent-fg)" : danger ? "#fff" : "var(--wc-text)";
  return (
    <button
      onClick={onClick}
      onMouseEnter={() => setHov(true)}
      onMouseLeave={() => setHov(false)}
      style={{
        padding: "6px 16px", border: "1px solid var(--wc-border-strong)", borderRadius: 6,
        background: bg, color, fontSize: 13, cursor: "pointer",
      }}
    >
      {label}
    </button>
  );
}

// ---------------------------------------------------------------------------
// Crash-recovery dialog — shown on startup when a recovery snapshot exists
// ---------------------------------------------------------------------------

function RecoveryDialog({
  info,
  onRecover,
  onDiscard,
}: {
  info: RecoveryInfo;
  onRecover: () => void;
  onDiscard: () => void;
}) {
  const label = info.name || "Untitled";
  const when = info.modified_at
    ? new Date(info.modified_at).toLocaleString()
    : "recently";

  return (
    <div
      style={{
        position: "fixed", inset: 0, zIndex: 99999,
        background: "rgba(0,0,0,0.6)",
        display: "flex", alignItems: "center", justifyContent: "center",
      }}
    >
      <div
        style={{
          background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
          borderRadius: 10, padding: "28px 32px", width: 380,
          boxShadow: "0 16px 48px rgba(0,0,0,0.8)",
        }}
      >
        <div style={{ fontSize: 15, fontWeight: 600, color: "var(--wc-text-bright)", marginBottom: 8 }}>
          Recover Unsaved Work
        </div>
        <div style={{ fontSize: 13, color: "var(--wc-text-secondary)", marginBottom: 6 }}>
          Cued did not close properly.
        </div>
        <div style={{ fontSize: 13, color: "var(--wc-text)", marginBottom: 24 }}>
          Recover unsaved work from{" "}
          <span style={{ color: "var(--wc-text-bright)", fontWeight: 500 }}>"{label}"</span>
          {" "}(last edited {when})
          {info.other_workspaces
            ? ` and ${info.other_workspaces} other ${info.other_workspaces === 1 ? "workspace" : "workspaces"} (each opens in its own window)`
            : ""}?
        </div>
        <div style={{ display: "flex", gap: 8, justifyContent: "flex-end" }}>
          <DialogBtn label="Discard" onClick={onDiscard} danger />
          <DialogBtn label="Recover" onClick={onRecover} primary />
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Goto cue dialog (G key) — type a cue number to move the playhead
// ---------------------------------------------------------------------------

function GotoDialog({
  onClose,
  onRefresh,
}: {
  onClose: () => void;
  onRefresh: () => void;
}) {
  const [value, setValue] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const commit = async () => {
    const q = value.trim();
    if (!q) { onClose(); return; }
    const { cues } = useWorkspaceStore.getState();
    const match = cues.find((c) => c.number != null && c.number === q);
    if (match) {
      await setPlayhead(match.id).catch(console.error);
      onRefresh();
    }
    onClose();
  };

  const handleKey = (e: React.KeyboardEvent) => {
    if (e.key === "Enter") { e.preventDefault(); void commit(); }
    if (e.key === "Escape") { e.preventDefault(); onClose(); }
  };

  return (
    <div
      style={{
        position: "fixed", inset: 0, zIndex: 99998,
        display: "flex", alignItems: "center", justifyContent: "center",
      }}
      onClick={onClose}
    >
      <div
        style={{
          background: "var(--wc-bg-surface)", border: "1px solid var(--wc-text-faint)",
          borderRadius: 8, padding: "16px 20px", width: 280,
          boxShadow: "0 12px 40px rgba(0,0,0,0.8)",
        }}
        onClick={(e) => e.stopPropagation()}
      >
        <div style={{ fontSize: 12, color: "var(--wc-text-secondary)", marginBottom: 8 }}>
          Go to cue number
        </div>
        <input
          ref={inputRef}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          onKeyDown={handleKey}
          placeholder="e.g. 1, 1.5, Intro"
          style={{
            width: "100%", boxSizing: "border-box",
            background: "var(--wc-bg-app)", border: "1px solid var(--wc-border-strong)",
            borderRadius: 5, color: "var(--wc-text-bright)", fontSize: 14,
            padding: "7px 10px", outline: "none",
          }}
        />
        <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 8 }}>
          Enter to confirm · Escape to cancel
        </div>
      </div>
    </div>
  );
}


// ---------------------------------------------------------------------------
// Collect & Save result dialog
// ---------------------------------------------------------------------------

function CollectResultDialog({
  report,
  onClose,
}: {
  report: CollectReport;
  onClose: () => void;
}) {
  const hasMissing = report.files_missing.length > 0;
  return (
    <div
      style={{
        position: "fixed", inset: 0, zIndex: 99999,
        background: "rgba(0,0,0,0.6)", display: "flex",
        alignItems: "center", justifyContent: "center",
      }}
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        style={{
          background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
          borderRadius: 10, padding: "24px 28px", maxWidth: 520, width: "90%",
          boxShadow: "0 16px 48px rgba(0,0,0,0.8)",
        }}
      >
        <h3 style={{ margin: "0 0 16px", fontSize: 15, color: "var(--wc-text)" }}>
          Collect &amp; Save Complete
        </h3>

        <div style={{ fontSize: 12, color: "var(--wc-text-muted)", marginBottom: 14, fontFamily: "monospace", wordBreak: "break-all" }}>
          {report.workspace_path}
        </div>

        <div style={{ display: "flex", flexDirection: "column", gap: 6, fontSize: 13, marginBottom: 16 }}>
          <div style={{ color: "var(--wc-text)" }}>
            <span style={{ color: "#4ade80" }}>✓</span>{" "}
            {report.files_copied} file{report.files_copied !== 1 ? "s" : ""} copied
          </div>
          {report.files_skipped > 0 && (
            <div style={{ color: "var(--wc-text-muted)" }}>
              — {report.files_skipped} already in place (skipped)
            </div>
          )}
          {hasMissing && (
            <div style={{ color: "#f87171" }}>
              ⚠ {report.files_missing.length} file{report.files_missing.length !== 1 ? "s" : ""} missing from disk
            </div>
          )}
        </div>

        {hasMissing && (
          <div style={{
            background: "rgba(239,68,68,0.08)", border: "1px solid rgba(239,68,68,0.3)",
            borderRadius: 6, padding: "8px 12px", marginBottom: 16,
            maxHeight: 140, overflowY: "auto",
          }}>
            {report.files_missing.map((p) => (
              <div key={p} style={{ fontSize: 11, color: "#fca5a5", fontFamily: "monospace", wordBreak: "break-all", marginBottom: 4 }}>
                {p}
              </div>
            ))}
          </div>
        )}

        <div style={{ display: "flex", justifyContent: "flex-end" }}>
          <button
            onClick={onClose}
            style={{
              background: "var(--wc-bg-hover)", border: "1px solid var(--wc-border-strong)",
              borderRadius: 6, color: "var(--wc-text)", cursor: "pointer",
              fontSize: 13, padding: "6px 18px",
            }}
          >
            OK
          </button>
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Persisted UI layout (panel visibility) — mirrors the column-config pattern.
// ---------------------------------------------------------------------------

const LS_LAYOUT_KEY = "cued_ui_layout";

interface UiLayout {
  showCueListTabs: boolean;
  inspectorOpen: boolean;
  showSearchBar: boolean;
  showActiveCues: boolean;
  inspectorWidth: number;
  /** Inspector docked under the cue list (default) or at the right. */
  inspectorDock: "bottom" | "right";
  inspectorHeight: number;
}

const INSPECTOR_MIN_WIDTH = 320;
const INSPECTOR_MAX_WIDTH = 560;
const INSPECTOR_DEFAULT_WIDTH = 360;

const clampInspectorWidth = (w: number) =>
  Math.min(INSPECTOR_MAX_WIDTH, Math.max(INSPECTOR_MIN_WIDTH, w));

// Tall enough for the tallest standard section (Identity) to sit whole.
const INSPECTOR_DEFAULT_HEIGHT = 290;
const clampInspectorHeight = (h: number) =>
  Math.min(Math.max(window.innerHeight * 0.7, 280), Math.max(270, h));

const DEFAULT_UI_LAYOUT: UiLayout = {
  showCueListTabs: true,
  inspectorOpen: true,
  // Hidden until Ctrl+F (or View → Search Bar): the list needs the room.
  showSearchBar: false,
  showActiveCues: true,
  inspectorWidth: INSPECTOR_DEFAULT_WIDTH,
  inspectorDock: "bottom",
  inspectorHeight: INSPECTOR_DEFAULT_HEIGHT,
};

function loadUiLayout(): UiLayout {
  try {
    const raw = localStorage.getItem(LS_LAYOUT_KEY);
    if (!raw) return DEFAULT_UI_LAYOUT;
    const parsed = JSON.parse(raw) as Partial<UiLayout>;
    return {
      showCueListTabs: parsed.showCueListTabs ?? true,
      inspectorOpen: parsed.inspectorOpen ?? true,
      showSearchBar: parsed.showSearchBar ?? false,
      showActiveCues: parsed.showActiveCues ?? true,
      inspectorWidth: clampInspectorWidth(parsed.inspectorWidth ?? INSPECTOR_DEFAULT_WIDTH),
      inspectorDock: parsed.inspectorDock === "right" ? "right" : "bottom",
      inspectorHeight: clampInspectorHeight(parsed.inspectorHeight ?? INSPECTOR_DEFAULT_HEIGHT),
    };
  } catch {
    return DEFAULT_UI_LAYOUT;
  }
}

function saveUiLayout(layout: UiLayout): void {
  try {
    localStorage.setItem(LS_LAYOUT_KEY, JSON.stringify(layout));
  } catch {
    // ignore (private / storage-full)
  }
}

// ---------------------------------------------------------------------------
// Search results overlay
// ---------------------------------------------------------------------------

function flattenCues(cues: CueSummary[]): CueSummary[] {
  return cues.flatMap((c) => [c, ...(c.children ? flattenCues(c.children) : [])]);
}

function SearchResults({
  query,
  allCues,
  onSelect,
}: {
  query: string;
  allCues: CueSummary[];
  onSelect: (id: string) => void;
}) {
  const q = query.toLowerCase();
  const matches = flattenCues(allCues).filter(
    (c) =>
      c.name?.toLowerCase().includes(q) ||
      (c.number ?? "").toLowerCase().includes(q),
  );

  if (matches.length === 0) {
    return (
      <div style={{ padding: "16px", fontSize: 12, color: "var(--wc-text-faint)", textAlign: "center" }}>
        No cues match "{query}"
      </div>
    );
  }

  return (
    <div style={{ flex: 1, overflowY: "auto" }}>
      {matches.map((cue) => (
        <button
          key={cue.id}
          onClick={() => onSelect(cue.id)}
          style={{
            display: "flex", alignItems: "center", gap: 10,
            width: "100%", padding: "7px 12px",
            background: "transparent", border: "none",
            borderBottom: "1px solid var(--wc-border)",
            color: "var(--wc-text)", cursor: "pointer", textAlign: "left",
          }}
          onMouseEnter={(e) => { (e.currentTarget as HTMLElement).style.background = "var(--wc-bg-hover)"; }}
          onMouseLeave={(e) => { (e.currentTarget as HTMLElement).style.background = "transparent"; }}
        >
          {cue.color && (
            <div style={{ width: 3, height: 22, borderRadius: 2, background: cue.color, flexShrink: 0 }} />
          )}
          <span style={{ fontSize: 11, color: "var(--wc-text-muted)", width: 36, flexShrink: 0, fontFamily: "monospace" }}>
            {cue.number ?? ""}
          </span>
          <span style={{ fontSize: 13, flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
            {cue.name || <span style={{ color: "var(--wc-text-faint)" }}>(unnamed)</span>}
          </span>
          <span style={{ fontSize: 11, color: "var(--wc-text-faint)", flexShrink: 0 }}>
            {cue.cue_type}
          </span>
        </button>
      ))}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Root component
// ---------------------------------------------------------------------------

function findCueRecursive(cues: CueSummary[], id: string | null): CueSummary | undefined {
  if (!id) return undefined;
  for (const cue of cues) {
    if (cue.id === id) return cue;
    if (cue.children) {
      const found = findCueRecursive(cue.children, id);
      if (found) return found;
    }
  }
  return undefined;
}

/** Quick press-and-flash micro-interaction when a toolbar button is clicked.
 *  Uses the Web Animations API so it needs no React state or re-render and
 *  plays in the button's own accent color (via the brightness boost). */

/**
 * Start the cue General preferences name for when the workspace opens
 * (`open`) or before it closes. Closing waits briefly so a cue that sends
 * OSC / MIDI / DMX (desk to safe state) gets its messages out first.
 */
async function runWorkspaceHookCue(open: boolean): Promise<void> {
  try {
    const id = await workspaceHookCue(open);
    if (!id) return;
    await goCue(id);
    if (!open) await new Promise((r) => setTimeout(r, 500));
  } catch (e) {
    console.error(open ? "Start-on-open cue failed:" : "Before-close cue failed:", e);
  }
}

export default function App() {
  const { refreshCues, refreshWorkspaceInfo, refreshValidation, refreshHealth, brokenCueIds, loadGeneralPrefs, loadDisplayPrefs, displayPrefs, workspaceInfo, selectedCueId, selectedCueIds, cues, cueLists, activeCueListId } =
    useWorkspaceStore(useShallow((s) => ({ refreshCues: s.refreshCues, refreshWorkspaceInfo: s.refreshWorkspaceInfo, refreshValidation: s.refreshValidation, refreshHealth: s.refreshHealth, brokenCueIds: s.brokenCueIds, loadGeneralPrefs: s.loadGeneralPrefs, loadDisplayPrefs: s.loadDisplayPrefs, displayPrefs: s.displayPrefs, workspaceInfo: s.workspaceInfo, selectedCueId: s.selectedCueId, selectedCueIds: s.selectedCueIds, cues: s.cues, cueLists: s.cueLists, activeCueListId: s.activeCueListId })));

  const [inspectorOpen, setInspectorOpen]         = useState(() => loadUiLayout().inspectorOpen);
  const [showCueListTabs, setShowCueListTabs]     = useState(() => loadUiLayout().showCueListTabs);
  const [showSearchBar, setShowSearchBar]         = useState(() => loadUiLayout().showSearchBar);
  const [showActiveCues, setShowActiveCues]       = useState(() => loadUiLayout().showActiveCues);
  const [inspectorWidth, setInspectorWidth]       = useState(() => loadUiLayout().inspectorWidth);
  const [inspectorDock, setInspectorDock]         = useState(() => loadUiLayout().inspectorDock);
  const [inspectorHeight, setInspectorHeight]     = useState(() => loadUiLayout().inspectorHeight);
  const [editorCueId, setEditorCueId]             = useState<string | null>(null);
  const [curveCueId, setCurveCueId]               = useState<string | null>(null);
  const [inspectorReload, setInspectorReload]     = useState(0);
  const [editorReload, setEditorReload]           = useState(0);
  const [showMode, setShowMode]                   = useState(false);
  const showModeRef = useRef(showMode);
  showModeRef.current = showMode;
  // Non-null while an unsaved-changes confirmation is pending; the function is
  // the action to run once the user chooses Save or Don't Save (Cancel just
  // clears this). Shared by window-close, New, Open and Import QLab so none
  // of them can silently discard edits.
  const [pendingUnsavedAction, setPendingUnsavedAction] = useState<(() => void) | null>(null);
  const [gotoOpen, setGotoOpen]                   = useState(false);
  const [outputSurfaceVisible, setOutputSurfaceVisible] = useState(false);
  const [loadError, setLoadError]                 = useState<string | null>(null);
  const [saveError, setSaveError]                 = useState<string | null>(null);
  const [collectReport, setCollectReport]         = useState<CollectReport | null>(null);
  const [importReport, setImportReport]           = useState<ImportReport | null>(null);
  const [recentFiles, setRecentFiles]             = useState<string[]>(loadRecentFiles);
  const [showAbout, setShowAbout]                 = useState(false);
  const [preflightOpen, setPreflightOpen]         = useState(false);
  const [logsOpen, setLogsOpen]                   = useState(false);
  const [showLogOpen, setShowLogOpen]             = useState(false);
  const [searchQuery, setSearchQuery]             = useState("");
  const [recoveryInfo, setRecoveryInfo]           = useState<RecoveryInfo | null>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  /** The QLab workspace the current show was imported from (Save As starts there). */
  const importedFromRef = useRef<string | null>(null);

  // Persist panel visibility + inspector width across launches.
  useEffect(() => {
    saveUiLayout({ showCueListTabs, inspectorOpen, showSearchBar, showActiveCues, inspectorWidth, inspectorDock, inspectorHeight });
  }, [showCueListTabs, inspectorOpen, showSearchBar, showActiveCues, inspectorWidth, inspectorDock, inspectorHeight]);

  // Drag-resize the bottom-docked inspector from its top edge.
  const handleInspectorHeightStart = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = inspectorHeight;
    const onMove = (ev: PointerEvent) => setInspectorHeight(clampInspectorHeight(startH + (startY - ev.clientY)));
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  // Drag-resize the inspector from its left edge (pointer capture keeps the
  // drag alive even when the cursor leaves the 5 px handle).
  const handleInspectorResizeStart = (e: React.PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const startX = e.clientX;
    const startWidth = inspectorWidth;
    const onMove = (ev: PointerEvent) =>
      setInspectorWidth(clampInspectorWidth(startWidth + (startX - ev.clientX)));
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  // Silent update check shortly after startup (production builds only, and
  // only while "Check for updates when Cued starts" is on in About).
  useEffect(() => {
    if (!import.meta.env.PROD || !CAN_CHECK_FOR_UPDATES || !IS_FIRST_WINDOW) return;
    if (!useUpdateStore.getState().autoCheck) return;
    const timer = window.setTimeout(() => {
      void useUpdateStore.getState().checkForUpdates({ silent: true });
    }, 5000);
    return () => window.clearTimeout(timer);
  }, []);

  // Apply data-theme whenever display prefs change
  useEffect(() => {
    const root = document.documentElement;
    const theme = displayPrefs.theme ?? "system";

    if (theme === "system") {
      const mq = window.matchMedia("(prefers-color-scheme: dark)");
      const apply = (dark: boolean) => {
        const effective = dark ? "dark" : "light";
        root.setAttribute("data-theme", effective);
        try { localStorage.setItem("wc_theme", effective); } catch { /* ignore */ }
      };
      apply(mq.matches);
      const handler = (e: MediaQueryListEvent) => apply(e.matches);
      mq.addEventListener("change", handler);
      return () => mq.removeEventListener("change", handler);
    } else {
      root.setAttribute("data-theme", theme);
      try { localStorage.setItem("wc_theme", theme); } catch { /* ignore */ }
    }
  }, [displayPrefs.theme]);

  // Bootstrap
  useEffect(() => {
    refreshCues();
    // Use getState() inside the .then() so we read the store at resolution time,
    // not at call time. This prevents a stale response from overwriting a
    // cue-lists-changed event that fired while the IPC was in flight.
    void getCueLists().then((lists) => {
      const store = useWorkspaceStore.getState();
      if (store.cueLists.length === 0 && lists.length > 0) {
        store.setCueLists(lists, lists[0].id);
      }
    }).catch(console.error);
    refreshWorkspaceInfo();
    void refreshValidation();
    void refreshHealth();
    void useWorkspaceStore.getState().refreshVideoOutputs();
    loadGeneralPrefs();
    loadDisplayPrefs();
    void getOutputWindowVisible().then(setOutputSurfaceVisible);

    const unlistenVisible = listen<boolean>("output-window-visible", (e) => {
      setOutputSurfaceVisible(e.payload);
    });
    return () => { void unlistenVisible.then((u) => u()).catch(console.error); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // One-time crash-recovery prompt: a snapshot left by a previous session means
  // it ended abnormally (crash / power loss) with unsaved work. Offer to restore.
  const recoveryPrompted = useRef(false);
  useEffect(() => {
    if (recoveryPrompted.current || !IS_FIRST_WINDOW) return;
    recoveryPrompted.current = true;
    void checkRecovery()
      .then((info) => { if (info) setRecoveryInfo(info); })
      .catch((err) => console.error("recovery check failed", err));
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const handleRecover = useCallback(async () => {
    setRecoveryInfo(null);
    try {
      await restoreRecovery();
      await refreshCues();
      await refreshWorkspaceInfo();
    } catch (err) {
      console.error("restore recovery failed", err);
      setLoadError(`Recovery failed: ${String(err)}`);
    }
  }, [refreshCues, refreshWorkspaceInfo]);

  const handleDiscardRecovery = useCallback(async () => {
    setRecoveryInfo(null);
    await discardRecovery().catch((err) => console.error("discard recovery failed", err));
  }, []);

  // -------------------------------------------------------------------------
  // Shared save helpers (used by FileMenu AND CloseConfirmDialog)
  // -------------------------------------------------------------------------

  /** Save to the existing path, or open Save As if no path is set yet.
   *  Returns true if the save completed, false if the user cancelled. */
  const handleSaveAs = useCallback(async (): Promise<boolean> => {
    // Start where the show lives: its current file's folder, or — for a
    // fresh QLab import — the folder the QLab workspace came from, so the
    // media paths save as short relative ones.
    const fileName = (workspaceInfo?.name ?? "Untitled") + ".cued";
    const near = workspaceInfo?.file_path ?? importedFromRef.current;
    const folder = near ? near.slice(0, Math.max(near.lastIndexOf("/"), near.lastIndexOf("\\")) + 1) : "";
    const path = await saveDialog({
      filters: [{ name: "Cued Workspace", extensions: ["cued"] }],
      defaultPath: folder + fileName,
    });
    if (typeof path !== "string") return false;
    const filePath = path.endsWith(".cued") ? path : path + ".cued";
    try {
      await saveWorkspace(filePath);
    } catch (err) {
      console.error(err);
      setSaveError(String(err));
      return false;
    }
    await refreshWorkspaceInfo();
    setRecentFiles(pushRecentFile(filePath));
    return true;
  }, [workspaceInfo, refreshWorkspaceInfo]);

  const handleSave = useCallback(async (): Promise<boolean> => {
    const path = workspaceInfo?.file_path;
    if (!path) return handleSaveAs();
    try {
      await saveWorkspace(path);
    } catch (err) {
      console.error(err);
      setSaveError(String(err));
      return false;
    }
    await refreshWorkspaceInfo();
    setRecentFiles(pushRecentFile(path));
    return true;
  }, [workspaceInfo, refreshWorkspaceInfo, handleSaveAs]);

  const openWorkspacePath = useCallback(async (path: string) => {
    const loaded = await loadWorkspace(path).then(() => true).catch((e) => {
      console.error(e);
      setLoadError(`Couldn't open ${path}: ${String(e)}`);
      return false;
    });
    // A file that didn't open stays off the Recent list.
    if (!loaded) return;
    // A received workspace must not be able to run programs unasked.
    await confirmScriptCues(path);
    setRecentFiles(pushRecentFile(path));
    setSearchQuery("");
    // General → "When workspace opens, start cue".
    await runWorkspaceHookCue(true);
  }, []);

  /** Run `action` now, or — if the current workspace has unsaved edits —
   *  prompt to save/discard/cancel first. `action` replaces or discards the
   *  current show, so it must never run silently past unsaved work. */
  const guardUnsaved = useCallback((action: () => void) => {
    // General → "Before workspace closes, start cue" runs once the close is
    // certain (after any save prompt), just before the show is replaced.
    const closeThen = () => void runWorkspaceHookCue(false).then(action);
    if (useWorkspaceStore.getState().workspaceInfo?.is_modified) {
      setPendingUnsavedAction(() => closeThen);
    } else {
      closeThen();
    }
  }, []);

  /** Open `path` as QLab does with a workspace already open: bring its
   *  window forward if it is open already; open it here if this window holds
   *  an empty, untouched workspace; otherwise in a new window. */
  const openWorkspaceSomewhere = useCallback(async (path: string) => {
    const open = await listOpenWorkspaces().catch(() => [] as OpenWorkspace[]);
    const same = (a: string | null) => !!a && a.replace(/\\/g, "/") === path.replace(/\\/g, "/");
    const already = open.find((w) => same(w.file_path));
    if (already) {
      await focusWorkspaceWindow(already.label).catch(console.error);
      return;
    }
    const info = useWorkspaceStore.getState().workspaceInfo;
    const pristine = !!info && !info.file_path && !info.is_modified
      && flattenCues(useWorkspaceStore.getState().cues).length === 0;
    if (pristine) {
      await openWorkspacePath(path);
      return;
    }
    try {
      // The new window finishes the open itself (Script-cue check, the
      // "on open" cue); Open Recent is this machine's list, kept here.
      await openWorkspaceInNewWindow(path);
      setRecentFiles(pushRecentFile(path));
    } catch (e) {
      console.error(e);
      setLoadError(`Couldn't open ${path}: ${String(e)}`);
    }
  }, [openWorkspacePath]);

  const handleOpen = useCallback(async () => {
    const path = await openDialog({
      multiple: false,
      filters: [{ name: "Cued Workspace", extensions: ["cued", "inkue", "wincue"] }],
    });
    if (typeof path === "string") void openWorkspaceSomewhere(path);
  }, [openWorkspaceSomewhere]);

  /** File → New: an empty workspace in a new window (QLab). */
  const handleNew = useCallback(() => {
    void newWorkspaceWindow().catch((e) => setLoadError(`Couldn't open a new workspace: ${String(e)}`));
  }, []);

  // A window opened for a file (File → Open with another show open) finishes
  // the open here, as opening in place does.
  const openRequestTaken = useRef(false);
  useEffect(() => {
    if (openRequestTaken.current || IS_FIRST_WINDOW) return;
    openRequestTaken.current = true;
    void takeWindowOpenRequest().then(async (path) => {
      if (!path) return;
      await refreshCues();
      await refreshWorkspaceInfo();
      await confirmScriptCues(path);
      setRecentFiles(pushRecentFile(path));
      await runWorkspaceHookCue(true);
    }).catch(console.error);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  // Open workspaces, for the Window menu (names and unsaved dots too).
  const [openWorkspaces, setOpenWorkspaces] = useState<OpenWorkspace[]>([]);
  const refreshOpenWorkspaces = useCallback(
    () => void listOpenWorkspaces().then(setOpenWorkspaces).catch(() => {}),
    [],
  );
  useEffect(() => {
    refreshOpenWorkspaces();
    const un = listen("workspaces-changed", refreshOpenWorkspaces);
    window.addEventListener("focus", refreshOpenWorkspaces);
    return () => { void un.then((u) => u()); window.removeEventListener("focus", refreshOpenWorkspaces); };
  }, [refreshOpenWorkspaces]);
  useEffect(refreshOpenWorkspaces, [workspaceInfo?.name, workspaceInfo?.is_modified, refreshOpenWorkspaces]);

  // The OS title bar (Windows / Linux) and the Window menu tell workspaces
  // apart by name.
  useEffect(() => {
    const name = workspaceInfo?.name || "Untitled";
    void getCurrentWindow().setTitle(`${name}${workspaceInfo?.is_modified ? " •" : ""} — Cued`).catch(() => {});
  }, [workspaceInfo?.name, workspaceInfo?.is_modified]);

  const handleImportQlab = useCallback(async () => {
    const path = await openDialog({
      multiple: false,
      filters: [{ name: "QLab Workspace", extensions: ["qlab5", "qlab4"] }],
    });
    if (typeof path !== "string") return;
    guardUnsaved(() => {
      void (async () => {
        try {
          // The import replaces the current show and is deliberately left
          // unsaved: media resolves against the QLab bundle folder, so
          // nothing is written into the user's QLab project. Save As is the
          // operator's next step.
          setImportReport(await importQlabWorkspace(path));
          importedFromRef.current = path;
          await confirmScriptCues(`qlab:${path}`);
          setSearchQuery("");
        } catch (err) {
          setLoadError(`QLab import failed: ${String(err)}`);
        }
      })();
    });
  }, [guardUnsaved]);

  // PowerPoint → one Video cue per slide, rendered by PowerPoint itself so
  // transitions and animations are kept. Appends to the current list.
  const [pptProgress, setPptProgress] = useState<{ done: number; total: number } | null>(null);
  // Load to Time dialog (opened from the cue's right-click menu).
  const [loadToTimeCue, setLoadToTimeCue] = useState<string | null>(null);
  useEffect(() => {
    const open = (e: Event) => setLoadToTimeCue((e as CustomEvent<{ cueId: string }>).detail.cueId);
    document.addEventListener("cued:load-to-time", open);
    return () => document.removeEventListener("cued:load-to-time", open);
  }, []);
  const handleImportPowerpoint = useCallback(async () => {
    if (!(await powerpointSupported().catch(() => false))) {
      setLoadError(
        "Importing PowerPoint with animations needs Microsoft PowerPoint, which runs on Windows and macOS. " +
          "On this computer, export the slides from PowerPoint or LibreOffice as images or video and add them as cues.",
      );
      return;
    }
    const path = await openDialog({
      multiple: false,
      filters: [{ name: "PowerPoint", extensions: ["pptx", "ppt", "pptm", "ppsx", "pps"] }],
    });
    if (typeof path !== "string") return;
    setPptProgress({ done: 0, total: 0 });
    const un = await listen<{ done: number; total: number }>("powerpoint-import-progress", (e) =>
      setPptProgress(e.payload),
    );
    try {
      await importPowerpoint(path);
      await refreshCues();
    } catch (err) {
      setLoadError(`PowerPoint import failed: ${String(err)}`);
    } finally {
      un();
      setPptProgress(null);
    }
  }, [refreshCues]);

  const handleCollectAndSave = useCallback(async () => {
    const dir = await openDialog({ directory: true });
    if (typeof dir !== "string") return;
    try {
      const report = await collectAndSave(dir);
      setCollectReport(report);
    } catch (err) {
      setLoadError(`Collect and Save failed: ${String(err)}`);
    }
  }, []);

  // -------------------------------------------------------------------------
  // Close-request interception
  // -------------------------------------------------------------------------

  // On Linux, GNOME/Mutter may restore a previous maximised *or* fullscreen state
  // from the session — overriding tauri.conf.json ("maximized": false,
  // "fullscreen": false) — and it applies that state *after* the window is mapped.
  // Normalise the window on mount and once more on the next tick so we reliably win
  // that race and always start at the configured 1280×800 size.
  useEffect(() => {
    const normalize = () => {
      const win = getCurrentWindow();
      void win.setFullscreen(false).catch(() => {});
      void win.unmaximize().catch(() => {});
    };
    normalize();
    const id = setTimeout(normalize, 150);
    return () => clearTimeout(id);
  }, []);

  useEffect(() => {
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;

    win.onCloseRequested((event) => {
      const isModified = useWorkspaceStore.getState().workspaceInfo?.is_modified;
      const hasCloseCue = !!useWorkspaceStore.getState().generalPrefs.start_cue_on_close?.trim();
      // destroy() force-closes without re-triggering onCloseRequested.
      const closeNow = () =>
        void runWorkspaceHookCue(false).finally(() => void getCurrentWindow().destroy());
      if (isModified) {
        event.preventDefault();
        setPendingUnsavedAction(() => closeNow);
      } else if (hasCloseCue) {
        event.preventDefault();
        closeNow();
      }
      // Not modified and no close cue → close proceeds normally.
    }).then((u) => { unlisten = u; });

    return () => unlisten?.();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const confirmSaveThenContinue = async () => {
    const action = pendingUnsavedAction;
    setPendingUnsavedAction(null);
    const saved = await handleSave();
    // If the user cancelled the Save As dialog, or the save failed
    // (handleSave already surfaced the error), abandon the pending action
    // instead of discarding their edits.
    if (saved) action?.();
  };

  const confirmDiscardThenContinue = () => {
    const action = pendingUnsavedAction;
    setPendingUnsavedAction(null);
    action?.();
  };

  const cancelPendingUnsavedAction = () => setPendingUnsavedAction(null);

  // -------------------------------------------------------------------------
  // Misc
  // -------------------------------------------------------------------------

  const handleLoadError = useCallback((_cueId: string, error: string) => {
    setLoadError(`Couldn't load a cue's media file: ${error}`);
  }, []);

  useTauriEvents({ onLoadError: handleLoadError });

  const handleRefresh = useCallback(async () => {
    await refreshCues();
  }, [refreshCues]);

  const highlightRelated = useViewPrefsStore((s) => s.highlightRelated);
  const layout = useViewPrefsStore((s) => s.layout);
  const blackoutDesktops = useViewPrefsStore((s) => s.blackoutDesktops);
  const alwaysAudition = useAlwaysAuditionStore((s) => s.on);
  // Keep the black windows in step with the setting, and re-check when Cued
  // comes back to the front (a screen plugged in, the window moved screens).
  useEffect(() => {
    const apply = () => { void setDesktopBlackout(blackoutDesktops).catch(console.error); };
    apply();
    if (!blackoutDesktops) return;
    window.addEventListener("focus", apply);
    return () => window.removeEventListener("focus", apply);
  }, [blackoutDesktops]);
  const setLayout = useViewPrefsStore((s) => s.setLayout);
  const setHighlightRelated = useViewPrefsStore((s) => s.setHighlightRelated);
  const overridePanelOpen = useOverrideStore((s) => s.panelOpen);
  const setOverridePanelOpen = useOverrideStore((s) => s.setPanelOpen);
  useEffect(() => { void useOverrideStore.getState().load(); }, []);

  useKeyboardShortcuts(
    handleRefresh,
    () => void openPreferencesWindow(),
    () => void handleSave(),
    () => void handleOpen(),
    () => setInspectorOpen((v) => !v),
    () => setGotoOpen(true),
    () => void handleToggleSurface(),
    () => setShowMode((v) => !v),
    () => handleToggleSearch(),
    () => showModeRef.current,
  );

  const selectedCue = findCueRecursive(cues, selectedCueId) ?? null;

  const handleToggleSurface = async () => {
    await toggleOutputWindow().catch(console.error);
    // outputSurfaceVisible is driven by the "output-window-visible" event from Rust
  };

  // Show/hide the search bar. Showing it focuses the input; hiding clears the
  // query so the cue list reappears without a lingering filter.
  const handleToggleSearch = () => {
    if (showSearchBar) {
      setSearchQuery("");
      setShowSearchBar(false);
    } else {
      setShowSearchBar(true);
      requestAnimationFrame(() => searchInputRef.current?.focus());
    }
  };

  const handleAddAudio = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("audio", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddStop = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("stop", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddVideo = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("video", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddImage = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("image", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddWait = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("wait", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddGroup = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("group", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddOsc = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("osc", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddFade = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("fade", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddDevamp = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("devamp", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddMidi = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("midi", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddMemo = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("memo", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  /** Add a cue of `type` after the selection (types with no setup dialog). */
  const addAfterSelection = async (type: CueType) => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue(type, idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddMidiFile = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("midi_file", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddLight = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("light", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddMic = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("mic", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddTimecode = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("timecode", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddText = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("text", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddCamera = async () => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue("camera", idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const handleAddCommand = async (cueType: CueType) => {
    const { selectedCueId, cues } = useWorkspaceStore.getState();
    const idx = cues.findIndex((c) => c.id === selectedCueId);
    await addCue(cueType, idx >= 0 ? idx + 1 : -1).catch(console.error);
    await refreshCues();
  };

  const dispatchCueDrag = (cueType: CueType, e: React.MouseEvent) => {
    if (e.button !== 0) return;
    document.dispatchEvent(
      new CustomEvent("cued:cue-drag-start", {
        detail: { cueType, startX: e.clientX, startY: e.clientY },
      }),
    );
  };
  // Everything the Add cue palette offers, grouped by what the cue does.
  const addCueItems: AddCueItem[] = [
    { type: "audio", label: "Audio", hint: "Play a sound file", group: "Media", keywords: "sound music wav mp3", shortcut: "Ctrl+N", onAdd: handleAddAudio },
    { type: "video", label: "Video", hint: "Play a movie on a screen", group: "Media", keywords: "movie film mp4", onAdd: handleAddVideo },
    { type: "image", label: "Image", hint: "Show a still picture", group: "Media", keywords: "picture photo still png jpg", onAdd: handleAddImage },
    { type: "text", label: "Text", hint: "Put words on a screen", group: "Media", keywords: "title caption surtitle", onAdd: handleAddText },
    { type: "camera", label: "Camera", hint: "Show a live camera", group: "Media", keywords: "cam live feed webcam", onAdd: handleAddCamera },
    { type: "mic", label: "Mic", hint: "Route a live input", group: "Media", keywords: "microphone input live", onAdd: handleAddMic },
    { type: "group", label: "Group", hint: "Hold cues together", group: "Control", keywords: "folder playlist random", onAdd: handleAddGroup },
    { type: "wait", label: "Wait", hint: "Pause the sequence", group: "Control", keywords: "delay", onAdd: handleAddWait },
    { type: "fade", label: "Fade", hint: "Fade level or picture", group: "Control", keywords: "volume opacity crossfade", onAdd: handleAddFade },
    { type: "stop", label: "Stop", hint: "Stop other cues", group: "Control", keywords: "end kill", onAdd: handleAddStop },
    { type: "devamp", label: "Devamp", hint: "Leave a vamp or loop", group: "Control", keywords: "loop slice release", onAdd: handleAddDevamp },
    { type: "memo", label: "Memo", hint: "A note in the list", group: "Control", keywords: "note comment", onAdd: handleAddMemo },
    { type: "light", label: "Light", hint: "Set DMX lighting levels", group: "Show control", keywords: "dmx lighting artnet sacn", onAdd: handleAddLight },
    { type: "midi", label: "MIDI", hint: "Send a MIDI or MSC message", group: "Show control", keywords: "note cc msc sysex", onAdd: handleAddMidi },
    { type: "midi_file", label: "MIDI File", hint: "Play a .mid file", group: "Show control", keywords: "smf sequence", onAdd: handleAddMidiFile },
    { type: "osc", label: "Network", hint: "Send OSC or UDP", group: "Show control", keywords: "osc udp network", onAdd: handleAddOsc },
    { type: "timecode", label: "Timecode", hint: "Generate LTC or MTC", group: "Show control", keywords: "tc ltc mtc smpte", onAdd: handleAddTimecode },
    { type: "powerpoint", label: "PowerPoint", hint: "Next / go to slide in PowerPoint", group: "Show control", keywords: "ppt pptx slides keynote presentation", onAdd: () => void addAfterSelection("powerpoint") },
    { type: "script", label: "Script", hint: "Run a program or script", group: "Show control", keywords: "shell command applescript", onAdd: () => void addAfterSelection("script") },
    ...COMMAND_CUE_TYPES.map(({ type, label, hint }) => ({
      type, label, hint, group: "Cues that act on cues" as const, keywords: "command",
      onAdd: () => void handleAddCommand(type),
    })),
  ];

  // ── System menu bar (macOS menu bar / the window's menu bar elsewhere) ──
  const editSection = useNativeMenuStore((s) => s.sections.Edit ?? []);
  const actionSection = useNativeMenuStore((s) => s.sections.Action ?? []);
  const hasSelectionForMenu = useWorkspaceStore((s) => s.selectedCueId !== null);
  const [shortcutsOpen, setShortcutsOpen] = useState(false);
  const [statusOpen, setStatusOpen] = useState(false);
  /** Select a cue and bring the Inspector up on it (footer, Workspace Status). */
  const revealCue = useCallback((id: string) => {
    const st = useWorkspaceStore.getState();
    st.setSelectedCueIds([id]);
    st.setSelectedCueId(id);
    setInspectorOpen(true);
  }, []);
  // Edit's Undo / Redo availability is asked for when the workspace changes
  // (there is no "menu opened" signal from a native menu).
  const cuesForMenu = useWorkspaceStore((s) => s.cues);
  useEffect(() => { document.dispatchEvent(new Event("cued:menu-refresh")); }, [cuesForMenu]);

  const fromSection = (section: string, items: MenuBarItem[], rename: Record<string, string> = {}): NativeMenuEntry[] =>
    items.map((i) =>
      i.type === "separator"
        ? { kind: "separator" as const }
        : i.checked !== undefined
          ? { kind: "check" as const, id: `${section}::${i.label}`, label: rename[i.label] ?? i.label, checked: i.checked, enabled: !i.disabled }
          : { kind: "item" as const, id: `${section}::${i.label}`, label: rename[i.label] ?? i.label, enabled: !i.disabled },
    );
  const cueGroups = ["Media", "Control", "Show control", "Cues that act on cues"];
  const sep = { kind: "separator" as const };
  const item = (id: string, label: string, enabled = true): NativeMenuEntry => ({ kind: "item", id, label, enabled });
  const check = (id: string, label: string, checked: boolean): NativeMenuEntry => ({ kind: "check", id, label, checked });
  const menus: NativeTopMenu[] = [
    ...(IS_MAC
      ? [{
          label: "Cued",
          items: [
            item("app.about", "About Cued"),
            ...(CAN_CHECK_FOR_UPDATES ? [item("app.updates", "Check for Updates…")] : []),
            sep,
            item("app.preferences", "Settings…"),
            sep,
            { kind: "predefined" as const, name: "services" as const },
            sep,
            { kind: "predefined" as const, name: "hide" as const },
            { kind: "predefined" as const, name: "hide_others" as const },
            { kind: "predefined" as const, name: "show_all" as const },
            sep,
            { kind: "item" as const, id: "app.quit", label: "Quit Cued", accelerator: "CmdOrCtrl+Q" },
          ],
        }]
      : []),
    {
      label: "File",
      items: [
        item("file.new", "New Workspace"),
        item("file.open", "Open…"),
        {
          kind: "submenu",
          label: "Open Recent",
          items: recentFiles.length
            ? [
                ...recentFiles.map((p, i) => item(`recent.${i}`, p.split(/[\\/]/).pop() ?? p)),
                sep,
                // QLab 5.6's Launcher: reveal a recent workspace's file.
                {
                  kind: "submenu" as const,
                  label: REVEAL_LABEL,
                  items: recentFiles.map((p, i) => item(`recent.reveal.${i}`, p.split(/[\\/]/).pop() ?? p)),
                },
                sep,
                item("recent.clear", "Clear Menu"),
              ]
            : [item("recent.none", "No Recent Workspaces", false)],
        },
        sep,
        item("file.close", "Close Workspace"),
        sep,
        item("file.save", "Save"),
        item("file.saveAs", "Save As…"),
        item("file.collect", "Collect and Save…"),
        sep,
        item("file.importQlab", "Import QLab Workspace… (Beta)"),
        item("file.importPpt", "Import PowerPoint…"),
        sep,
        item("file.check", "Check Workspace…"),
        item("file.logs", "Show Logs…"),
        ...(IS_MAC
          ? []
          : [sep, item("app.preferences", "Preferences…"), sep, item("app.quit", "Exit")]),
      ],
    },
    {
      label: "Edit",
      items: IS_MAC
        ? [
            // macOS: the standard text items, so ⌘Z / ⌘C / ⌘V / ⌘A keep
            // working in text fields; the cue versions follow, named apart.
            { kind: "predefined", name: "undo" },
            { kind: "predefined", name: "redo" },
            sep,
            { kind: "predefined", name: "cut" },
            { kind: "predefined", name: "copy" },
            { kind: "predefined", name: "paste" },
            { kind: "predefined", name: "select_all" },
            sep,
            ...fromSection("Edit", editSection, MAC_CUE_LABELS),
            sep,
            item("edit.find", "Find…"),
          ]
        : [...fromSection("Edit", editSection), sep, item("edit.find", "Find…")],
    },
    {
      label: "Cues",
      items: cueGroups.flatMap((g, gi) => [
        ...(gi > 0 ? [sep] : []),
        ...addCueItems
          .filter((c) => c.group === g)
          .map((c) => item(`cue.${c.type}`, `New ${c.label} Cue`)),
      ]),
    },
    {
      label: "Tools",
      items: [
        item("tools.loadToTime", "Load to Time…", hasSelectionForMenu),
        sep,
        ...fromSection("Action", actionSection),
        sep,
        check("tools.highlightRelated", "Highlight Related Cues", highlightRelated),
        check("tools.alwaysAudition", "Always Audition", alwaysAudition),
      ],
    },
    {
      label: "View",
      items: [
        check("view.edit", "Edit Mode", !showMode),
        check("view.show", "Show Mode", showMode),
        sep,
        check("view.inspector", "Inspector", inspectorOpen),
        check("view.inspectorRight", "Inspector on the Right", inspectorDock === "right"),
        check("view.tabs", "Cue List Tabs", showCueListTabs),
        check("view.active", "Active Cues Strip (Classic Layout)", showActiveCues),
        check("view.search", "Search Bar", showSearchBar),
        check("view.classic", "Classic Layout", layout === "classic"),
        check("view.blackout", "Black Out Desktop Backgrounds", blackoutDesktops),
        sep,
        item("view.playheadNext", "Move Playhead to Next Cue"),
        item("view.playheadPrev", "Move Playhead to Previous Cue"),
        item("view.playheadToSel", "Move Playhead to Selected Cue", hasSelectionForMenu),
        sep,
        check("view.surface", "Output Surface", outputSurfaceVisible),
      ],
    },
    {
      label: "Window",
      items: [
        { kind: "predefined", name: "minimize" },
        { kind: "predefined", name: "maximize" },
        ...(IS_MAC ? [{ kind: "predefined" as const, name: "fullscreen" as const }] : []),
        sep,
        item("window.mixer", "Mixer"),
        item("window.osc", "OSC Monitor"),
        item("window.lighting", "Lighting"),
        item("window.status", "Workspace Status"),
        check("window.overrides", "Override Controls", overridePanelOpen),
        item("window.showlog", "Show Log"),
        item("window.logs", "Logs"),
        // The open workspaces: tick on this window's.
        ...(openWorkspaces.length > 1
          ? [sep, ...openWorkspaces.map((w) => check(
              `workspace.${w.number}`,
              `${w.name || "Untitled"}${w.modified ? " •" : ""}`,
              w.label === WINDOW_LABEL,
            ))]
          : []),
        ...(IS_MAC ? [sep, { kind: "predefined" as const, name: "bring_all_to_front" as const }] : []),
      ],
    },
    {
      label: "Help",
      items: [
        item("help.guide", "Cued Help"),
        item("help.shortcuts", "Keyboard Shortcuts"),
        item("help.releases", "Release Notes"),
        item("help.issue", "Report a Problem…"),
        ...(IS_MAC
          ? []
          : [
              sep,
              ...(CAN_CHECK_FOR_UPDATES ? [item("app.updates", "Check for Updates…")] : []),
              item("app.about", "About Cued"),
            ]),
      ],
    },
  ];

  const menuActions: Record<string, () => void> = {
    "app.about": () => setShowAbout(true),
    "app.updates": () => { setShowAbout(true); void useUpdateStore.getState().checkForUpdates(); },
    "app.preferences": () => void openPreferencesWindow(),
    "app.quit": () => void closeAllWorkspaceWindows().catch(() => void getCurrentWindow().close()),
    "file.new": () => void handleNew(),
    "file.open": () => void handleOpen(),
    // Through the normal close path: the unsaved prompt and "before close" cue.
    "file.close": () => void getCurrentWindow().close(),
    "recent.clear": () => { setRecentFiles([]); try { localStorage.removeItem(RECENT_FILES_KEY); } catch { /* ignore */ } },
    "file.save": () => void handleSave(),
    "file.saveAs": () => void handleSaveAs(),
    "file.collect": () => void handleCollectAndSave(),
    "file.importQlab": () => void handleImportQlab(),
    "file.importPpt": () => void handleImportPowerpoint(),
    "file.check": () => setPreflightOpen(true),
    "file.logs": () => setLogsOpen(true),
    "edit.find": () => { if (!showSearchBar) handleToggleSearch(); else searchInputRef.current?.focus(); },
    "tools.loadToTime": () => {
      const id = useWorkspaceStore.getState().selectedCueId;
      if (id) document.dispatchEvent(new CustomEvent("cued:load-to-time", { detail: { cueId: id } }));
    },
    "tools.highlightRelated": () => setHighlightRelated(!highlightRelated),
    "tools.alwaysAudition": () => void useAlwaysAuditionStore.getState().set(!alwaysAudition),
    "view.edit": () => setShowMode(false),
    "view.show": () => setShowMode(true),
    "view.inspector": () => setInspectorOpen((v) => !v),
    "view.inspectorRight": () => setInspectorDock((d) => (d === "right" ? "bottom" : "right")),
    "view.tabs": () => setShowCueListTabs((v) => !v),
    "view.active": () => setShowActiveCues((v) => !v),
    "view.search": handleToggleSearch,
    "view.classic": () => setLayout(layout === "classic" ? "modern" : "classic"),
    "view.blackout": () => useViewPrefsStore.getState().setBlackoutDesktops(!blackoutDesktops),
    "view.playheadNext": () => void stepPlayhead(1).then(handleRefresh),
    "view.playheadPrev": () => void stepPlayhead(-1).then(handleRefresh),
    "view.playheadToSel": () => void movePlayheadToSelection(handleRefresh),
    "view.surface": () => void handleToggleSurface(),
    "window.mixer": () => void openMixerWindow().catch(console.error),
    "window.osc": () => document.dispatchEvent(new Event("cued:toggle-osc-monitor")),
    "window.lighting": () => document.dispatchEvent(new Event("cued:toggle-lighting")),
    "window.overrides": () => setOverridePanelOpen(!overridePanelOpen),
    "window.logs": () => setLogsOpen(true),
    "window.showlog": () => setShowLogOpen(true),
    "help.guide": () => void openExternalUrl("https://github.com/allaccessstudio/cued#readme"),
    "help.releases": () => void openExternalUrl("https://github.com/allaccessstudio/cued/releases"),
    "help.issue": () => void openExternalUrl("https://github.com/allaccessstudio/cued/issues/new"),
    "help.shortcuts": () => setShortcutsOpen(true),
    "window.status": () => setStatusOpen(true),
  };
  recentFiles.forEach((p, i) => { menuActions[`recent.${i}`] = () => void openWorkspaceSomewhere(p); });
  recentFiles.forEach((p, i) => {
    menuActions[`recent.reveal.${i}`] = () => void revealInFileManager(p).catch((e) => console.warn("reveal failed", e));
  });
  openWorkspaces.forEach((w) => { menuActions[`workspace.${w.number}`] = () => void focusWorkspaceWindow(w.label); });
  addCueItems.forEach((c) => { menuActions[`cue.${c.type}`] = () => c.onAdd(); });
  for (const [section, items] of [["Edit", editSection], ["Action", actionSection]] as const) {
    for (const i of items) {
      if (i.type === "item") menuActions[`${section}::${i.label}`] = () => clickSectionItem(section, i.label);
    }
  }
  useNativeMenu(menus, menuActions);



  const titleBarName = workspaceInfo
    ? `${workspaceInfo.name}${workspaceInfo.is_modified ? " •" : ""}`
    : "Cued";

  return (
    <div
      style={{
        display: "flex", flexDirection: "column", height: "100vh",
        background: "var(--wc-bg-app)", color: "var(--wc-text)",
        fontFamily: "'Segoe UI', system-ui, -apple-system, BlinkMacSystemFont, sans-serif",
        overflow: "hidden",
      }}
      onContextMenu={(e) => e.preventDefault()}
    >
      {/* Save failure toast */}
      {saveError && (
        <div
          style={{
            position: "fixed", bottom: 20, left: "50%", transform: "translateX(-50%)",
            zIndex: 99999, background: "#7f1d1d", border: "1px solid #ef4444",
            borderRadius: 8, padding: "10px 16px", maxWidth: 520,
            display: "flex", alignItems: "flex-start", gap: 12,
            boxShadow: "0 8px 24px rgba(0,0,0,0.8)",
          }}
        >
          <span style={{ color: "#fca5a5", fontSize: 13, flex: 1 }}>
            <strong style={{ color: "#fecaca" }}>Save failed — the workspace was not written.</strong>
            <br />
            <span style={{ opacity: 0.85, fontFamily: "monospace", fontSize: 11 }}>{saveError}</span>
          </span>
          <button
            onClick={() => setSaveError(null)}
            aria-label="Dismiss"
            style={{
              background: "transparent", border: "none", color: "#fca5a5",
              cursor: "pointer", fontSize: 16, padding: 0, lineHeight: 1, flexShrink: 0,
            }}
          >
            ✕
          </button>
        </div>
      )}

      {loadToTimeCue && (() => {
        const c = flattenCues(useWorkspaceStore.getState().cues).find((x) => x.id === loadToTimeCue);
        return c ? (
          <LoadToTimeDialog
            cueId={c.id}
            cueName={`${c.number ? c.number + " " : ""}${c.name}`}
            durationMs={c.duration_ms ?? null}
            onClose={() => setLoadToTimeCue(null)}
            onDone={() => void refreshCues()}
          />
        ) : null;
      })()}

      {/* PowerPoint import progress */}
      {pptProgress && (
        <div
          role="status"
          style={{
            position: "fixed", bottom: 104, left: "50%", transform: "translateX(-50%)",
            zIndex: 99998, background: "var(--wc-bg-surface)", border: "1px solid var(--wc-border-strong)",
            borderRadius: 10, padding: "10px 16px", minWidth: 320, boxShadow: "var(--wc-shadow-pop)",
            color: "var(--wc-text)", fontSize: 13,
          }}
        >
          {pptProgress.total === 0
            ? "Opening the presentation in PowerPoint…"
            : `PowerPoint is rendering slide ${Math.min(pptProgress.done + 1, pptProgress.total)} of ${pptProgress.total}…`}
          <div style={{ height: 4, borderRadius: 2, background: "var(--wc-border)", marginTop: 8, overflow: "hidden" }}>
            <div
              style={{
                height: "100%", background: "var(--wc-accent)",
                width: pptProgress.total ? `${(pptProgress.done / pptProgress.total) * 100}%` : "8%",
                transition: "width 0.3s",
              }}
            />
          </div>
        </div>
      )}

      <TransportNotice />

      {/* Error toast (file loads, imports) */}
      {loadError && (
        <div
          style={{
            position: "fixed", bottom: 20, left: "50%", transform: "translateX(-50%)",
            zIndex: 99999, background: "#7f1d1d", border: "1px solid #ef4444",
            borderRadius: 8, padding: "10px 16px", maxWidth: 520,
            display: "flex", alignItems: "flex-start", gap: 12,
            boxShadow: "0 8px 24px rgba(0,0,0,0.8)",
          }}
        >
          <span role="alert" style={{ color: "#fecaca", fontSize: 13, flex: 1, lineHeight: 1.45 }}>
            {loadError}
          </span>
          <button
            onClick={() => setLoadError(null)}
            aria-label="Dismiss"
            style={{
              background: "transparent", border: "none", color: "#fca5a5",
              cursor: "pointer", fontSize: 16, padding: 0, lineHeight: 1, flexShrink: 0,
            }}
          >
            ✕
          </button>
        </div>
      )}

      {/* Goto cue dialog */}
      {gotoOpen && (
        <GotoDialog onClose={() => setGotoOpen(false)} onRefresh={handleRefresh} />
      )}

      {/* Unsaved-changes dialog — shared by window-close, New, Open, Import QLab */}
      {pendingUnsavedAction && (
        <CloseConfirmDialog
          onSave={() => void confirmSaveThenContinue()}
          onDiscard={confirmDiscardThenContinue}
          onCancel={cancelPendingUnsavedAction}
        />
      )}

      {/* Collect & Save result dialog */}
      {importReport && (
        <QlabImportDialog report={importReport} onClose={() => setImportReport(null)} />
      )}
      {collectReport && (
        <CollectResultDialog
          report={collectReport}
          onClose={() => setCollectReport(null)}
        />
      )}

      {/* Crash-recovery dialog */}
      {recoveryInfo && (
        <RecoveryDialog
          info={recoveryInfo}
          onRecover={() => void handleRecover()}
          onDiscard={() => void handleDiscardRecovery()}
        />
      )}

      {/* About dialog */}
      {showAbout && <AboutDialog onClose={() => setShowAbout(false)} />}
      <UpdateDialog />
      {preflightOpen && <PreflightModal onClose={() => setPreflightOpen(false)} />}
      {logsOpen && <LogViewerModal onClose={() => setLogsOpen(false)} />}
      {showLogOpen && <ShowLogModal onClose={() => setShowLogOpen(false)} />}
      {shortcutsOpen && <ShortcutsDialog onClose={() => setShortcutsOpen(false)} />}
      {statusOpen && (
        <WorkspaceStatusDialog
          onClose={() => setStatusOpen(false)}
          onRevealCue={revealCue}
          onOpenPreferences={() => void openPreferencesWindow()}
          onOpenOverrides={() => setOverridePanelOpen(true)}
          onCheckWorkspace={() => setPreflightOpen(true)}
        />
      )}

      {/* Header — one row: window controls and menus, the draggable workspace
          title (flex: 1, never squeezed below 120 px so the window stays
          grabbable), then cue creation and the Inspector toggle. The old second
          row of seventeen "+ type" buttons is now the Add cue palette. No
          drag-region on the row itself so menus/buttons keep working on
          Linux/WebKitGTK. */}
      <header className="cued-header">
        {IS_MAC && <WindowControls />}
        {/* Edit / Action render nothing themselves now: their items go to the
            system menu bar (useNativeMenu); they stay mounted for their dialogs. */}
        <EditMenu onRefresh={handleRefresh} />
        <ActionMenu onDone={handleRefresh} />

        {/* Drag region: app name + workspace name */}
        <div
          data-tauri-drag-region
          style={{ flex: 1, minWidth: 120, display: "flex", alignItems: "center", gap: 8, overflow: "hidden" }}
        >
          <div data-tauri-drag-region style={{ flexShrink: 0, pointerEvents: "none", display: "flex" }}>
            <CuedMark size={18} />
          </div>
          <span
            data-tauri-drag-region
            style={{ fontWeight: 700, fontSize: 13, color: "var(--wc-text-bright)", flexShrink: 0, letterSpacing: "-0.01em" }}
          >
            Cued
          </span>
          <span
            data-tauri-drag-region
            style={{ fontSize: 12, color: "var(--wc-text-muted)", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
          >
            {titleBarName}
          </span>
          {brokenCueIds.size > 0 && (
            <button
              onClick={() => setPreflightOpen(true)}
              title="Some cues have problems — click to check"
              style={{
                flexShrink: 0, display: "flex", alignItems: "center", gap: 4,
                background: "rgba(239,68,68,0.15)", border: "1px solid rgba(239,68,68,0.5)",
                borderRadius: 5, color: "#ef4444", cursor: "pointer",
                fontSize: 11, padding: "2px 8px",
              }}
            >
              ⚠ {brokenCueIds.size}
            </button>
          )}
        </div>

        {layout === "modern" && (
          <>
            <WallClock />
            <PanicButton onDone={handleRefresh} />
          </>
        )}
        <SyncPill />
      </header>

      {/* Runtime health banner (device/network faults) */}
      <HealthBanner />
      <OverridesBanner />
      <AlwaysAuditionBanner />
      <RecordBanner onRefresh={handleRefresh} />
      <OverridesPanel />

      {layout === "classic" ? (
        /* Standby: GO + the cue standing by — always visible, Show Mode included */
        <TransportBar
          onRefresh={handleRefresh}
          toolbar={showMode ? null : <CueToolbar items={addCueItems} onDragStart={(t, e) => dispatchCueDrag(t, e)} />}
        />
      ) : (
        !showMode && (
          <div className="cued-toolbar-row">
            <CueToolbar items={addCueItems} onDragStart={(t, e) => dispatchCueDrag(t, e)} />
          </div>
        )
      )}

      {/* Modern layout: the Standby sidebar (GO, standby, active cues) on the left */}
      <div style={{ display: "flex", flex: 1, minHeight: 0, overflow: "hidden" }}>
      {layout === "modern" && <TransportBar onRefresh={handleRefresh} layout="sidebar" />}

      {/* Main area — the inspector docks under the list (default) or at the right */}
      <div style={{ display: "flex", flexDirection: inspectorDock === "bottom" ? "column" : "row", flex: 1, minWidth: 0, overflow: "hidden" }}>
        {showMode ? (
          <ShowModeView onRefresh={handleRefresh} />
        ) : (
          <>
            <div style={{ flex: 1, minWidth: 0, minHeight: 0, overflow: "hidden", display: "flex", flexDirection: "column" }}>
              {showCueListTabs && <CueListTabs onRefresh={handleRefresh} />}
              {showActiveCues && layout === "classic" && <ActiveCuesView />}

              {searchQuery.trim() ? (
                <SearchResults
                  query={searchQuery.trim()}
                  allCues={cues}
                  onSelect={(id) => {
                    useWorkspaceStore.getState().setSelectedCueId(id);
                    setInspectorOpen(true);
                    setSearchQuery("");
                  }}
                />
              ) : (
                (() => {
                  const activeList = cueLists.find((l) => l.id === activeCueListId);
                  if (activeList?.mode === "cart") {
                    return <CartView onRefresh={handleRefresh} />;
                  }
                  return (
                    <CueListView
                      onCueDoubleClick={(cue: CueSummary) => {
                        useWorkspaceStore.getState().setSelectedCueId(cue.id);
                        setInspectorOpen(true);
                      }}
                      onRefresh={handleRefresh}
                    />
                  );
                })()
              )}

              {/* Curve editor dock — fade shapes for the opened Fade Cue */}
              {curveCueId && (
                <CurveEditorDock
                  cueId={curveCueId}
                  onClose={() => setCurveCueId(null)}
                  onSaved={() => {
                    void handleRefresh();
                    setInspectorReload((n) => n + 1);
                  }}
                  reloadToken={editorReload}
                />
              )}

              {/* Clip editor dock — trim + slices for the opened cue */}
              {editorCueId && (
                <ClipEditorDock
                  cueId={editorCueId}
                  onClose={() => setEditorCueId(null)}
                  onSaved={() => {
                    void handleRefresh();
                    setInspectorReload((n) => n + 1);
                  }}
                  reloadToken={editorReload}
                />
              )}

              {/* Search bar — anchored at the bottom of the cue list */}
              {showSearchBar && (
                <div style={{ padding: "4px 8px", borderTop: "1px solid var(--wc-border)", flexShrink: 0 }}>
                  <input
                    ref={searchInputRef}
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    onKeyDown={(e) => { if (e.key === "Escape") setSearchQuery(""); }}
                    placeholder="Search cues…"
                    style={{
                      width: "100%", boxSizing: "border-box",
                      background: searchQuery ? "var(--wc-bg-surface)" : "transparent",
                      border: searchQuery ? "1px solid var(--wc-accent)" : "1px solid transparent",
                      borderRadius: 4, color: "var(--wc-text)", fontSize: 12,
                      padding: "4px 8px", outline: "none",
                      transition: "border-color 0.15s, background 0.15s",
                    }}
                  />
                </div>
              )}
            </div>
            {inspectorOpen && (
              <div
                style={
                  inspectorDock === "bottom"
                    ? {
                        height: inspectorHeight, position: "relative",
                        borderTop: "1px solid var(--wc-border)",
                        overflow: "hidden", display: "flex", flexDirection: "column", flexShrink: 0,
                      }
                    : {
                        width: inspectorWidth, position: "relative",
                        borderLeft: "1px solid var(--wc-border)",
                        overflow: "hidden", display: "flex", flexDirection: "column", flexShrink: 0,
                      }
                }
              >
                <div
                  onPointerDown={inspectorDock === "bottom" ? handleInspectorHeightStart : handleInspectorResizeStart}
                  title="Drag to resize"
                  style={
                    inspectorDock === "bottom"
                      ? { position: "absolute", left: 0, right: 0, top: 0, height: 5, cursor: "ns-resize", zIndex: 2 }
                      : { position: "absolute", left: 0, top: 0, bottom: 0, width: 5, cursor: "ew-resize", zIndex: 2 }
                  }
                />
                <InspectorPanel
                  selectedCue={selectedCue}
                  selectedCueIds={selectedCueIds}
                  onRefresh={handleRefresh}
                  onOpenEditor={(id) => setEditorCueId(id)}
                  onOpenCurveEditor={(id) => setCurveCueId(id)}
                  reloadToken={inspectorReload}
                  onCueSaved={() => setEditorReload((n) => n + 1)}
                  docked={inspectorDock}
                />
              </div>
            )}
          </>
        )}
      </div>
      </div>

      <Footer
        showMode={showMode}
        onShowMode={setShowMode}
        inspectorOpen={inspectorOpen}
        onToggleInspector={() => setInspectorOpen((v) => !v)}
        onPreferences={() => void openPreferencesWindow()}
        onRevealCue={revealCue}
      />
    </div>
  );
}


