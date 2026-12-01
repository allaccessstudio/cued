// Shows what is auditioning (or why it couldn't), with Stop. Lives in the
// footer so it's visible without covering the cue list.
import { dismissAuditionError, stopAudition, useAudition } from "./audition";

export function AuditionPill() {
  const { current, error } = useAudition();
  if (!current && !error) return null;
  if (error) {
    return (
      <span role="alert" className="cued-audition-pill cued-audition-error">
        Audition: {error}
        <button onClick={dismissAuditionError} aria-label="Dismiss">✕</button>
      </span>
    );
  }
  return (
    <span className="cued-audition-pill" aria-live="polite">
      <span className="cued-audition-dot" aria-hidden /> Auditioning {current!.label}
      <button onClick={() => void stopAudition()}>Stop</button>
    </span>
  );
}
