import { afterEach, describe, expect, it, vi } from "vitest";
import { NOTICE_MS, reportTransportError, useNoticeStore } from "./noticeStore";

describe("noticeStore", () => {
  afterEach(() => {
    vi.useRealTimers();
    useNoticeStore.getState().dismiss();
  });

  it("shows a notice and clears it after the timeout", () => {
    vi.useFakeTimers();
    useNoticeStore.getState().show("Still loading");
    expect(useNoticeStore.getState().notice?.message).toBe("Still loading");
    vi.advanceTimersByTime(NOTICE_MS + 1);
    expect(useNoticeStore.getState().notice).toBeNull();
  });

  it("a newer notice is not cleared by the older one's timer", () => {
    vi.useFakeTimers();
    useNoticeStore.getState().show("first");
    vi.advanceTimersByTime(NOTICE_MS - 100);
    useNoticeStore.getState().show("second");
    vi.advanceTimersByTime(200);
    expect(useNoticeStore.getState().notice?.message).toBe("second");
  });

  it("reports transport errors as error notices", () => {
    const spy = vi.spyOn(console, "error").mockImplementation(() => {});
    reportTransportError("GO", "No active cue list");
    expect(useNoticeStore.getState().notice).toMatchObject({
      kind: "error",
      message: "GO failed: No active cue list",
    });
    spy.mockRestore();
  });
});
