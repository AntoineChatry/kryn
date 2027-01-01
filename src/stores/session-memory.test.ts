import { beforeEach, expect, test, vi } from "vitest";
import type { Message, Session } from "@/lib/ipc";
import { NO_PANEL } from "./session-panels";

const db = vi.hoisted(() => ({ sessions: [] as unknown[], reads: [] as number[] }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string, args: { id?: number; sessionId?: number }) => {
    const id = args?.id ?? args?.sessionId ?? 0;
    if (command === "sessions_list") return Promise.resolve(structuredClone(db.sessions));
    if (command === "sessions_messages") db.reads.push(id);
    return Promise.resolve(command === "sessions_messages" ? [message(id)] : []);
  },
}));

import { KEYS, settings } from "@/lib/settings";
import { useSessions } from "./sessions";

/** Session 1 asked an agent (101), which asked another one (102). */
const asked: Record<number, number> = { 1: 101, 101: 102 };
function message(sessionId: number) {
  return { id: sessionId, sessionId, role: "assistant", content: "x", toolCalls: asked[sessionId] ? [{ id: 1, askedSession: asked[sessionId] }] : [] } as unknown as Message;
}
const session = (id: number, status = "idle") => ({ id, projectId: 1, title: `s${id}`, status }) as unknown as Session;
const store = () => useSessions.getState();
const loaded = () => Object.keys(store().messages).map(Number);
const settled = () => new Promise((r) => setTimeout(r));

beforeEach(async () => {
  settings.set(KEYS.sessionsView, "grid");
  db.sessions = [1, 2, 3].map((id) => session(id));
  db.reads = [];
  useSessions.setState({ projectId: 1, sessions: [1, 2, 3].map((id) => session(id)), selectedId: null, grid: NO_PANEL, messages: {}, summaries: {}, toolUpdates: {} });
  for (const id of [1, 2]) await store().select(id);
  for (const id of [101, 102]) await store().load(id);
});

test("a closed conversation is forgotten with those of its agents, and read again when shown", async () => {
  expect(loaded()).toEqual([1, 2, 101, 102]);
  store().closePanel(1);
  expect([loaded(), Object.keys(store().summaries), Object.keys(store().toolUpdates)]).toEqual([[2], ["2"], ["2"]]);
  db.reads = [];
  await store().select(1);
  expect([loaded(), db.reads]).toEqual([[1, 2], [1]]);
});

test("a conversation at work stays until its end", async () => {
  db.sessions = [session(1, "running"), session(2), session(3)];
  store().apply({ type: "status", sessionId: 1, status: "running" });
  await settled();
  store().closePanel(1);
  expect(loaded()).toEqual([1, 2, 101, 102]);
  db.sessions = [1, 2, 3].map((id) => session(id));
  store().apply({ type: "status", sessionId: 1, status: "idle" });
  await settled();
  expect(loaded()).toEqual([2]);
});

test("an answer goes on while another project is shown", async () => {
  store().apply({ type: "status", sessionId: 1, status: "running" });
  await settled();
  db.sessions = [];
  await store().loadProject(2);
  expect(loaded()).toEqual([1, 101, 102]);
  store().apply({ type: "status", sessionId: 1, status: "idle" });
  expect(loaded()).toEqual([]);
});

test("nothing is left of a deleted session", async () => {
  store().giveBack(1, "text");
  store().apply({ type: "retry", sessionId: 1, seconds: 5, error: "busy" });
  await store().remove(1, false);
  expect([loaded(), store().givenBack[1], store().retries[1], store().summaries[1]]).toEqual([[2], undefined, undefined, undefined]);
});

test("the sessions that did not change stay the same objects", async () => {
  const [one, two] = store().sessions;
  await store().setPinned(1, true);
  expect(store().sessions[0]).toBe(one);
  const list = store().sessions;
  await store().setPinned(1, true);
  expect(store().sessions).toBe(list);
  db.sessions = [{ ...session(1), title: "new" }, session(2)];
  await store().setPinned(1, true);
  expect([store().sessions[0].title, store().sessions[1] === two, store().sessions.length]).toEqual(["new", true, 2]);
});
