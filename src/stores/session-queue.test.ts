import { beforeEach, expect, test, vi } from "vitest";

const { send, tell } = vi.hoisted(() => ({ send: vi.fn(), tell: vi.fn() }));
vi.mock("@/lib/ipc", () => ({ ipc: { sessionsSend: send, sessionsTell: tell, sessionsList: async () => [], assistTitle: async () => null }, errorMessage: String }));
vi.mock("@/lib/settings", () => ({ KEYS: {}, settings: { set: () => undefined, get: (_: string, or: unknown) => or } }));
vi.mock("@/i18n/messages", () => ({ translateMessage: (text: string) => text }));
vi.mock("./agents", () => ({ useAgents: { getState: () => ({ agents: [{ id: 1, name: "Coder" }, { id: 2, name: "Reviewer" }] }) } }));

const { useSessions } = await import("./sessions");
const store = useSessions.getState;
const ends = (sessionId: number, status: "idle" | "cancelled") => store().apply({ type: "status", sessionId, status });
const settled = () => new Promise((r) => setTimeout(r));
let id = 0;

beforeEach(() => {
  id++;
  send.mockReset().mockResolvedValue(undefined);
  tell.mockReset().mockResolvedValue(true);
  useSessions.setState({ sessions: [{ id, status: "running", agent: { id: 1 } }] as never, waiting: {}, givenBack: {} });
});

test("a message for an agent that is not answering waits for the end", async () => {
  await store().send(id, "@Reviewer check", []);
  expect(send).toHaveBeenLastCalledWith(id, "@Reviewer check", [], 2);
  await store().tell(id, "@Coder fix it");
  await store().tell(id, "@Reviewer and this");
  expect(tell.mock.calls).toEqual([[id, "@Reviewer and this"]]);
  expect(store().waiting[id]).toEqual(["@Reviewer and this", "@Coder fix it"]);
  ends(id, "idle");
  await settled();
  // The agent of the session: no other one to name.
  expect(send).toHaveBeenLastCalledWith(id, "@Coder fix it", [], null);
  expect(store().waitsForEnd(id, "@Coder again")).toBe(false);
});

test("each agent gets its own message, in order", async () => {
  await store().send(id, "go", []);
  for (const text of ["@Reviewer a", "@Reviewer b"]) await store().tell(id, text);
  ends(id, "idle");
  await settled();
  expect(send).toHaveBeenLastCalledWith(id, "@Reviewer a", [], 2);
  expect(store().waiting[id]).toEqual(["@Reviewer b"]);
  ends(id, "idle");
  await settled();
  expect(send).toHaveBeenLastCalledWith(id, "@Reviewer b", [], 2);
  expect(send).toHaveBeenCalledTimes(3);
  expect(store().waiting[id]).toBeUndefined();
});

test("a session waits for a busy provider until it is asked again, or the turn ends", () => {
  const retry = (seconds: number | null) => store().apply({ type: "retry", sessionId: id, seconds, error: "HTTP 429" });
  retry(30);
  expect(store().retries[id].error).toBe("HTTP 429");
  expect(Math.round((store().retries[id].at - Date.now()) / 1000)).toBe(30);
  retry(null);
  expect(store().retries[id]).toBeUndefined();
  retry(5);
  ends(id, "cancelled");
  expect(store().retries[id]).toBeUndefined();
});

test("a message is not sent twice while it is on its way", async () => {
  let sent = () => {};
  send.mockReturnValue(new Promise<void>((r) => (sent = r)));
  const first = store().send(id, "go", []);
  expect(store().sending.has(id)).toBe(true);
  expect(await store().send(id, "go", [])).toBe(false);
  sent();
  expect(await first).toBe(true);
  expect(send).toHaveBeenCalledTimes(1);
  expect(store().sending.has(id)).toBe(false);
});

test("nothing is lost when the answer stops, fails or cannot start", async () => {
  await store().send(id, "go", []);
  const queue = async () => {
    for (const text of ["@Reviewer a", "@Reviewer b"]) await store().tell(id, text);
  };
  await queue();
  ends(id, "cancelled");
  expect(store().takeGivenBack(id)?.text).toBe("@Reviewer a\n\n@Reviewer b");
  await queue();
  store().apply({ type: "failed", sessionId: id, error: "x" });
  expect(store().takeGivenBack(id)?.text).toBe("@Reviewer a\n\n@Reviewer b");
  await queue();
  send.mockRejectedValue("refused");
  ends(id, "idle");
  await settled();
  expect(store().takeGivenBack(id)?.text).toBe("@Reviewer a\n\n@Reviewer b");
  expect(store().waiting[id]).toBeUndefined();
});
