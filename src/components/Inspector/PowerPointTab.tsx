// PowerPoint cue main tab: what to do to the running PowerPoint slide show.
// Animations and transitions are PowerPoint's own, on PowerPoint's window —
// to show slides on Cued's outputs instead, use File → Import PowerPoint….

import type { PowerPointCueData, PptAction } from "../../lib/types";
import { Field, Section, inputStyle } from "./Field";
import { Select } from "../common/Select";

const ACTIONS: { value: PptAction; label: string }[] = [
  { value: "next", label: "Next (build or slide)" },
  { value: "previous", label: "Previous" },
  { value: "go_to_slide", label: "Go to slide…" },
  { value: "first", label: "First slide" },
  { value: "last", label: "Last slide" },
  { value: "start_show", label: "Start the slide show" },
  { value: "end_show", label: "End the slide show" },
];

export function PowerPointTab({
  cue,
  onSave,
}: {
  cue: PowerPointCueData;
  onSave: (p: Partial<PowerPointCueData>) => void;
}) {
  const action = cue.ppt_action ?? "next";
  return (
    <Section title="PowerPoint">
      <Field label="Action">
        <Select
          style={inputStyle}
          value={action}
          onChange={(e) => onSave({ ppt_action: e.target.value as PptAction })}
        >
          {ACTIONS.map((a) => (
            <option key={a.value} value={a.value}>{a.label}</option>
          ))}
        </Select>
      </Field>
      {action === "go_to_slide" && (
        <Field label="Slide">
          <input
            type="number"
            min={1}
            style={{ ...inputStyle, width: 90 }}
            key={`slide-${cue.id}`}
            defaultValue={cue.ppt_slide ?? 1}
            onBlur={(e) => onSave({ ppt_slide: Math.max(1, Math.round(Number(e.target.value) || 1)) })}
          />
        </Field>
      )}
      <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginTop: 4, lineHeight: 1.5 }}>
        Controls the PowerPoint running on this computer (Windows or Mac), so its own
        animations and transitions play exactly. Start the slide show first, or use
        a “Start the slide show” cue. To show slides on Cued’s outputs instead, use
        File → Import PowerPoint….
      </div>
    </Section>
  );
}
