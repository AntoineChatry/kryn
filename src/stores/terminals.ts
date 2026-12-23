import { create } from "zustand";
import { Terminal } from "@/features/terminal/terminal";
import { KEYS, settings } from "@/lib/settings";
import { ipc, type Project, type Shell } from "@/lib/ipc";
import { useProjects } from "@/stores/projects";

export interface TerminalTab {
  key: number;
  projectId: number | null;
  /** Project whose folder it was opened in. */
  project: string | null;
  /** Session in whose copy it was opened. */
  session: number | null;
  /** `null`: the default one. */
  shell: Shell | null;
  /** Command of the project it runs instead of a shell. */
  command: string | null;
  /** Of the server that this command started. */
  address: string | null;
  terminal: Terminal;
  ended: boolean;
}

/** Tab of the commands of the agent, next to the terminals of the user. */
export const AGENT_TAB = "agent";
export type PanelTab = number | typeof AGENT_TAB;

/** Names of products, not translated. */
export const SHELL_NAMES: Record<Shell, string> = {
  pwsh: "PowerShell 7",
  powershell: "Windows PowerShell",
  cmd: "cmd",
  bash: "Git Bash",
};

interface TerminalsState {
  tabs: TerminalTab[];
  active: PanelTab;
  /** The panel is wanted. It is only shown if it has a tab. */
  open: boolean;
  /** The installed shells, empty until they are known. */
  shells: Shell[];
  /** The one of the next terminals, chosen by the user. `null`: the default one. */
  shell: Shell | null;

  add(): void;
  /** Opens a terminal with `shell`, which becomes the one of the next terminals. */
  addWith(shell: Shell): void;
  /** Opens a terminal in the copy of `session` and types the command of preparation of `project` in it. */
  prepare(project: Project, session: number, command: string): void;
  /**
   * Launches a command of the project, in the copy of `session` if there is one. Already running,
   * it is only shown; ended, it starts again in the same tab.
   */
  run(project: Project, session: number | null, command: string): void;
  /** Opens the tabs of the last time again. To call once the settings and the projects are loaded. */
  restore(): void;
  /** Looks for the installed shells. To call after `restore`: the one chosen may be gone. */
  loadShells(): Promise<void>;
  close(key: number): void;
  select(tab: PanelTab): void;
  setOpen(open: boolean): void;
}

/** Tabs as stored: never what they displayed, which may hold secrets. */
interface SavedTabs {
  /** Project of each tab, in order (`null`: folder of the user). */
  projects: (number | null)[];
  /** Position of the tab on screen, `null` for the one of the agent. */
  active: number | null;
  /** Shell of each tab, in the same order. Absent before the choice of the shell existed. */
  shells?: (Shell | null)[];
}

/** `null` when it is not one: the default one. */
const readShell = (v: unknown) => (typeof v === "string" && Object.hasOwn(SHELL_NAMES, v) ? (v as Shell) : null);

let lastKey = 0;

export const useTerminals = create<TerminalsState>((set, get) => {
  const newTab = (
    project: Project | null,
    shell: Shell | null,
    copy: { session: number; command: string } | null = null,
  ): TerminalTab => {
    const key = ++lastKey;
    const terminal = new Terminal(
      project?.id ?? null,
      shell,
      (code) => {
        // Left with "exit": nothing to read. Otherwise the last messages stay.
        if (code === 0) get().close(key);
        else set((s) => ({ tabs: s.tabs.map((x) => (x.key === key ? { ...x, ended: true } : x)) }));
      },
      copy,
    );
    const session = copy?.session ?? null;
    return { key, projectId: project?.id ?? null, project: project?.name ?? null, session, shell, command: null, address: null, terminal, ended: false };
  };

  const launch = (key: number, project: Project, session: number | null, command: string): TerminalTab => {
    const change = (now: Partial<TerminalTab>) =>
      set((s) => ({ tabs: s.tabs.map((x) => (x.key === key && x.terminal === terminal ? { ...x, ...now } : x)) }));
    // Its tab stays in every case: the user did not ask for its end. A server that ended has no address.
    const onExit = () => change({ ended: true, address: null });
    const terminal: Terminal = new Terminal(project.id, null, onExit, null, { session, command, onAddress: (address) => change({ address }) });
    return { key, projectId: project.id, project: project.name, session, shell: null, command, address: null, terminal, ended: false };
  };

  return {
    tabs: [],
    active: AGENT_TAB,
    open: true,
    shells: [],
    shell: null,

    add() {
      const { currentId, projects } = useProjects.getState();
      const project = projects.find((p) => p.id === currentId) ?? null;
      const tab = newTab(project, get().shell);
      set((s) => ({ tabs: [...s.tabs, tab], active: tab.key }));
      get().setOpen(true);
    },

    addWith(shell) {
      set({ shell });
      settings.set(KEYS.terminalShell, shell);
      get().add();
    },

    prepare(project, session, command) {
      const tab = newTab(project, null, { session, command });
      set((s) => ({ tabs: [...s.tabs, tab], active: tab.key }));
      get().setOpen(true);
    },

    run(project, session, command) {
      const there = get().tabs.find((x) => x.command === command && x.projectId === project.id && x.session === session);
      const key = there?.key ?? ++lastKey;
      if (!there) {
        const tab = launch(key, project, session, command);
        set((s) => ({ tabs: [...s.tabs, tab] }));
      } else if (there.ended) {
        const tab = launch(key, project, session, command);
        set((s) => ({ tabs: s.tabs.map((x) => (x.key === key ? tab : x)) }));
        there.terminal.close();
      }
      set({ active: key });
      get().setOpen(true);
    },

    restore() {
      set({ shell: readShell(settings.get<unknown>(KEYS.terminalShell, null)) });
      const saved = settings.get<SavedTabs | null>(KEYS.terminalTabs, null);
      // A damaged value must not keep Kryn from starting.
      if (!Array.isArray(saved?.projects) || get().tabs.length > 0) return;
      const { projects } = useProjects.getState();
      let active: PanelTab = AGENT_TAB;
      const tabs = saved.projects.flatMap((id, i) => {
        const project = projects.find((p) => p.id === id) ?? null;
        // Its project was removed from Kryn.
        if (id !== null && !project) return [];
        const tab = newTab(project, readShell(saved.shells?.[i]));
        if (i === saved.active) active = tab.key;
        return [tab];
      });
      set({ tabs, active });
    },

    async loadShells() {
      // Without the list, there is only no choice.
      const shells: Shell[] = await ipc.terminalShells().catch(() => []);
      const { shell } = get();
      set({ shells, shell: shell && shells.includes(shell) ? shell : null });
    },

    close(key) {
      const { tabs, active } = get();
      const i = tabs.findIndex((x) => x.key === key);
      if (i < 0) return;
      const rest = tabs.filter((x) => x.key !== key);
      set({ tabs: rest, active: active === key ? (rest[Math.min(i, rest.length - 1)]?.key ?? AGENT_TAB) : active });
      tabs[i].terminal.close();
    },

    select: (active) => set({ active }),

    setOpen(open) {
      if (open === get().open) return;
      set({ open });
      settings.set(KEYS.terminalOpen, open);
    },
  };
});

useTerminals.subscribe(({ tabs, active }, before) => {
  if (tabs === before.tabs && active === before.active) return;
  // A copy may be gone the next time: its terminals are not opened again. Nor is a command
  // launched without the user.
  const kept = tabs.filter((x) => x.session === null && x.command === null);
  const i = kept.findIndex((x) => x.key === active);
  const saved: SavedTabs = {
    projects: kept.map((x) => x.projectId),
    active: i < 0 ? null : i,
    shells: kept.map((x) => x.shell),
  };
  settings.set(KEYS.terminalTabs, saved);
});
