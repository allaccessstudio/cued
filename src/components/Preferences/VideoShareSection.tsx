// Preferences → Outputs → Send to other apps: Spout (Windows) / Syphon (Mac),
// and NDI® on any platform through the user-installed NDI Runtime.
import { useEffect, useState } from "react";
import {
  openExternalUrl,
  setOutputShared,
  setShareNdi,
  videoShareStatus,
  type NdiShareInfo,
  type VideoShareInfo,
} from "../../lib/commands";

export function VideoShareSection({ labelStyle }: { labelStyle: React.CSSProperties }) {
  const [platform, setPlatform] = useState<string | null | undefined>(undefined);
  const [outputs, setOutputs] = useState<VideoShareInfo[]>([]);
  const [ndi, setNdi] = useState<NdiShareInfo | null>(null);
  const refresh = () =>
    videoShareStatus()
      .then((s) => { setPlatform(s.platform); setOutputs(s.outputs); setNdi(s.ndi); })
      .catch(console.error);
  useEffect(() => {
    void refresh();
    const t = setInterval(() => void refresh(), 2000); // status appears once the output renders
    return () => clearInterval(t);
  }, []);
  if (platform === undefined) return null;

  const ndiOn = !!ndi?.enabled && !!ndi?.runtime;
  const canShare = platform !== null || ndiOn;
  const via = [platform, ndiOn ? "NDI" : null].filter(Boolean).join(" and ");
  const muted = { fontSize: 12, color: "var(--wc-text-muted)" } as const;

  return (
    <>
      <div style={{ ...labelStyle, color: "var(--wc-text)", marginTop: 18 }}>Send to other apps</div>
      <div style={{ margin: "4px 0 12px" }}>
        <p style={{ ...muted, margin: "0 0 8px" }}>
          {platform
            ? `Shared outputs appear in other apps as ${via} sources: the picture before keystone, with the master fade — even while the output window is hidden.`
            : ndiOn
              ? "Shared outputs appear on the network as NDI sources: the picture before keystone, with the master fade — even while the output window is hidden."
              : "Spout and Syphon exist on Windows and Mac only. Turn on NDI below to share outputs from this computer."}
        </p>

        {ndi && (
          <div style={{ margin: "0 0 10px" }}>
            <label style={{ display: "flex", alignItems: "baseline", gap: 8, fontSize: 12 }}>
              <input
                type="checkbox"
                checked={ndi.enabled}
                disabled={!ndi.runtime && !ndi.enabled}
                onChange={(e) => void setShareNdi(e.target.checked).then(refresh)}
              />
              <span>{platform ? "Also send as NDI®" : "Send as NDI®"}</span>
              <span style={muted}>
                {ndi.runtime ? `NDI Runtime ${ndi.runtime}` : "Needs the free NDI Runtime"}
              </span>
            </label>
            {!ndi.runtime && (
              <p style={{ ...muted, margin: "4px 0 0 22px" }}>
                Cued doesn’t include NDI. Install the free NDI Runtime (or NDI Tools), then restart Cued.{" "}
                <a
                  href={ndi.download}
                  onClick={(e) => { e.preventDefault(); openExternalUrl(ndi.download).catch(console.error); }}
                  style={{ color: "var(--wc-accent)" }}
                >
                  Get the NDI Runtime
                </a>
              </p>
            )}
          </div>
        )}

        {canShare &&
          outputs.map((o) => (
            <label key={o.id} style={{ display: "flex", alignItems: "baseline", gap: 8, fontSize: 12, marginBottom: 6 }}>
              <input type="checkbox" checked={o.shared}
                onChange={(e) => void setOutputShared(o.id, e.target.checked).then(refresh)} />
              <span style={{ minWidth: 160 }}>{o.name}</span>
              {o.shared && (
                <span style={{ color: o.status?.startsWith("Sending") ? "var(--wc-success, #4ade80)" : "var(--wc-text-muted)" }}>
                  {o.status ?? "Starting…"}
                </span>
              )}
            </label>
          ))}
        <p style={{ ...muted, fontSize: 11, margin: "8px 0 0" }}>NDI® is a registered trademark of Vizrt NDI AB.</p>
      </div>
    </>
  );
}
