import { create } from "zustand";

/**
 * Short-lived operator notices ("GO didn't fire because…"). A GO that does
 * nothing must never be silent: the operator is mid-show and needs to know
 * whether to press again.
 */
export interface Notice {
  id: number;
  message: string;
  kind: "info" | "error";
}

interface NoticeState {
  notice: Notice | null;
  show: (message: string, kind?: Notice["kind"]) => void;
  dismiss: () => void;
}

/** How long a notice stays up (ms). */
export const NOTICE_MS = 4000;

let nextId = 1;
let timer: ReturnType<typeof setTimeout> | undefined;

export const useNoticeStore = create<NoticeState>((set) => ({
  notice: null,
  show: (message, kind = "info") => {
    const id = nextId++;
    set({ notice: { id, message, kind } });
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      set((s) => (s.notice?.id === id ? { notice: null } : s));
    }, NOTICE_MS);
  },
  dismiss: () => {
    if (timer) clearTimeout(timer);
    set({ notice: null });
  },
}));

/** Report a failed transport command (GO, Stop…) to the operator. */
export function reportTransportError(action: string, err: unknown): void {
  console.error(err);
  useNoticeStore.getState().show(`${action} failed: ${String(err)}`, "error");
}
