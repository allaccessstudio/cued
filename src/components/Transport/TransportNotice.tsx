import { useNoticeStore } from "../../stores/noticeStore";

/**
 * The current operator notice. It sits low in the window, clear of the
 * error toasts below it and never over GO, Stop All or Pause All, which must
 * stay reachable.
 */
export function TransportNotice() {
  const notice = useNoticeStore((s) => s.notice);
  const dismiss = useNoticeStore((s) => s.dismiss);
  if (!notice) return null;
  const error = notice.kind === "error";
  return (
    <div
      role={error ? "alert" : "status"}
      style={{
        position: "fixed", bottom: 160, left: "50%", transform: "translateX(-50%)",
        zIndex: 9000, maxWidth: 560, display: "flex", alignItems: "center", gap: 12,
        padding: "8px 14px", borderRadius: 8, fontSize: 13, lineHeight: 1.4,
        background: error ? "#7f1d1d" : "#3b2f0b",
        border: `1px solid ${error ? "#ef4444" : "#d97706"}`,
        color: error ? "#fecaca" : "#fde68a",
        boxShadow: "0 8px 24px rgba(0,0,0,0.6)",
      }}
    >
      <span style={{ flex: 1 }}>{notice.message}</span>
      <button
        onClick={dismiss}
        aria-label="Dismiss"
        style={{ background: "transparent", border: "none", color: "inherit", cursor: "pointer", fontSize: 15, padding: 0 }}
      >
        ✕
      </button>
    </div>
  );
}
