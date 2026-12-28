// Bottom transport bar: GO / STOP + running cue info + horizontal VU-meter + volume slider.

import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { go, stopAll, pauseCue, resumeCue, setMasterVolume, getPreferences, openMixerWindow, updateCue, setPlayhead } from "../../lib/commands";
import { useWorkspaceStore } from "../../stores/workspaceStore";
import { flattenCues } from "../../lib/cueTree";
import { useTransportStore } from "../../stores/transportStore";
import { OscMonitor } from "../Osc/OscMonitor";
import { LightingPanel } from "../Lighting/LightingPanel";
import { TcStatusIndicator } from "../Timecode/TcStatusIndicator";
import { reportTransportError } from "../../stores/noticeStore";
import { ActiveCueCard, activeCuesOf } from "../ActiveCues/ActiveCuesView";

interface Props {
  onRefresh: () => void;
  /** Second masthead row (the cue toolbar); hidden in Show Mode. Top layout only. */
  toolbar?: React.ReactNode;
  /** "top": the classic masthead across the window. "sidebar": the modern
   *  layout's left column — GO, the standby card, Stop / Pause, the active
   *  cues as cards, then monitors and meters. */
  layout?: "top" | "sidebar";
}

// ---------------------------------------------------------------------------
// dB helpers
// ---------------------------------------------------------------------------

const MIN_DB = -60;
const MAX_DB = 0;
const DB_RANGE = MAX_DB - MIN_DB; // 60

function linearToDb(linear: number): number {
  return linear > 0 ? 20 * Math.log10(linear) : -Infinity;
}

/** Map a dB value to a 0–1 fill ratio for the meter bar. */
function dbToRatio(db: number): number {
  return Math.max(0, Math.min(1, (db - MIN_DB) / DB_RANGE));
}

/** Convert a linear peak (0.0–1.0) to a meter fill percentage (0–100). */
function peakToFillPct(linear: number): number {
  return dbToRatio(linearToDb(linear)) * 100;
}

// Decay / hold constants
/** Bar falls at this many dB per second. */
const BAR_DECAY_DB_PER_SEC = 20;
/** Converted to fill-% per animation frame (assuming ~60 fps). */
const BAR_DECAY_PCT_PER_FRAME = (BAR_DECAY_DB_PER_SEC / DB_RANGE) * 100 / 60;

/** Peak-hold needle stays pinned for this long (ms). */
const PEAK_HOLD_MS = 1500;
/** After hold expires, needle falls at this many dB per second. */
const HOLD_DECAY_DB_PER_SEC = 8;
const HOLD_DECAY_PCT_PER_FRAME = (HOLD_DECAY_DB_PER_SEC / DB_RANGE) * 100 / 60;

const DB_TICKS = [0, -6, -12, -18, -24, -36];

// ---------------------------------------------------------------------------
// Meter + slider section — all rows share the same layout grid
// ---------------------------------------------------------------------------

const BAR_W = 220;
const BAR_H = 9;
const LABEL_W = 10;
const GAP = 5;

const METER_GRADIENT =
  "linear-gradient(to right, #4ade80 0%, #84cc16 55%, #facc15 72%, #f97316 85%, #ef4444 100%)";

interface MeterRowProps {
  label: string;
  /** 0–100 fill percentage for the bar. */
  fillPct: number;
  /** 0–100 position of the peak-hold needle (0 = hidden). */
  holdPct: number;
}

function MeterRow({ label, fillPct, holdPct }: MeterRowProps) {
  return (
    <div style={{ display: "flex", alignItems: "center", gap: GAP }}>
      <span
        style={{
          width: LABEL_W,
          fontSize: 9,
          color: "var(--wc-text-faint)",
          textAlign: "right",
          flexShrink: 0,
        }}
      >
        {label}
      </span>
      <div
        style={{
          width: BAR_W,
          height: BAR_H,
          background: "var(--wc-bg-app)",
          borderRadius: 2,
          border: "1px solid var(--wc-border)",
          position: "relative",
          overflow: "hidden",
          flexShrink: 0,
        }}
      >
        {/* Decaying fill bar — driven by rAF, no CSS transition */}
        <div
          style={{
            position: "absolute",
            inset: 0,
            right: `${100 - fillPct}%`,
            background: METER_GRADIENT,
            backgroundSize: `${BAR_W}px ${BAR_H}px`,
          }}
        />
        {/* Peak-hold needle */}
        {holdPct > 0 && (
          <div
            style={{
              position: "absolute",
              top: 0,
              bottom: 0,
              left: `${holdPct}%`,
              width: 2,
              // Red needle when near clipping (>90% ≈ above -6 dB)
              background: holdPct > 90 ? "#ef4444" : "#facc15",
            }}
          />
        )}
      </div>
    </div>
  );
}

function TickRow() {
  return (
    <div style={{ display: "flex", alignItems: "flex-end", gap: GAP }}>
      <div style={{ width: LABEL_W, flexShrink: 0 }} />
      <div style={{ width: BAR_W, position: "relative", height: 14, flexShrink: 0 }}>
        {DB_TICKS.map((db) => (
          <div
            key={db}
            style={{
              position: "absolute",
              left: `${dbToRatio(db) * 100}%`,
              transform: "translateX(-50%)",
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              gap: 1,
            }}
          >
            <span style={{ fontSize: 9, color: "var(--wc-text-faint)", lineHeight: 1 }}>{db}</span>
            <div style={{ width: 1, height: 3, background: "var(--wc-border-strong)" }} />
          </div>
        ))}
      </div>
    </div>
  );
}

function VolumeRow({
  valueDb,
  onChange,
}: {
  valueDb: number;
  onChange: (db: number) => void;
}) {
  return (
    <div style={{ display: "flex", alignItems: "center", gap: GAP }}>
      <div style={{ width: LABEL_W, flexShrink: 0 }} />
      <input
        type="range"
        min={MIN_DB}
        max={MAX_DB}
        step={0.5}
        value={valueDb}
        onChange={(e) => onChange(Number(e.target.value))}
        style={{
          width: BAR_W,
          margin: 0,
          padding: 0,
          flexShrink: 0,
          cursor: "pointer",
          accentColor: "var(--wc-text-faint)",
        }}
      />
      <span
        style={{
          fontSize: 10,
          color: "var(--wc-text-muted)",
          fontFamily: "monospace",
          width: 58,
          flexShrink: 0,
          display: "inline-block",
        }}
      >
        {valueDb >= 0 ? `+${valueDb.toFixed(1)}` : valueDb.toFixed(1)} dB
      </span>
    </div>
  );
}

// ---------------------------------------------------------------------------
// TransportBar
// ---------------------------------------------------------------------------

const OSC_ACTIVITY_MS = 300;

export function TransportBar({ onRefresh, toolbar, layout = "top" }: Props) {
  const { cues, playheadCueId } = useWorkspaceStore(useShallow((s) => ({ cues: s.cues, playheadCueId: s.playheadCueId })));
  const nextCue = playheadCueId ? flattenCues(cues).find((c) => c.id === playheadCueId) : undefined;
  const { masterPeakL, masterPeakR, oscActivityAt } = useTransportStore();

  const [volumeDb, setVolumeDb] = useState(0);
  const [oscActive, setOscActive] = useState(false);
  const [oscMonitorOpen, setOscMonitorOpen] = useState(false);
  const [lightingOpen, setLightingOpen] = useState(false);

  // ---- VU meter animation state (rendered via rAF) ----
  const [meterL, setMeterL] = useState({ fill: 0, hold: 0 });
  const [meterR, setMeterR] = useState({ fill: 0, hold: 0 });

  // Mutable refs shared between the Zustand effect and the rAF loop.
  // Using refs avoids stale closure issues inside requestAnimationFrame.
  const fillL = useRef(0);
  const fillR = useRef(0);
  const holdL = useRef(0);
  const holdR = useRef(0);
  const holdExpiryL = useRef(0); // performance.now() timestamp when hold expires
  const holdExpiryR = useRef(0);
  const rafId = useRef(0);

  // When the backend emits a new peak, update fill and hold refs immediately.
  useEffect(() => {
    const fL = peakToFillPct(masterPeakL);
    const fR = peakToFillPct(masterPeakR);

    // Bar can only jump UP instantly; it decays in the rAF loop.
    if (fL > fillL.current) fillL.current = fL;
    if (fR > fillR.current) fillR.current = fR;

    // Peak hold: bump the needle if the new peak exceeds the current hold.
    const now = performance.now();
    if (fL >= holdL.current) {
      holdL.current = fL;
      holdExpiryL.current = now + PEAK_HOLD_MS;
    }
    if (fR >= holdR.current) {
      holdR.current = fR;
      holdExpiryR.current = now + PEAK_HOLD_MS;
    }
  }, [masterPeakL, masterPeakR]);

  // rAF decay loop — runs independently of Tauri events.
  useEffect(() => {
    const frame = () => {
      const now = performance.now();

      // Decay the fill bars downward each frame.
      fillL.current = Math.max(0, fillL.current - BAR_DECAY_PCT_PER_FRAME);
      fillR.current = Math.max(0, fillR.current - BAR_DECAY_PCT_PER_FRAME);

      // Decay the hold needles after their hold period expires.
      if (now >= holdExpiryL.current) {
        holdL.current = Math.max(0, holdL.current - HOLD_DECAY_PCT_PER_FRAME);
      }
      if (now >= holdExpiryR.current) {
        holdR.current = Math.max(0, holdR.current - HOLD_DECAY_PCT_PER_FRAME);
      }

      setMeterL({ fill: fillL.current, hold: holdL.current });
      setMeterR({ fill: fillR.current, hold: holdR.current });

      rafId.current = requestAnimationFrame(frame);
    };

    rafId.current = requestAnimationFrame(frame);
    return () => cancelAnimationFrame(rafId.current);
  }, []); // runs once on mount

  // Window → OSC Monitor / Lighting in the system menu bar.
  useEffect(() => {
    const osc = () => setOscMonitorOpen((v) => !v);
    const light = () => setLightingOpen((v) => !v);
    document.addEventListener("cued:toggle-osc-monitor", osc);
    document.addEventListener("cued:toggle-lighting", light);
    return () => {
      document.removeEventListener("cued:toggle-osc-monitor", osc);
      document.removeEventListener("cued:toggle-lighting", light);
    };
  }, []);

  // ---- OSC activity flash ----
  useEffect(() => {
    if (oscActivityAt == null) return;
    setOscActive(true);
    const timer = setTimeout(() => setOscActive(false), OSC_ACTIVITY_MS);
    return () => clearTimeout(timer);
  }, [oscActivityAt]);

  // ---- Volume preference ----
  useEffect(() => {
    getPreferences()
      .then((prefs) => {
        const db = prefs.audio.default_volume_db;
        setVolumeDb(db);
        void setMasterVolume(db).catch(console.error);
      })
      .catch(console.error);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const handleVolumeChange = (db: number) => {
    setVolumeDb(db);
    void setMasterVolume(db).catch(console.error);
  };

  const runningCues = cues.filter(
    (c) => c.state === "running" || c.state === "paused"
  );

  // Pause toggle: pause every running cue, or (if none running) resume every
  // paused cue — same semantics as the OSC `/cued/pause_toggle` handler.
  const hasRunning = cues.some((c) => c.state === "running");
  const hasPaused = cues.some((c) => c.state === "paused");
  const pauseDisabled = !hasRunning && !hasPaused;

  const handlePauseToggle = async () => {
    try {
      if (hasRunning) {
        for (const c of cues.filter((c) => c.state === "running")) await pauseCue(c.id);
      } else if (hasPaused) {
        for (const c of cues.filter((c) => c.state === "paused")) await resumeCue(c.id);
      }
    } catch (err) {
      console.error(err);
    }
    onRefresh();
  };

  const goClick = async () => { await go().catch((e) => reportTransportError("GO", e)); onRefresh(); };
  const stopClick = async () => { await stopAll().catch((e) => reportTransportError("Stop all", e)); onRefresh(); };
  const stopDrag = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    document.dispatchEvent(
      new CustomEvent("cued:cue-drag-start", {
        detail: { cueType: "stop", startX: e.clientX, startY: e.clientY },
      }),
    );
  };
  const pauseLabel = hasRunning ? "Pause all" : hasPaused ? "Resume all" : "Pause all";
  const monitors = (
    <div style={{ display: "flex", alignItems: "center", gap: 2, flexWrap: "wrap" }}>
      <TcStatusIndicator />
      <button
        className="cued-quick"
        aria-pressed={oscMonitorOpen}
        title="OSC monitor — the light flashes when a message arrives"
        onClick={() => setOscMonitorOpen((v) => !v)}
      >
        <span
          className="dot"
          aria-hidden
          style={{ background: oscActive ? "#4ade80" : "var(--wc-border-strong)", transition: "background 0.1s" }}
        />
        OSC
      </button>
      <button
        className="cued-quick"
        aria-pressed={lightingOpen}
        title="Lighting: DMX levels over sACN / Art-Net"
        onClick={() => setLightingOpen((v) => !v)}
      >
        Lighting
      </button>
      <button
        className="cued-quick"
        title="Mixer: a fader and meter for each output patch (opens a window)"
        onClick={() => void openMixerWindow().catch(console.error)}
      >
        Mixer
      </button>
    </div>
  );
  const meters = (
    <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
      <TickRow />
      <MeterRow label="L" fillPct={meterL.fill} holdPct={meterL.hold} />
      <MeterRow label="R" fillPct={meterR.fill} holdPct={meterR.hold} />
      <VolumeRow valueDb={volumeDb} onChange={handleVolumeChange} />
    </div>
  );

  if (layout === "sidebar") {
    const active = activeCuesOf(cues);
    return (
      <aside className="cued-sidebar" aria-label="Standby">
        <button className="cued-go cued-go-big" onClick={goClick} title="GO (Space)">
          GO
          <span className="hint">Space</span>
        </button>

        <section className="cued-card">
          <div className="cued-card-label">Next in standby</div>
          {nextCue ? (
            <>
              <div className="cued-sidebar-standby" title={nextCue.name}>
                {nextCue.number ? <span className="num">{nextCue.number}</span> : null}
                <span className="name">{nextCue.name || "Untitled cue"}</span>
              </div>
              <StandbyNotes cueId={nextCue.id} notes={nextCue.notes ?? ""} onSaved={onRefresh} />
            </>
          ) : (
            <>
              <div className="cued-sidebar-standby">
                <span className="name faint">{cues.length === 0 ? "Add a cue to get started" : "End of the cue list"}</span>
              </div>
              {cues.length > 0 && <BackToTop onDone={onRefresh} />}
            </>
          )}
        </section>

        <div className="cued-sidebar-actions">
          <button className="cued-stop" onMouseDown={stopDrag} onClick={stopClick}
            title="Stop all (Escape) — drag into the list to insert a Stop cue">
            Stop all
          </button>
          <button className="cued-pause" onClick={handlePauseToggle} disabled={pauseDisabled}
            title="Pause all running cues / resume all paused cues">
            {pauseLabel}
          </button>
        </div>

        <section className="cued-sidebar-active">
          <div className="cued-card-label">
            Active cues <span className="count">{active.length}</span>
          </div>
          <div className="cued-sidebar-active-list">
            {active.length === 0 ? (
              <div className="cued-sidebar-empty">Nothing running</div>
            ) : (
              active.map((c) => <ActiveCueCard key={c.id} cue={c} />)
            )}
          </div>
        </section>

        <div className="cued-sidebar-foot">
          {monitors}
          {meters}
        </div>
        {oscMonitorOpen && <OscMonitor onClose={() => setOscMonitorOpen(false)} />}
        {lightingOpen && <LightingPanel onClose={() => setLightingOpen(false)} />}
      </aside>
    );
  }

  // Standby panel (top of the workspace): GO, the cue it will fire with its
  // notes, what is running, then Stop / Pause, the monitors and the meters.
  return (
    <div className="cued-masthead">
    <div className="cued-standby">
      <button
        className="cued-go"
        onClick={async () => { await go().catch((e) => reportTransportError("GO", e)); onRefresh(); }}
        title="GO (Space)"
      >
        GO
      </button>

      <div className="cued-standby-info">
        {nextCue ? (
          <>
            <div className="cued-standby-name">
              {nextCue.number ? <span className="num">{nextCue.number}</span> : null}
              <span className="name">{nextCue.name || "Untitled cue"}</span>
            </div>
            <StandbyNotes cueId={nextCue.id} notes={nextCue.notes ?? ""} onSaved={onRefresh} />
          </>
        ) : (
          <div className="cued-standby-name">
            <span className="name faint">{cues.length === 0 ? "Add a cue to get started" : "End of the cue list"}</span>
            {cues.length > 0 && <BackToTop onDone={onRefresh} />}
          </div>
        )}
        {runningCues.length > 0 && (
          <div className="cued-standby-running">
            {runningCues.slice(0, 4).map((c) => (
              <span key={c.id} data-paused={c.state === "paused" || undefined}>
                {c.state === "paused" ? "⏸" : "▶"} {c.number ? `${c.number} ` : ""}{c.name}
              </span>
            ))}
            {runningCues.length > 4 && <span>+{runningCues.length - 4} more</span>}
          </div>
        )}
      </div>

      <div className="cued-standby-actions">
        <button
          className="cued-stop"
          onMouseDown={(e) => {
            if (e.button !== 0) return;
            document.dispatchEvent(
              new CustomEvent("cued:cue-drag-start", {
                detail: { cueType: "stop", startX: e.clientX, startY: e.clientY },
              }),
            );
          }}
          onClick={async () => { await stopAll().catch((e) => reportTransportError("Stop all", e)); onRefresh(); }}
          title="Stop all (Escape) — drag into the list to insert a Stop cue"
        >
          Stop all
        </button>
        <button
          className="cued-pause"
          onClick={handlePauseToggle}
          disabled={pauseDisabled}
          title="Pause all running cues / resume all paused cues"
        >
          {hasRunning ? "Pause all" : hasPaused ? "Resume all" : "Pause all"}
        </button>
      </div>

      <div className="cued-standby-side">
        <div style={{ display: "flex", alignItems: "center", gap: 2 }}>
          <TcStatusIndicator />
          <button
            className="cued-quick"
            aria-pressed={oscMonitorOpen}
            title="OSC monitor — the light flashes when a message arrives"
            onClick={() => setOscMonitorOpen((v) => !v)}
          >
            <span
              className="dot"
              aria-hidden
              style={{ background: oscActive ? "#4ade80" : "var(--wc-border-strong)", transition: "background 0.1s" }}
            />
            OSC
          </button>
          <button
            className="cued-quick"
            aria-pressed={lightingOpen}
            title="Lighting: DMX levels over sACN / Art-Net"
            onClick={() => setLightingOpen((v) => !v)}
          >
            Lighting
          </button>
          <button
            className="cued-quick"
            title="Mixer: a fader and meter for each output patch (opens a window)"
            onClick={() => void openMixerWindow().catch(console.error)}
          >
            Mixer
          </button>
        </div>
        <div style={{ display: "flex", flexDirection: "column", gap: 3 }}>
          <TickRow />
          <MeterRow label="L" fillPct={meterL.fill} holdPct={meterL.hold} />
          <MeterRow label="R" fillPct={meterR.fill} holdPct={meterR.hold} />
          <VolumeRow valueDb={volumeDb} onChange={handleVolumeChange} />
        </div>
      </div>
      {oscMonitorOpen && <OscMonitor onClose={() => setOscMonitorOpen(false)} />}
      {lightingOpen && <LightingPanel onClose={() => setLightingOpen(false)} />}
    </div>
    {toolbar}
    </div>
  );
}

/** At the end of the list: stand the first cue by again (or click any cue). */
function BackToTop({ onDone }: { onDone: () => void }) {
  return (
    <button
      className="cued-quick outlined"
      style={{ marginTop: 6, height: 26, fontSize: 12 }}
      title="Move the Playhead back to the first cue (or click any cue in the list)"
      onClick={(e) => {
        e.currentTarget.blur(); // Space must stay GO
        const first = useWorkspaceStore.getState().cues[0];
        if (first) void setPlayhead(first.id).then(onDone).catch(console.error);
      }}
    >
      Back to the first cue
    </button>
  );
}

/** The standby cue's notes, editable in place (click, type, Enter to save,
 *  Shift+Enter for a new line, Esc to cancel) — the operator's script notes. */
function StandbyNotes({ cueId, notes, onSaved }: { cueId: string; notes: string; onSaved: () => void }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(notes);
  const ref = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { if (!editing) setDraft(notes); }, [notes, editing]);
  // autoFocus is unreliable in some webviews (WebKitGTK); focus explicitly so
  // typing never falls through to the window — where Space is GO.
  useEffect(() => {
    if (!editing) return;
    const el = ref.current;
    el?.focus();
    const raf = requestAnimationFrame(() => {
      el?.focus();
      el?.setSelectionRange(el.value.length, el.value.length);
    });
    return () => cancelAnimationFrame(raf);
  }, [editing]);

  const save = async () => {
    setEditing(false);
    if (draft !== notes) {
      await updateCue(cueId, { notes: draft }).catch(console.error);
      onSaved();
    }
  };

  if (editing) {
    return (
      <textarea
        ref={ref}
        className="cued-standby-notes-edit"
        rows={2}
        value={draft}
        aria-label="Notes for the standby cue"
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => void save()}
        onKeyDown={(e) => {
          e.stopPropagation(); // Space must type, not GO
          if (e.key === "Enter" && !e.shiftKey) { e.preventDefault(); (e.target as HTMLTextAreaElement).blur(); }
          if (e.key === "Escape") { setDraft(notes); setEditing(false); }
        }}
      />
    );
  }
  return (
    <button
      className={notes ? "cued-standby-notes" : "cued-standby-notes faint"}
      title={notes ? `${notes}\n\nClick to edit` : "Click to add notes for this cue"}
      onClick={() => setEditing(true)}
    >
      {notes || "Add notes…"}
    </button>
  );
}
