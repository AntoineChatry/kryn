import { create } from "zustand";
import { Terminal } from "@/features/terminal/terminal";
import { KEYS, settings } from "@/lib/settings";
import type { Project } from "@/lib/ipc";
import { useProjects } from "@/stores/projects";

export interface TerminalTab {
  key: number;
  projectId: number | null;
  /** Project whose folder it was opened in. */
  project: string | null;
  /** Session in whose copy it prepares the project. */
  session: number | null;
  terminal: Terminal;
  ended: boolean;
}

/** Tab of the commands of the agent, next to the terminals of the user. */
export const AGENT_TAB = "agent";
export type PanelTab = number | typeof AGENT_TAB;

interface TerminalsState {
  tabs: TerminalTab[];
  active: PanelTab;
  /** The panel is wanted. It is only shown if it has a tab. */
  open: boolean;

  add(): void;
  /** Opens a terminal in the copy of `session` and types the command of preparation of `project` in it. */
  prepare(project: Project, session: number, command: string): void;
  /** Opens the tabs of the last time again. To call once the settings and the projects are loaded. */
  restore(): void;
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
}

let lastKey = 0;

export const useTerminals = create<TerminalsState>((set, get) => {
  const newTab = (project: Project | null, copy: { session: number; command: string } | null = null): TerminalTab => {
    const key = ++lastKey;
    const terminal = new Terminal(
      project?.id ?? null,
      (code) => {
        // Left with "exit": nothing to read. Otherwise the last messages stay.
        if (code === 0) get().close(key);
        else set((s) => ({ tabs: s.tabs.map((x) => (x.key === key ? { ...x, ended: true } : x)) }));
      },
      copy,
    );
    const session = copy?.session ?? null;
    return { key, projectId: project?.id ?? null, project: project?.name ?? null, session, terminal, ended: false };
  };

  return {
    tabs: [],
    active: AGENT_TAB,
    open: true,

    add() {
      const { currentId, projects } = useProjects.getState();
      const project = projects.find((p) => p.id === currentId) ?? null;
      const tab = newTab(project);
      set((s) => ({ tabs: [...s.tabs, tab], active: tab.key }));
      get().setOpen(true);
    },

    prepare(project, session, command) {
      const tab = newTab(project, { session, command });
      set((s) => ({ tabs: [...s.tabs, tab], active: tab.key }));
      get().setOpen(true);
    },

    restore() {
      const saved = settings.get<SavedTabs | null>(KEYS.terminalTabs, null);
      // A damaged value must not keep Kryn from starting.
      if (!Array.isArray(saved?.projects) || get().tabs.length > 0) return;
      const { projects } = useProjects.getState();
      let active: PanelTab = AGENT_TAB;
      const tabs = saved.projects.flatMap((id, i) => {
        const project = projects.find((p) => p.id === id) ?? null;
        // Its project was removed from Kryn.
        if (id !== null && !project) return [];
        const tab = newTab(project);
        if (i === saved.active) active = tab.key;
        return [tab];
      });
      set({ tabs, active });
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
  // A copy may be gone the next time: its terminals are not opened again.
  const kept = tabs.filter((x) => x.session === null);
  const i = kept.findIndex((x) => x.key === active);
  const saved: SavedTabs = { projects: kept.map((x) => x.projectId), active: i < 0 ? null : i };
  settings.set(KEYS.terminalTabs, saved);
});
