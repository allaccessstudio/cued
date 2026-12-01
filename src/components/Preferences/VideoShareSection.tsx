// Preferences → Outputs → Send to other apps: Spout (Windows) / Syphon (Mac).
import { useEffect, useState } from "react";
import { setOutputShared, videoShareStatus, type VideoShareInfo } from "../../lib/commands";

export function VideoShareSection({ labelStyle }: { labelStyle: React.CSSProperties }) {
  const [platform, setPlatform] = useState<string | null | undefined>(undefined);
  const [outputs, setOutputs] = useState<VideoShareInfo[]>([]);
  const refresh = () =>
    videoShareStatus().then((s) => { setPlatform(s.platform); setOutputs(s.outputs); }).catch(console.error);
  useEffect(() => {
    void refresh();
    const t = setInterval(() => void refresh(), 2000); // status appears once the output renders
    return () => clearInterval(t);
  }, []);
  if (platform === undefined) return null;

  return (
    <>
      <div style={{ ...labelStyle, color: "var(--wc-text)", marginTop: 18 }}>Send to other apps</div>
      {platform === null ? (
        <p style={{ fontSize: 12, color: "var(--wc-text-muted)", margin: "4px 0 12px" }}>
          Spout (Windows) and Syphon (Mac) let media servers, streaming apps and NDI bridges take Cued’s
          outputs live. They aren’t available on this system.
        </p>
      ) : (
        <div style={{ margin: "4px 0 12px" }}>
          <p style={{ fontSize: 12, color: "var(--wc-text-muted)", margin: "0 0 8px" }}>
            Shared outputs appear in other apps as {platform} sources: the picture before keystone, with the
            master fade. Use an NDI bridge app to turn them into NDI.
          </p>
          {outputs.map((o) => (
            <label key={o.id} style={{ display: "flex", alignItems: "baseline", gap: 8, fontSize: 12, marginBottom: 6 }}>
              <input type="checkbox" checked={o.shared}
                onChange={(e) => void setOutputShared(o.id, e.target.checked).then(refresh)} />
              <span style={{ minWidth: 160 }}>{o.name}</span>
              {o.shared && (
                <span style={{ color: o.status?.startsWith("Sending") ? "var(--wc-success, #4ade80)" : "var(--wc-text-muted)" }}>
                  {o.status ?? "Starts when the output is open"}
                </span>
              )}
            </label>
          ))}
        </div>
      )}
    </>
  );
}
