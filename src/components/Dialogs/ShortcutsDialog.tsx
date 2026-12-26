// Help → Keyboard Shortcuts: every key the main window answers to (the
// handling itself is in hooks/useKeyboardShortcuts.ts and the Edit menu).

const IS_MAC = typeof navigator !== "undefined" && /mac/i.test(navigator.platform);
const MOD = IS_MAC ? "⌘" : "Ctrl+";
const ALT = IS_MAC ? "⌥" : "Alt+";

const GROUPS: { title: string; keys: [string, string][] }[] = [
  {
    title: "Running the show",
    keys: [
      ["Space", "GO"],
      ["Esc", "Stop all (with the panic fade)"],
      ["Esc Esc", "Stop all instantly"],
      ["S", "Stop the selected cue"],
      ["P or [", "Pause the selected cue"],
      ["]", "Resume the selected cue"],
      ["G", "Go to a cue number (moves the Playhead)"],
      [`${MOD}↓ / ${MOD}↑`, "Move the Playhead to the next / previous cue"],
      ["F5", "Show Mode on / off"],
      ["F9", "Output window on / off"],
    ],
  },
  {
    title: "Editing",
    keys: [
      [`${MOD}N`, "New Audio Cue"],
      [`${MOD}D`, "Duplicate"],
      [`${MOD}C / ${MOD}V`, "Copy / paste cues"],
      [`${MOD}${ALT}V`, "Paste cue properties"],
      [`${MOD}Z`, "Undo"],
      [IS_MAC ? "⌘⇧Z" : "Ctrl+Y", "Redo"],
      [`${MOD}A`, "Select all"],
      [`${MOD}G`, "Group the selected cues"],
      [`${ALT}↑ / ${ALT}↓`, "Move the selected cues up / down"],
      [IS_MAC ? "Delete" : "Delete / Backspace", "Delete the selected cues"],
      [`${MOD}H`, "Find and replace"],
      [`${MOD}F`, "Search the cue list"],
    ],
  },
  {
    title: "Workspace and windows",
    keys: [
      [`${MOD}S`, "Save"],
      [`${MOD}O`, "Open"],
      [`${MOD}I`, "Inspector on / off"],
      [`${MOD},`, IS_MAC ? "Settings" : "Preferences"],
    ],
  },
];

export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  return (
    <div className="cued-dialog-backdrop" onClick={onClose} role="presentation">
      <div
        className="cued-dialog"
        role="dialog"
        aria-label="Keyboard shortcuts"
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}
        style={{ width: "min(640px, calc(100vw - 32px))", maxHeight: "80vh", overflowY: "auto" }}
      >
        <h2>Keyboard shortcuts</h2>
        <p style={{ marginTop: 0 }}>Cue hotkeys you set in the Inspector (Triggers) work as well.</p>
        {GROUPS.map((g) => (
          <section key={g.title} style={{ marginTop: 14 }}>
            <h3 style={{ fontSize: 12, fontWeight: 600, color: "var(--wc-text-muted)", margin: "0 0 6px" }}>{g.title}</h3>
            <div style={{ display: "grid", gridTemplateColumns: "150px 1fr", rowGap: 5, columnGap: 14 }}>
              {g.keys.map(([k, what]) => (
                <div key={k + what} style={{ display: "contents" }}>
                  <kbd style={{
                    justifySelf: "start", fontFamily: "var(--wc-font-mono, monospace)", fontSize: 12,
                    border: "1px solid var(--wc-border-strong)", borderRadius: 5, padding: "1px 6px",
                    color: "var(--wc-text)", background: "var(--wc-bg-input)",
                  }}>{k}</kbd>
                  <span style={{ color: "var(--wc-text-secondary)" }}>{what}</span>
                </div>
              ))}
            </div>
          </section>
        ))}
        <div className="cued-dialog-actions">
          <button
            className="cued-quick outlined"
            onClick={onClose}
            ref={(b) => b?.focus({ preventScroll: true })}
          >
            Close
          </button>
        </div>
      </div>
    </div>
  );
}
