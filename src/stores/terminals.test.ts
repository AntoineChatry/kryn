import { beforeEach, expect, it, vi } from "vitest";
import { useProjects } from "@/stores/projects";
import { AGENT_TAB, useTerminals } from "./terminals";

const fake = vi.hoisted(() => ({
  stored: {} as Record<string, unknown>,
  exits: [] as ((code: number) => void)[],
  /** Shell given to each terminal. */
  shells: [] as (string | null)[],
  installed: async () => ["powershell", "cmd", "bash"],
}));

vi.mock("@/features/terminal/terminal", () => ({
  Terminal: class {
    constructor(_projectId: number | null, shell: string | null, onExit: (code: number) => void) {
      fake.shells.push(shell);
      fake.exits.push(onExit);
    }
    close() {}
  },
}));
vi.mock("@/lib/settings", () => ({
  KEYS: { terminalOpen: "open", terminalTabs: "tabs", terminalShell: "shell" },
  settings: {
    get: (key: string, fallback: unknown) => fake.stored[key] ?? fallback,
    set: (key: string, value: unknown) => (fake.stored[key] = value),
  },
}));

vi.mock("@/lib/ipc", () => ({ ipc: { terminalShells: () => fake.installed() } }));

const project = (id: number) =>
  ({ id, name: `p${id}`, path: "", createdAt: "", lastOpenedAt: null, setupCommand: null }) as never;
const terminals = () => useTerminals.getState();

/** Kryn starts again with what is stored. */
function restart() {
  const stored = structuredClone(fake.stored);
  useTerminals.setState({ tabs: [], active: AGENT_TAB, shells: [], shell: null });
  fake.stored = stored;
  fake.exits = [];
  fake.shells = [];
  terminals().restore();
}

beforeEach(() => {
  useTerminals.setState({ tabs: [], active: AGENT_TAB, shells: [], shell: null });
  fake.stored = {};
  fake.exits = [];
  fake.shells = [];
  fake.installed = async () => ["powershell", "cmd", "bash"];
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

it("opens the shell chosen last, and each tab again with its own", async () => {
  terminals().add();
  terminals().addWith("cmd");
  terminals().addWith("bash");
  terminals().add();
  // The command of preparation of a project is written for the default one.
  terminals().prepare(project(2), 12, "npm install");
  expect(terminals().tabs.map((x) => x.shell)).toEqual([null, "cmd", "bash", "bash", null]);
  expect(fake.shells).toEqual([null, "cmd", "bash", "bash", null]);
  terminals().close(terminals().tabs[1].key);

  restart();
  await terminals().loadShells();
  expect(terminals().tabs.map((x) => x.shell)).toEqual([null, "bash", "bash"]);
  expect(fake.shells).toEqual([null, "bash", "bash"]);
  expect(terminals().shells).toEqual(["powershell", "cmd", "bash"]);
  terminals().add();
  expect(fake.shells.at(-1)).toBe("bash");
});

it("goes back to the default shell when the one chosen is no longer installed", async () => {
  terminals().addWith("bash");
  fake.installed = async () => ["powershell", "cmd"];
  restart();
  await terminals().loadShells();
  terminals().add();
  // The tab opened with it does not change: it says that this shell is missing.
  expect(terminals().tabs.map((x) => x.shell)).toEqual(["bash", null]);

  fake.installed = () => Promise.reject(new Error("no list"));
  await terminals().loadShells();
  expect(terminals().shells).toEqual([]);
});

it("reads the tabs of the version without shells, and leaves out what is not one", () => {
  fake.stored = { tabs: { projects: [1, null], active: 1 } };
  terminals().restore();
  expect(terminals().tabs.map((x) => [x.projectId, x.shell])).toEqual([[1, null], [null, null]]);
  expect(terminals().active).toBe(terminals().tabs[1].key);

  for (const shells of [null, 3, "cmd", {}, ["zsh", 4], [null, "toString"]]) {
    useTerminals.setState({ tabs: [], active: AGENT_TAB, shell: "cmd" });
    fake.stored = { tabs: { projects: [1, null], active: 1, shells }, shell: "zsh" };
    terminals().restore();
    expect(terminals().tabs.map((x) => x.shell)).toEqual([null, null]);
    expect(terminals().shell).toBeNull();
  }
});
