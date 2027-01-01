import { beforeEach, expect, test, vi } from "vitest";
import { NO_PANEL, panelIds } from "./session-panels";

const { list, create, compact, send } = vi.hoisted(() => ({ list: vi.fn(), create: vi.fn(), compact: vi.fn(), send: vi.fn(async () => {}) }));
vi.mock("@/lib/ipc", () => ({ ipc: { sessionsList: list, sessionsCreate: create, sessionsMessages: async () => [], sessionsSummaries: async () => [], sessionsToolUpdates: async () => [], sessionsCompact: compact, sessionsTell: async () => false, sessionsSend: send, sessionsDelete: async () => {}, assistTitle: async () => null }, errorMessage: String }));
const saved = vi.hoisted(() => ({}) as Record<string, unknown>);
vi.mock("@/lib/settings", () => ({
  KEYS: { sessionsView: "view", sessionsGrids: "grids", lastModel: "last" },
  settings: { set: (key: string, value: unknown) => (saved[key] = value), get: (key: string, or: unknown) => saved[key] ?? or },
}));
vi.mock("@/i18n/messages", () => ({ translateMessage: (text: string) => text }));
vi.mock("./agents", () => ({ useAgents: { getState: () => ({ agents: [] }) } }));

const { useSessions } = await import("./sessions");
const store = useSessions.getState;
const settled = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  list.mockReset().mockImplementation(async (project: number | null) => (project === null ? [{ id: 9, projectId: null }] : [{ id: project * 10, projectId: project }]));
  create.mockReset().mockImplementation(async (projectId: number | null) => ({ id: 11, projectId }));
  useSessions.setState({ projectId: undefined, sessions: [], selectedId: null, grid: NO_PANEL, messages: {} });
});

test("nothing is listed nor created before a list is asked", async () => {
  store().apply({ type: "status", sessionId: 1, status: "idle" });
  await settled();
  expect(await store().create(1, "m", null, false)).toBeNull();
  expect([list.mock.calls, create.mock.calls]).toEqual([[], []]);
});

test("the sessions side by side come back with their project, as they were put", async () => {
  const many = [41, 42, 43, 44].map((id) => ({ id, projectId: 4 }));
  list.mockImplementation(async (project: number | null) => (project === 4 ? many : [{ id: 9, projectId: null }]));
  saved.view = "grid";
  await store().loadProject(4);
  for (const id of [42, 43]) await store().select(id);
  const rows = [[{ id: 43, size: 0.7 }], [{ id: 42, size: 0.25 }, { id: 41, size: 0.75 }]];
  store().arrange({ rows, top: 0.3 });
  await store().loadProject(null);
  expect(panelIds(store().grid)).toEqual([9]);
  // 41 was deleted meanwhile, 44 is the last one used but was not there.
  list.mockImplementation(async () => [many[3], many[2], many[1]]);
  await store().loadProject(4);
  await settled();
  expect(store().grid).toEqual({ rows: [[{ id: 43, size: 1 }], [{ id: 42, size: 1 }]], top: 0.3 });
  expect([store().selectedId, Object.keys(store().messages).map(Number)]).toEqual([43, [42, 43]]);
  delete saved.view;
});

test("one session shown at a time leaves the others as they were put", async () => {
  list.mockImplementation(async () => [44, 43, 42, 41].map((id) => ({ id, projectId: 4, archived: id === 42 })));
  const before = { rows: [[{ id: 41, size: 0.3 }, { id: 43, size: 0.7 }]], top: 0.5 };
  saved.grids = { 4: before };
  await store().loadProject(4);
  expect(store().selectedId).toBe(44);
  await store().select(42);
  expect([store().grid, saved.grids]).toEqual([before, { 4: before }]);
  expect(Object.keys(store().messages)).toEqual(["42"]);
  saved.view = "grid";
  store().showPanels();
  await settled();
  expect(panelIds(store().grid)).toEqual([41, 43, 42]);
  expect(Object.keys(store().messages)).toEqual(["41", "42", "43"]);
  store().showTogether([43, 44]);
  await settled();
  expect([panelIds(store().grid), store().selectedId, Object.keys(store().messages)]).toEqual([[43, 44], 43, ["43", "44"]]);
  delete saved.view;
});

test("sessions compared for a moment do not replace the layout of the user", async () => {
  list.mockImplementation(async () => [64, 63, 62, 61].map((id) => ({ id, projectId: 6 })));
  const before = { rows: [[{ id: 61, size: 0.3 }, { id: 62, size: 0.7 }]], top: 0.5 };
  saved.grids = { 6: before };
  saved.view = "grid";
  await store().loadProject(6);
  store().showTogether([63, 64]);
  // Resized, one of them enlarged then put back.
  store().arrange({ rows: [[{ id: 63, size: 0.2 }, { id: 64, size: 0.8 }]], top: 0.5 });
  saved.view = "focus";
  await store().select(64);
  saved.view = "grid";
  store().showPanels();
  expect([store().grid.rows[0][0].size, saved.grids]).toEqual([0.2, { 6: before }]);
  await store().select(61);
  await settled();
  expect([store().grid, saved.grids, Object.keys(store().messages)]).toEqual([before, { 6: before }, ["61", "62"]]);
  delete saved.view;
});

test("deleting the sessions compared gives back the layout as it was", async () => {
  list.mockImplementation(async () => [70, 64, 63, 62, 61].map((id) => ({ id, projectId: 7 })));
  const before = { rows: [[{ id: 61, size: 0.3 }, { id: 62, size: 0.7 }]], top: 0.5 };
  saved.grids = { 7: before };
  saved.view = "grid";
  await store().loadProject(7);
  store().showTogether([63, 64]);
  await store().remove(63, true);
  await store().remove(64, true);
  await settled();
  expect([store().grid, saved.grids, store().selectedId]).toEqual([before, { 7: before }, 61]);
  delete saved.view;
});

test("a session of the project before does not change what is saved of the next one", async () => {
  const before = { rows: [[{ id: 51, size: 0.3 }, { id: 52, size: 0.7 }]], top: 0.5 };
  saved.grids = { 5: before };
  saved.view = "grid";
  let arrive = (_: unknown) => {};
  list.mockImplementation(() => new Promise((r) => (arrive = r)));
  const loading = store().loadProject(5);
  await store().select(40);
  expect(saved.grids).toEqual({ 5: before });
  arrive([51, 52].map((id) => ({ id, projectId: 5 })));
  await loading;
  expect([panelIds(store().grid), saved.grids]).toEqual([[51, 52], { 5: before }]);
  delete saved.view;
});

test("the conversations without a project are a list of their own", async () => {
  await store().loadProject(2);
  expect(store().selectedId).toBe(20);
  await store().loadProject(null);
  expect([store().sessions.map((s) => s.id), store().selectedId]).toEqual([[9], 9]);
  const made = await store().create(1, "m", null, false);
  expect(create).toHaveBeenLastCalledWith(null, 1, "m", null, false);
  expect([made?.projectId, store().selectedId, store().sessions.length]).toEqual([null, 11, 2]);
  store().apply({ type: "status", sessionId: 9, status: "running" });
  await settled();
  expect(list).toHaveBeenLastCalledWith(null);
});

test("what is written during a summary goes only once there is one", async () => {
  await store().loadProject(2);
  for (const [summary, sent] of [[null, 0], [{ id: 1 }, 1]] as const) {
    let end = (_: unknown) => {};
    compact.mockReturnValueOnce(new Promise((r) => (end = r)));
    const work = store().compact(20);
    store().apply({ type: "status", sessionId: 20, status: "running" });
    await store().tell(20, "and then?");
    store().apply({ type: "status", sessionId: 20, status: "idle" });
    await settled();
    expect(send).toHaveBeenCalledTimes(0);
    end(summary);
    await work;
    await settled();
    expect([send.mock.calls.length, store().takeGivenBack(20)?.text]).toEqual([sent, sent ? undefined : "and then?"]);
  }
});

test("the instruction of a summary that is not done goes back to the box, before what was written meanwhile", async () => {
  await store().loadProject(2);
  let end = (_: null) => {};
  compact.mockReset().mockImplementation(() => new Promise((r) => (end = r)));
  const work = store().compact(20, "keep X");
  store().apply({ type: "status", sessionId: 20, status: "running" });
  await store().tell(20, "and then?");
  expect(await store().compact(20)).toBe(false);
  end(null);
  expect(await work).toBe(false);
  expect(compact.mock.calls).toEqual([[20, "keep X"]]);
  expect(store().takeGivenBack(20)?.text).toBe("/compact keep X\n\nand then?");
});
