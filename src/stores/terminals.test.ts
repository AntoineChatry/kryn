import { beforeEach, expect, it, vi } from "vitest";
import { useProjects } from "@/stores/projects";
import { AGENT_TAB, useTerminals } from "./terminals";

const fake = vi.hoisted(() => ({ stored: {} as Record<string, unknown>, exits: [] as ((code: number) => void)[] }));

vi.mock("@/features/terminal/terminal", () => ({
  Terminal: class {
    constructor(_projectId: number | null, onExit: (code: number) => void) {
      fake.exits.push(onExit);
    }
    close() {}
  },
}));
vi.mock("@/lib/settings", () => ({
  KEYS: { terminalOpen: "open", terminalTabs: "tabs" },
  settings: {
    get: (key: string, fallback: unknown) => fake.stored[key] ?? fallback,
    set: (key: string, value: unknown) => (fake.stored[key] = value),
  },
}));

const project = (id: number) =>
  ({ id, name: `p${id}`, path: "", createdAt: "", lastOpenedAt: null, setupCommand: null }) as never;
const terminals = () => useTerminals.getState();

/** Kryn starts again with what is stored. */
function restart() {
  const stored = structuredClone(fake.stored);
  useTerminals.setState({ tabs: [], active: AGENT_TAB });
  fake.stored = stored;
  fake.exits = [];
  terminals().restore();
}

beforeEach(() => {
  useTerminals.setState({ tabs: [], active: AGENT_TAB });
  fake.stored = {};
  fake.exits = [];
  useProjects.setState({ projects: [project(1), project(2)], currentId: 1 });
});

it("opens the same tabs again after a restart, with the same one on screen", () => {
  terminals().add();
  useProjects.setState({ currentId: null });
  terminals().add();
  useProjects.setState({ currentId: 2 });
  terminals().add();
  terminals().select(terminals().tabs[1].key);

  restart();
  expect(terminals().tabs.map((x) => [x.projectId, x.project])).toEqual([[1, "p1"], [null, null], [2, "p2"]]);
  expect(terminals().active).toBe(terminals().tabs[1].key);
  // Once is enough.
  terminals().restore();
  expect(terminals().tabs).toHaveLength(3);
});

it("leaves out the closed tabs and those of a removed project", () => {
  for (const currentId of [1, 2, 1]) {
    useProjects.setState({ currentId });
    terminals().add();
  }
  fake.exits[0](0); // "exit"
  fake.exits[2](1); // ended with an error: its tab is still there
  useProjects.setState({ projects: [project(1)] });

  restart();
  expect(terminals().tabs.map((x) => [x.projectId, x.ended])).toEqual([[1, false]]);
  expect(terminals().active).toBe(terminals().tabs[0].key);
});

it("starts without tabs when the stored value is damaged", () => {
  for (const damaged of [{}, { projects: null }, "x", 3]) {
    fake.stored = { tabs: damaged };
    terminals().restore();
    expect(terminals().tabs).toEqual([]);
  }
});

it("comes back to the tab of the agent, and to nothing when all were closed", () => {
  terminals().add();
  terminals().select(AGENT_TAB);
  restart();
  expect(terminals().active).toBe(AGENT_TAB);

  terminals().close(terminals().tabs[0].key);
  restart();
  expect(terminals().tabs).toEqual([]);
});

it("opens a terminal in a copy, which is not opened again after a restart", () => {
  terminals().add();
  terminals().prepare(project(2), 12, "npm install");
  expect(terminals().tabs.map((x) => [x.projectId, x.session])).toEqual([[1, null], [2, 12]]);
  expect(terminals().active).toBe(terminals().tabs[1].key);

  restart();
  expect(terminals().tabs.map((x) => [x.projectId, x.session])).toEqual([[1, null]]);
  expect(terminals().active).toBe(AGENT_TAB);
});
