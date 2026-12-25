// Modern layout header: wall clock and Panic (QLab-style ESC · PANIC).

import { useEffect, useRef, useState } from "react";
import { hardStopAll, stopAll } from "../../lib/commands";
import { reportTransportError } from "../../stores/noticeStore";

/** Local time of day, updated every second (tabular figures, no jitter). */
export function WallClock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const t = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(t);
  }, []);
  const hh = String(now.getHours()).padStart(2, "0");
  const mm = String(now.getMinutes()).padStart(2, "0");
  const ss = String(now.getSeconds()).padStart(2, "0");
  return (
    <span className="cued-clock" role="timer" aria-label="Time of day">
      {hh}:{mm}:{ss}
    </span>
  );
}

/** Stops everything with the panic fade (like Escape); a second press within
 *  a second stops instantly (like Escape twice). */
export function PanicButton({ onDone }: { onDone: () => void }) {
  const last = useRef(0);
  return (
    <button
      className="cued-panic"
      title="Stop everything with a fade (Esc). Press again quickly to cut instantly."
      onClick={async () => {
        const now = performance.now();
        const twice = now - last.current < 1000;
        last.current = now;
        await (twice ? hardStopAll() : stopAll()).catch((e) =>
          reportTransportError(twice ? "Hard stop all" : "Stop all", e),
        );
        onDone();
      }}
    >
      <kbd>Esc</kbd> Panic
    </button>
  );
}
