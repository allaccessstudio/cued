// Wall-clock trigger for one cue (QLab's "Wall Clock" trigger): start the cue
// at a time of day, on chosen days. Fired by the backend event loop, so it
// works whatever window has focus.

import { useEffect, useState } from "react";
import { getCueWallclockTrigger, setCueWallclockTrigger } from "../../lib/commands";
import type { WallClockTrigger } from "../../lib/types";

const DAYS = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const EVERY_DAY = 0b1111111;

const btn: React.CSSProperties = {
  padding: "3px 10px",
  background: "var(--wc-bg-surface)",
  border: "1px solid var(--wc-border-strong)",
  borderRadius: 4,
  color: "var(--wc-text-secondary)",
  fontSize: 12,
  cursor: "pointer",
};

/** "HH:MM:SS" ↔ seconds after midnight. */
export function secondsToTime(s: number): string {
  const c = Math.max(0, Math.min(86399, Math.floor(s)));
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(Math.floor(c / 3600))}:${p(Math.floor(c / 60) % 60)}:${p(c % 60)}`;
}

export function timeToSeconds(t: string): number | null {
  const m = /^(\d{1,2}):(\d{2})(?::(\d{2}))?$/.exec(t.trim());
  if (!m) return null;
  const [h, mi, s] = [Number(m[1]), Number(m[2]), Number(m[3] ?? 0)];
  if (h > 23 || mi > 59 || s > 59) return null;
  return h * 3600 + mi * 60 + s;
}

export function WallClockTriggerSection({ cueId, onSave }: { cueId: string; onSave?: () => void }) {
  const [trigger, setTrigger] = useState<WallClockTrigger | null>(null);
  // The time is typed as text and committed on Enter / blur: native time
  // pickers differ per OS webview (12 h vs 24 h, partial values mid-typing).
  const [draft, setDraft] = useState("");

  useEffect(() => {
    getCueWallclockTrigger(cueId)
      .then((t) => {
        setTrigger(t);
        setDraft(t ? secondsToTime(t.seconds) : "");
      })
      .catch(() => setTrigger(null));
  }, [cueId]);

  const draftValid = timeToSeconds(draft) !== null;
  const commitDraft = () => {
    if (!trigger) return;
    const s = timeToSeconds(draft);
    if (s === null) {
      setDraft(secondsToTime(trigger.seconds));
      return;
    }
    setDraft(secondsToTime(s));
    if (s !== trigger.seconds) void save({ ...trigger, seconds: s });
  };

  const save = async (t: WallClockTrigger | null) => {
    setTrigger(t);
    await setCueWallclockTrigger(cueId, t).catch(console.error);
    onSave?.();
  };

  return (
    <div style={{ marginTop: 18, paddingTop: 12, borderTop: "1px solid var(--wc-border)" }}>
      <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 13, color: "var(--wc-text)", marginBottom: 8, cursor: "pointer" }}>
        <input
          type="checkbox"
          checked={trigger !== null}
          onChange={(e) => {
            const t = e.target.checked ? { seconds: 19 * 3600 + 30 * 60, days: EVERY_DAY } : null;
            setDraft(t ? secondsToTime(t.seconds) : "");
            void save(t);
          }}
          style={{ accentColor: "var(--wc-accent)", width: 14, height: 14 }}
        />
        Wall clock trigger
      </label>
      {trigger && (
        <>
          <div style={{ display: "flex", gap: 8, alignItems: "center", marginBottom: 8 }}>
            <span style={{ fontSize: 12, color: "var(--wc-text-secondary)" }}>At</span>
            <input
              type="text"
              inputMode="numeric"
              spellCheck={false}
              aria-label="Time of day (24-hour HH:MM:SS)"
              placeholder="HH:MM:SS"
              value={draft}
              onChange={(e) => setDraft(e.target.value)}
              onBlur={commitDraft}
              onKeyDown={(e) => {
                if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                if (e.key === "Escape") setDraft(secondsToTime(trigger.seconds));
              }}
              style={{
                width: 86, padding: "3px 6px", borderRadius: 4, fontSize: 12, fontFamily: "monospace",
                border: `1px solid ${draftValid ? "var(--wc-border-strong)" : "#f87171"}`,
                background: "var(--wc-bg-app)", color: "var(--wc-text)",
              }}
            />
            <span style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>24-hour</span>
          </div>
          <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }} role="group" aria-label="Days of the week">
            {DAYS.map((d, i) => {
              const on = (trigger.days & (1 << i)) !== 0;
              return (
                <button
                  key={d}
                  aria-pressed={on}
                  onClick={() => void save({ ...trigger, days: trigger.days ^ (1 << i) })}
                  style={{
                    ...btn,
                    padding: "3px 7px",
                    background: on ? "var(--wc-accent)" : "var(--wc-bg-surface)",
                    color: on ? "#fff" : "var(--wc-text-faint)",
                    borderColor: on ? "var(--wc-accent)" : "var(--wc-border-strong)",
                  }}
                >
                  {d}
                </button>
              );
            })}
            {trigger.days !== EVERY_DAY && (
              <button style={{ ...btn, padding: "3px 7px" }} onClick={() => void save({ ...trigger, days: EVERY_DAY })}>
                Every day
              </button>
            )}
          </div>
          {trigger.days === 0 && (
            <div style={{ fontSize: 11, color: "#f87171", marginTop: 6 }}>No days selected — this trigger never fires.</div>
          )}
        </>
      )}
      <p style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 6 }}>
        Starts this cue at that time of day (this computer's clock). A time missed while the computer
        slept, or skipped by a clock change, is not fired late.
      </p>
    </div>
  );
}
