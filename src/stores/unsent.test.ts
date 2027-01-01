import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { AttachmentMeta } from "@/lib/ipc";

/** What `data.db` has, as `unsent_keep` writes it. */
const db = new Map<number, { text: string; attachments: AttachmentMeta[] }>();
const { keep, list, send } = vi.hoisted(() => ({ keep: vi.fn(), list: vi.fn(), send: vi.fn() }));
vi.mock("@/lib/ipc", () => ({
  ipc: {
    unsentKeep: keep,
    unsentList: list,
    sessionsSend: send,
    sessionsList: async () => [],
    sessionsTell: async () => true,
  },
  errorMessage: String,
}));
vi.mock("@/lib/settings", () => ({ KEYS: {}, settings: { set: () => undefined, get: (_: string, or: unknown) => or } }));
vi.mock("@/i18n", () => ({ t: (key: string) => key }));
vi.mock("@/i18n/messages", () => ({ translateMessage: (text: string) => text }));
vi.mock("./agents", () => ({ useAgents: { getState: () => ({ agents: [] }) } }));

const file = (name: string): AttachmentMeta => ({ name, path: `C:/${name}`, size: 1 });
/** The stores as a start of Kryn makes them, the database being what the last one left. */
async function start() {
  vi.resetModules();
  const { useSessions } = await import("./sessions");
  const { keepUnsent, loadUnsent, saveUnsent, unsent } = await import("./unsent");
  await loadUnsent();
  return { sessions: useSessions.getState, keepUnsent, saveUnsent, unsent };
}
const write = (text: string, attachments: AttachmentMeta[] = []) => ({ text, attachments });

beforeEach(() => {
  vi.useFakeTimers();
  db.clear();
  send.mockReset().mockResolvedValue(undefined);
  list.mockReset().mockImplementation(async () => [...db].map(([sessionId, box]) => ({ sessionId, ...box })));
  keep.mockReset().mockImplementation(async (id: number, text: string, attachments: AttachmentMeta[]) => {
    if (text.trim() || attachments.length > 0) db.set(id, { text, attachments });
    else db.delete(id);
  });
});
afterEach(() => vi.useRealTimers());

test("each session finds its text and its files again", async () => {
  const kryn = await start();
  kryn.keepUnsent(1, write("one", [file("a.txt")]));
  kryn.keepUnsent(2, write("two"));
  await vi.advanceTimersByTimeAsync(500);
  const again = await start();
  expect(again.unsent(1)).toEqual(write("one", [file("a.txt")]));
  expect(again.unsent(2)).toEqual(write("two"));
  expect(again.unsent(3)).toEqual(write(""));
  // Emptied by the user.
  again.keepUnsent(1, write(""));
  await vi.advanceTimersByTimeAsync(500);
  expect([...db.keys()]).toEqual([2]);
});

test("writes neither at each key nor only once the user stops", async () => {
  const kryn = await start();
  for (let n = 1; n <= 20; n++) {
    kryn.keepUnsent(1, write("x".repeat(n)));
    await vi.advanceTimersByTimeAsync(100);
  }
  expect(keep.mock.calls.length).toBeGreaterThanOrEqual(8);
  expect(keep.mock.calls.length).toBeLessThanOrEqual(12);
  await vi.advanceTimersByTimeAsync(500);
  expect(db.get(1)?.text).toBe("x".repeat(20));
});

test("a box only shown writes nothing", async () => {
  db.set(1, write("kept"));
  const kryn = await start();
  for (const id of [1, 2]) kryn.keepUnsent(id, { ...kryn.unsent(id) });
  await vi.advanceTimersByTimeAsync(1000);
  expect(keep).not.toHaveBeenCalled();
});

test("a message sent does not come back, one refused does", async () => {
  const kryn = await start();
  kryn.keepUnsent(1, write("go", [file("a.txt")]));
  await vi.advanceTimersByTimeAsync(500);
  send.mockRejectedValueOnce("no server");
  expect(await kryn.sessions().send(1, "go", [file("a.txt")])).toBe(false);
  await vi.advanceTimersByTimeAsync(1000);
  expect((await start()).unsent(1)).toEqual(write("go", [file("a.txt")]));

  // What was written while it was leaving stays. Without waiting: Kryn may end now.
  kryn.keepUnsent(1, write(" and this"));
  await kryn.saveUnsent(1);
  expect((await start()).unsent(1)).toEqual(write(" and this"));
  kryn.keepUnsent(1, write(""));
  await kryn.saveUnsent(1);
  expect(db.size).toBe(0);
});

test("a slow write does not undo a later one", async () => {
  const kryn = await start();
  let written = () => {};
  const quick = keep.getMockImplementation()!;
  keep.mockImplementationOnce((...args) => new Promise<void>((r) => (written = () => r(quick(...args)))));
  kryn.keepUnsent(1, write("go"));
  await vi.advanceTimersByTimeAsync(500);
  kryn.keepUnsent(1, write(""));
  const removed = kryn.saveUnsent(1);
  await vi.advanceTimersByTimeAsync(0);
  expect(keep).toHaveBeenCalledTimes(1);
  written();
  await removed;
  expect(db.size).toBe(0);
});

test("a message given back to a box that is not shown is kept too", async () => {
  const kryn = await start();
  kryn.keepUnsent(1, write("being written", [file("b.txt")]));
  kryn.sessions().apply({ type: "unsent", sessionId: 1, text: "stopped" });
  kryn.sessions().giveBack(2, "asked", [file("c.png")]);
  await vi.advanceTimersByTimeAsync(500);
  const again = await start();
  expect(again.unsent(1)).toEqual(write("stopped\n\nbeing written", [file("b.txt")]));
  expect(again.unsent(2)).toEqual(write("asked", [file("c.png")]));
  // Shown: the box takes it, once.
  const back = kryn.sessions().takeGivenBack(2)!;
  kryn.keepUnsent(2, back);
  await vi.advanceTimersByTimeAsync(500);
  expect(db.get(2)).toEqual(write("asked", [file("c.png")]));
});

test("says that a text could not be kept", async () => {
  const kryn = await start();
  keep.mockRejectedValueOnce("disk full");
  kryn.keepUnsent(1, write("x"));
  await vi.advanceTimersByTimeAsync(500);
  expect(kryn.sessions().error).toEqual({ sessionId: 1, text: "chat.notKept" });
  // The next ones are still written.
  kryn.keepUnsent(1, write("xy"));
  await vi.advanceTimersByTimeAsync(500);
  expect(db.get(1)?.text).toBe("xy");
});

test("texts not read at startup are not replaced by what is written then", async () => {
  db.set(1, write("old", [file("a.txt")]));
  db.set(2, write("other"));
  list.mockRejectedValueOnce("busy").mockRejectedValueOnce("busy");
  await expect(start()).rejects.toBe("busy");
  const { useSessions } = await import("./sessions");
  const { useUi } = await import("./ui");
  const { keepUnsent, unsent } = await import("./unsent");
  useUi.getState().setUnsentError("busy");

  // Still not readable: nothing is written, and it is said.
  keepUnsent(1, write("n"));
  await vi.advanceTimersByTimeAsync(500);
  expect(keep).not.toHaveBeenCalled();
  expect(useSessions.getState().error).toEqual({ sessionId: 1, text: "chat.notKept" });

  // Readable again: both are kept, and the box gets the old one.
  keepUnsent(1, write("new"));
  await vi.advanceTimersByTimeAsync(500);
  expect(db.get(1)).toEqual(write("old\n\nnew", [file("a.txt")]));
  expect(db.get(2)).toEqual(write("other"));
  expect(useUi.getState().unsentError).toBeNull();
  expect(useSessions.getState().takeGivenBack(1)).toEqual(write("old", [file("a.txt")]));
  expect(unsent(1).text).toBe("new");
  // Once.
  keepUnsent(1, write("old\n\nnew!", [file("a.txt")]));
  await vi.advanceTimersByTimeAsync(500);
  expect(db.get(1)?.text).toBe("old\n\nnew!");
  expect(list).toHaveBeenCalledTimes(3);
});
