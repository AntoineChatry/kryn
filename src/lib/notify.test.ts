import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Message, SessionEvent } from "@/lib/ipc";

const shown: [string, string][] = [];
vi.mock("@/lib/ipc", () => ({
  ipc: {
    notify: async (title: string, body: string) => void shown.push([title, body]),
    sessionsActive: async () => [{ id: 1, title: "Fix the parser" }],
  },
}));
vi.mock("@/lib/settings", () => ({ KEYS: { notifications: "ui.notifications" }, settings: { get: () => setting } }));
vi.mock("@/i18n", () => ({ t: (k: string) => k }));
vi.mock("@/lib/format", () => ({ sessionTitle: (s: string) => s }));

let setting = true;
let focused = false;
vi.stubGlobal("document", { hasFocus: () => focused });

const { notifyFor } = await import("./notify");
const flush = () => new Promise((r) => setTimeout(r, 0));
const status = (sessionId: number, s: "running" | "idle" | "error" | "cancelled"): SessionEvent => ({ type: "status", sessionId, status: s });
const awaiting = (sessionId: number, id: number): SessionEvent => ({
  type: "message",
  sessionId,
  message: { toolCalls: [{ id, status: "awaiting" }] } as unknown as Message,
});

describe("notifications", () => {
  beforeEach(() => {
    shown.length = 0;
    setting = true;
    focused = false;
  });

  it("tells the end of a turn of the user, once", async () => {
    notifyFor(status(1, "running"));
    await flush();
    notifyFor(status(1, "idle"));
    notifyFor(status(1, "idle"));
    await flush();
    expect(shown).toEqual([["Fix the parser", "notify.done"]]);
  });

  it("tells a failure, not a stop", async () => {
    notifyFor(status(1, "running"));
    await flush();
    notifyFor({ type: "failed", sessionId: 1, error: "x" });
    notifyFor(status(1, "running"));
    await flush();
    notifyFor(status(1, "cancelled"));
    await flush();
    expect(shown).toEqual([["Fix the parser", "notify.failed"]]);
  });

  it("not for an asked agent", async () => {
    notifyFor(status(7, "running"));
    await flush();
    notifyFor(status(7, "idle"));
    await flush();
    expect(shown).toEqual([]);
  });

  it("tells each awaited decision once, also of an asked agent", async () => {
    notifyFor(awaiting(7, 40));
    notifyFor(awaiting(7, 40));
    notifyFor(awaiting(7, 41));
    await flush();
    expect(shown).toEqual([["Kryn", "notify.awaiting"], ["Kryn", "notify.awaiting"]]);
  });

  it("nothing when Kryn is in front or when turned off", async () => {
    focused = true;
    notifyFor(awaiting(1, 50));
    focused = false;
    setting = false;
    notifyFor(awaiting(1, 51));
    await flush();
    expect(shown).toEqual([]);
  });
});
