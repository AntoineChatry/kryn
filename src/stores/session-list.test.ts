import { beforeEach, expect, test, vi } from "vitest";

const { list, create } = vi.hoisted(() => ({ list: vi.fn(), create: vi.fn() }));
vi.mock("@/lib/ipc", () => ({ ipc: { sessionsList: list, sessionsCreate: create, sessionsMessages: async () => [], assistTitle: async () => null }, errorMessage: String }));
vi.mock("@/lib/settings", () => ({ KEYS: {}, settings: { set: () => undefined } }));
vi.mock("@/i18n/messages", () => ({ translateMessage: (text: string) => text }));
vi.mock("./agents", () => ({ useAgents: { getState: () => ({ agents: [] }) } }));

const { useSessions } = await import("./sessions");
const store = useSessions.getState;
const settled = () => new Promise((r) => setTimeout(r));

beforeEach(() => {
  list.mockReset().mockImplementation(async (project: number | null) => (project === null ? [{ id: 9, projectId: null }] : [{ id: project * 10, projectId: project }]));
  create.mockReset().mockImplementation(async (projectId: number | null) => ({ id: 11, projectId }));
  useSessions.setState({ projectId: undefined, sessions: [], selectedId: null, panels: [], messages: {} });
});

test("nothing is listed nor created before a list is asked", async () => {
  store().apply({ type: "status", sessionId: 1, status: "idle" });
  await settled();
  expect(await store().create(1, "m", null, false)).toBeNull();
  expect([list.mock.calls, create.mock.calls]).toEqual([[], []]);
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
