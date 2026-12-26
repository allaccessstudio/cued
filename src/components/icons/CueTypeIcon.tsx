// Cued's cue-type icons: one consistent 16-px line set (stroke = currentColor),
// replacing emoji, which rendered differently on every OS and read as clip-art
// in a dense cue list. Shapes are Cued's own.

import type { CSSProperties, ReactNode } from "react";

const P = { fill: "none", stroke: "currentColor", strokeWidth: 1.4, strokeLinecap: "round", strokeLinejoin: "round" } as const;

const SHAPES: Record<string, ReactNode> = {
  // Media
  audio: (<><path {...P} d="M2.5 6h2.5l3.5-3v10l-3.5-3H2.5z" /><path {...P} d="M11 5.5a3.5 3.5 0 0 1 0 5M12.8 3.8a6 6 0 0 1 0 8.4" /></>),
  video: (<><rect {...P} x="1.8" y="3.5" width="9" height="9" rx="1.5" /><path {...P} d="M10.8 6.8l3.4-2v6.4l-3.4-2" /></>),
  image: (<><rect {...P} x="2" y="2.5" width="12" height="11" rx="1.5" /><circle {...P} cx="5.8" cy="6.2" r="1.2" /><path {...P} d="M2.5 12l3.8-3.6 2.6 2.4 2-1.8 2.6 2.6" /></>),
  text: (<><path {...P} d="M3 4V2.8h10V4M8 2.8v10.4M6 13.2h4" /></>),
  camera: (<><path {...P} d="M2 5.2h2.6l1.2-1.7h4.4l1.2 1.7H14v7.3H2z" /><circle {...P} cx="8" cy="8.6" r="2.3" /></>),
  mic: (<><rect {...P} x="5.8" y="1.8" width="4.4" height="7.4" rx="2.2" /><path {...P} d="M3.6 7.8a4.4 4.4 0 0 0 8.8 0M8 12.2v2" /></>),
  // Control
  group: (<><path {...P} d="M2 4.2h4.2l1.3 1.4H14v7.2H2z" /></>),
  wait: (<><circle {...P} cx="8" cy="8.6" r="5.2" /><path {...P} d="M8 5.8v2.8l1.8 1.2M6.4 1.8h3.2" /></>),
  fade: (<><path {...P} d="M2 3.5c4.5 0 7.5 9 12 9" /><path {...P} d="M2 12.5h12" opacity="0.45" /></>),
  stop: (<rect {...P} x="3.5" y="3.5" width="9" height="9" rx="1.2" />),
  devamp: (<><path {...P} d="M3 8a5 5 0 0 1 8.6-3.5M13 8a5 5 0 0 1-8.6 3.5" /><path {...P} d="M11.8 2.2v2.6H9.2M4.2 13.8v-2.6h2.6" /></>),
  memo: (<><path {...P} d="M3.5 2h6.2L12.5 4.8V14h-9z" /><path {...P} d="M5.6 7.2h4.8M5.6 9.6h4.8M5.6 12h3" /></>),
  // Show control
  light: (<><path {...P} d="M5.4 10.4a4.4 4.4 0 1 1 5.2 0v1.4H5.4z" /><path {...P} d="M6.2 14h3.6" /></>),
  midi: (<><rect {...P} x="1.8" y="3.5" width="12.4" height="9" rx="1.5" /><path {...P} d="M5.2 3.5v5.2M8 3.5v5.2M10.8 3.5v5.2" /></>),
  midi_file: (<><path {...P} d="M6 12.2V3.4l7-1.4v8.6" /><circle {...P} cx="4.4" cy="12.2" r="1.6" /><circle {...P} cx="11.4" cy="10.6" r="1.6" /></>),
  osc: (<><circle {...P} cx="8" cy="10.5" r="1.2" /><path {...P} d="M5.2 7.8a4 4 0 0 1 5.6 0M3 5.6a7 7 0 0 1 10 0" /></>),
  timecode: (<><rect {...P} x="1.8" y="4" width="12.4" height="8" rx="1.5" /><path {...P} d="M4.4 8h1.4M7.3 8h1.4M10.2 8h1.4" /></>),
  powerpoint: (<><rect {...P} x="1.8" y="2.8" width="12.4" height="8.4" rx="1.2" /><path {...P} d="M8 11.2V14M5.6 14h4.8M6.6 5.6l3 1.4-3 1.4z" /></>),
  script: (<><path {...P} d="M5.2 4.8L2.2 8l3 3.2M10.8 4.8l3 3.2-3 3.2M9.2 3l-2.4 10" /></>),
  // Cues that act on cues
  start: (<path {...P} d="M5 3.2v9.6L12.6 8z" />),
  pause: (<><path {...P} d="M5.6 3.5v9M10.4 3.5v9" /></>),
  resume: (<><path {...P} d="M3.4 3.5v9" /><path {...P} d="M6.8 3.4v9.2L13 8z" /></>),
  load: (<><path {...P} d="M8 2.5v7.5M4.8 7l3.2 3.2L11.2 7M3 13.2h10" /></>),
  reset: (<><path {...P} d="M3.2 6.6A5 5 0 1 1 3.4 10" /><path {...P} d="M2.8 2.8v3.8h3.8" /></>),
  goto: (<><path {...P} d="M2.6 8h9.2M8.6 4.6L12 8l-3.4 3.4M13.6 3v10" /></>),
  arm: (<><rect {...P} x="3.2" y="7" width="9.6" height="6.8" rx="1.2" /><path {...P} d="M5.4 7V5a2.6 2.6 0 0 1 5.1-.6" /></>),
  disarm: (<><rect {...P} x="3.2" y="7" width="9.6" height="6.8" rx="1.2" /><path {...P} d="M5.4 7V5a2.6 2.6 0 0 1 5.2 0v2" /></>),
  target: (<><circle {...P} cx="8" cy="8" r="5.6" /><circle {...P} cx="8" cy="8" r="2.4" /><circle cx="8" cy="8" r="0.6" fill="currentColor" /></>),
};

/** A cue type's icon. `color` defaults to the surrounding text colour. */
export function CueTypeIcon({ type, size = 16, color, style, title }: {
  type: string;
  size?: number;
  color?: string;
  style?: CSSProperties;
  title?: string;
}) {
  return (
    <svg
      className="cued-type-icon"
      width={size}
      height={size}
      viewBox="0 0 16 16"
      role={title ? "img" : undefined}
      aria-label={title}
      aria-hidden={title ? undefined : true}
      style={{ color, flexShrink: 0, display: "block", ...style }}
    >
      {SHAPES[type] ?? <circle {...P} cx="8" cy="8" r="5" />}
    </svg>
  );
}

/** Status glyphs for the cue list's status column. */
export function StatusGlyph({ state }: { state: "running" | "paused" | "loaded" | "broken" | "warning" | "flagged" }) {
  const common = { width: 12, height: 12, viewBox: "0 0 12 12", "aria-hidden": true } as const;
  switch (state) {
    case "running":
      return <svg {...common}><path d="M3 1.8v8.4L10 6z" fill="#22c55e" /></svg>;
    case "paused":
      return <svg {...common}><rect x="2.4" y="2" width="2.4" height="8" rx="0.6" fill="#eab308" /><rect x="7.2" y="2" width="2.4" height="8" rx="0.6" fill="#eab308" /></svg>;
    case "loaded":
      return <svg {...common}><circle cx="6" cy="6" r="3.6" fill="#eab308" /></svg>;
    case "broken":
      return <svg {...common}><path d="M2.6 2.6l6.8 6.8M9.4 2.6l-6.8 6.8" stroke="#ef4444" strokeWidth="2" strokeLinecap="round" /></svg>;
    case "flagged":
      return <svg {...common}><path d="M2.6 11V1.6" stroke="#eab308" strokeWidth="1.4" strokeLinecap="round" /><path d="M3 1.8h6.4L8 4.4l1.4 2.6H3z" fill="#eab308" /></svg>;
    case "warning":
      return <svg {...common}><path d="M6 1.4l5 9H1z" fill="#eab308" /><path d="M6 4.6v2.6" stroke="#111" strokeWidth="1.3" strokeLinecap="round" /><circle cx="6" cy="8.8" r="0.7" fill="#111" /></svg>;
  }
}

/** Continue-mode glyph: auto-continue (arrow down) / auto-follow (arrow down through a bar). */
export function ContinueGlyph({ mode }: { mode: string }) {
  if (mode === "auto_continue") {
    return (
      <svg width="14" height="14" viewBox="0 0 16 16" aria-label="Auto-continue" role="img">
        <path {...P} d="M8 2.5v10M4.5 9.2L8 12.7l3.5-3.5" />
      </svg>
    );
  }
  if (mode === "auto_follow") {
    return (
      <svg width="14" height="14" viewBox="0 0 16 16" aria-label="Auto-follow" role="img">
        <path {...P} d="M3.5 4h9" />
        <path {...P} d="M8 4v8.5M4.5 9.2L8 12.7l3.5-3.5" />
      </svg>
    );
  }
  return null;
}
