// Preferences → Audio → Audition output. Saved straight away (machine-level).
import { useEffect, useState } from "react";
import { getAuditionConfig, setAuditionConfig, type AuditionConfig } from "../../lib/commands";
import type { DeviceInfo } from "../../lib/types";
import { Select } from "../common/Select";

export function AuditionSection({ devices, mainDeviceId, Row, selectStyle }: {
  devices: DeviceInfo[];
  mainDeviceId: string | null;
  Row: (p: { label: string; children: React.ReactNode }) => React.ReactElement;
  selectStyle: React.CSSProperties;
}) {
  const [cfg, setCfg] = useState<AuditionConfig | null>(null);
  useEffect(() => { getAuditionConfig().then(setCfg).catch(console.error); }, []);
  if (!cfg) return null;
  const save = (next: AuditionConfig) => { setCfg(next); void setAuditionConfig(next).catch(console.error); };
  const mainId = mainDeviceId ?? devices[0]?.id ?? null;
  const candidates = devices.filter((d) => d.id !== mainId);
  const chosenMissing = cfg.device_id && !devices.some((d) => d.id === cfg.device_id);

  return (
    <>
      <Row label="Audition Output">
        <Select style={selectStyle} value={cfg.device_id ?? ""} aria-label="Audition output device"
          onChange={(e) => save({ ...cfg, device_id: e.target.value || null })}>
          <option value="">Off</option>
          {candidates.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
          {chosenMissing && <option value={cfg.device_id!}>{cfg.device_id} (not connected)</option>}
        </Select>
      </Row>
      <Row label="Audition Level">
        <input type="range" min={-30} max={12} step={1} value={cfg.level_db} aria-label="Audition level in dB"
          onChange={(e) => save({ ...cfg, level_db: Number(e.target.value) })} style={{ flex: 1 }} />
        <span style={{ fontSize: 12, width: 52, textAlign: "right" }}>{cfg.level_db > 0 ? "+" : ""}{cfg.level_db} dB</span>
      </Row>
      <Row label="">
        <span style={{ fontSize: 11, color: "var(--wc-text-muted)" }}>
          Right-click an audio cue → Audition to hear it here without the audience hearing it.
          The show output can’t be chosen; if this device is unplugged, Audition stays silent.
        </span>
      </Row>
    </>
  );
}
