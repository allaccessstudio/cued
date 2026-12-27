// Camera tab: pick the live source — a connected capture device (webcam,
// USB camera, HDMI capture card) or a network stream URL (IP camera, phone
// camera app via RTSP/HTTP), or an NDI® source on the network.

import { useEffect, useState } from "react";
import type { CameraCueData, CameraDeviceInfo, CameraSource } from "../../lib/types";
import { getOutputPatches, listCameraDevices, listNdiSources, openExternalUrl, type NdiSources } from "../../lib/commands";
import type { OutputPatch } from "../../lib/types";
import { DragNumber } from "../common/DragNumber";
import { LiveCueMeter } from "../common/LiveCueMeter";
import { Field, inputStyle } from "./Field";
import { Select } from "../common/Select";

export function CameraTab({
  cue,
  onSave,
}: {
  cue: CameraCueData;
  onSave: (p: Partial<CameraCueData>) => void;
}) {
  const [devices, setDevices] = useState<CameraDeviceInfo[]>([]);
  const [loading, setLoading] = useState(false);

  const source: CameraSource = cue.source ?? { kind: "device", id: "", name: "" };
  const isUrl = source.kind === "url";
  const isNdi = source.kind === "ndi";
  const [ndi, setNdi] = useState<NdiSources | null>(null);
  const [ndiLoading, setNdiLoading] = useState(false);
  const refreshNdi = () => {
    setNdiLoading(true);
    listNdiSources()
      .then(setNdi)
      .catch((e) => setNdi({ sources: [], error: String(e), download_url: null }))
      .finally(() => setNdiLoading(false));
  };
  useEffect(() => {
    if (isNdi && ndi === null) refreshNdi();
  }, [isNdi]);
  const ndiName = source.kind === "ndi" ? source.name : "";
  const [patches, setPatches] = useState<OutputPatch[]>([]);
  useEffect(() => {
    if (isNdi) getOutputPatches().then(setPatches).catch(() => setPatches([]));
  }, [isNdi]);

  const refresh = () => {
    setLoading(true);
    listCameraDevices()
      .then(setDevices)
      .catch(console.error)
      .finally(() => setLoading(false));
  };

  useEffect(refresh, []);

  const deviceId = source.kind === "device" ? source.id : "";
  // A saved device that is currently absent still needs an entry so the
  // selector shows what is configured instead of silently jumping around.
  const deviceIsMissing = deviceId !== "" && !devices.some((d) => d.id === deviceId);

  return (
    <>
      <Field label="Source">
        <div style={{ display: "flex", gap: 16 }}>
          <label style={{ display: "flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
            <input
              type="radio"
              checked={!isUrl && !isNdi}
              onChange={() => onSave({ source: { kind: "device", id: "", name: "" } })}
              style={{ cursor: "pointer" }}
            />
            <span style={{ fontSize: 13 }}>Device</span>
          </label>
          <label style={{ display: "flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
            <input
              type="radio"
              checked={isUrl}
              onChange={() => onSave({ source: { kind: "url", url: "" } })}
              style={{ cursor: "pointer" }}
            />
            <span style={{ fontSize: 13 }}>Network URL</span>
          </label>
          <label style={{ display: "flex", alignItems: "center", gap: 6, cursor: "pointer" }}>
            <input
              type="radio"
              checked={isNdi}
              onChange={() => onSave({ source: { kind: "ndi", name: "" } })}
              style={{ cursor: "pointer" }}
            />
            <span style={{ fontSize: 13 }}>NDI®</span>
          </label>
        </div>
      </Field>

      {isNdi && (
        <>
          <Field label="NDI source">
            <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
              <Select
                style={{ ...inputStyle, cursor: "pointer" }}
                value={ndiName}
                onChange={(e) => onSave({ source: { kind: "ndi", name: e.target.value } })}
              >
                <option value="">{ndiLoading ? "Looking for sources…" : "— select a source —"}</option>
                {ndiName && !(ndi?.sources ?? []).includes(ndiName) && (
                  <option value={ndiName}>{ndiName}{ndi && !ndiLoading ? " (not found now)" : ""}</option>
                )}
                {(ndi?.sources ?? []).map((n) => (
                  <option key={n} value={n}>{n}</option>
                ))}
              </Select>
              <button
                title="Look for NDI sources again"
                onClick={refreshNdi}
                disabled={ndiLoading}
                style={{
                  padding: "3px 10px",
                  fontSize: 13,
                  borderRadius: 4,
                  border: "1px solid var(--wc-border-strong)",
                  background: "var(--wc-bg-surface)",
                  color: "var(--wc-text)",
                  cursor: ndiLoading ? "default" : "pointer",
                }}
              >
                ↺
              </button>
            </div>
          </Field>
          <Field label="Or by name">
            <input
              style={inputStyle}
              type="text"
              key={`ndi-name-${ndiName}`}
              defaultValue={ndiName}
              placeholder="MACHINE (Source name)"
              onBlur={(e) => {
                const v = e.target.value.trim();
                if (v !== ndiName) onSave({ source: { kind: "ndi", name: v } });
              }}
            />
          </Field>
          {ndi?.error && !ndiLoading && (
            <div role="status" style={{ fontSize: 11, color: "#f59e0b", marginBottom: 10 }}>
              {ndi.download_url ? (
                <>
                  NDI needs the free NDI Runtime on this computer.{" "}
                  <a
                    href={ndi.download_url}
                    onClick={(e) => { e.preventDefault(); void openExternalUrl(ndi.download_url!); }}
                    style={{ color: "inherit" }}
                  >
                    Get it from ndi.video
                  </a>
                  , then hit ↺.
                </>
              ) : (
                ndi.error
              )}
            </div>
          )}
          {ndi && !ndi.error && !ndiLoading && ndi.sources.length === 0 && (
            <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginBottom: 10 }}>
              No NDI sources found. Check the sender is on the same network,
              then hit ↺ — or type its name.
            </div>
          )}
          <Field label="Sound">
            <label style={{ display: "flex", alignItems: "center", gap: 6, cursor: "pointer", fontSize: 13 }}>
              <input
                type="checkbox"
                checked={!!cue.ndi_audio}
                onChange={(e) => onSave({ ndi_audio: e.target.checked })}
              />
              Play the source’s sound
            </label>
          </Field>
          {cue.ndi_audio && (
            <>
              <Field label="Output Patch">
                <Select
                  style={{ ...inputStyle, cursor: "pointer" }}
                  value={cue.audio_output_patch_id ?? ""}
                  onChange={(e) => onSave({ audio_output_patch_id: e.target.value || null })}
                >
                  <option value="">— default —</option>
                  {patches.map((p) => (
                    <option key={p.id} value={p.id}>{p.name}</option>
                  ))}
                </Select>
              </Field>
              <Field label="Volume (dB)">
                <DragNumber
                  style={{ ...inputStyle, width: 90 }}
                  min={-60}
                  max={12}
                  step={0.5}
                  value={cue.audio_volume_db ?? 0}
                  onChange={(e) =>
                    onSave({ audio_volume_db: Math.max(-60, Math.min(12, parseFloat(e.target.value) || 0)) })
                  }
                />
              </Field>
              <Field label="Meter">
                <LiveCueMeter cueId={cue.id} />
              </Field>
            </>
          )}
          <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginBottom: 10 }}>
            A source with transparency is shown without it. NDI® is a
            registered trademark of Vizrt NDI AB.
          </div>
        </>
      )}

      {!isUrl && !isNdi && (
        <>
          <Field label="Camera">
            <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
              <Select
                style={{ ...inputStyle, cursor: "pointer" }}
                value={deviceId}
                onChange={(e) => {
                  const d = devices.find((dev) => dev.id === e.target.value);
                  onSave({
                    source: {
                      kind: "device",
                      id: e.target.value,
                      name: d?.name ?? e.target.value,
                    },
                  });
                }}
              >
                <option value="">— select a camera —</option>
                {deviceIsMissing && (
                  <option value={deviceId}>
                    {source.kind === "device" ? source.name : deviceId} (missing)
                  </option>
                )}
                {devices.map((d) => (
                  <option key={d.id} value={d.id}>
                    {d.name}
                  </option>
                ))}
              </Select>
              <button
                title="Rescan connected cameras"
                onClick={refresh}
                disabled={loading}
                style={{
                  padding: "3px 10px",
                  fontSize: 13,
                  borderRadius: 4,
                  border: "1px solid var(--wc-border-strong)",
                  background: "var(--wc-bg-surface)",
                  color: "var(--wc-text)",
                  cursor: loading ? "default" : "pointer",
                }}
              >
                ↺
              </button>
            </div>
          </Field>
          {!loading && devices.length === 0 && (
            <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginBottom: 10 }}>
              No camera detected. Connect a webcam, USB camera or HDMI capture
              card, then hit ↺.
            </div>
          )}
        </>
      )}

      {isUrl && (
        <>
          <Field label="Stream URL">
            <input
              style={inputStyle}
              type="text"
              key={`cam-url-${source.kind === "url" ? source.url : ""}`}
              defaultValue={source.kind === "url" ? source.url : ""}
              placeholder="rtsp://192.168.1.50:8554/live"
              onBlur={(e) =>
                onSave({ source: { kind: "url", url: e.target.value.trim() } })
              }
            />
          </Field>
          <div style={{ fontSize: 11, color: "var(--wc-text-faint)", marginBottom: 10 }}>
            Any stream mpv can play: RTSP / HTTP / UDP / HLS. For a phone
            camera, use an app that serves RTSP (e.g. "IP Webcam") and enter
            its URL here.
          </div>
        </>
      )}

      <div style={{ fontSize: 11, color: "var(--wc-text-faint)" }}>
        The feed runs until stopped and is replaced by the next visual cue.
        Use the Fade tab for fade in/out and the Geometry tab to place, scale
        or crop it on the output.
      </div>
    </>
  );
}
