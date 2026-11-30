import { describe, expect, it, vi } from "vitest";
vi.mock("@tauri-apps/plugin-dialog", () => ({ ask: vi.fn() }));
vi.mock("../commands", () => ({ listArmedScriptCues: vi.fn(), disarmScriptCues: vi.fn() }));
import { scriptFingerprint } from "../scriptTrust";

describe("scriptFingerprint", () => {
  it("is order-independent but changes when a command changes", () => {
    const a = scriptFingerprint([{ command: "/bin/echo", args: ["hi"] }, { command: "ls", args: [] }]);
    const b = scriptFingerprint([{ command: "ls", args: [] }, { command: "/bin/echo", args: ["hi"] }]);
    const c = scriptFingerprint([{ command: "/bin/echo", args: ["bye"] }, { command: "ls", args: [] }]);
    expect(a).toBe(b);
    expect(a).not.toBe(c);
  });
});
