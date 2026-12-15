import { create } from "zustand";
import { Terminal } from "@/features/terminal/terminal";
import { KEYS, settings } from "@/lib/settings";
import { useProjects } from "@/stores/projects";

export interface TerminalTab {
  key: number;
  /** Project whose folder it was opened in. */
  project: string | null;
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
  close(key: number): void;
  select(tab: PanelTab): void;
  setOpen(open: boolean): void;
}

let lastKey = 0;

export const useTerminals = create<TerminalsState>((set, get) => ({
  tabs: [],
  active: AGENT_TAB,
  open: true,

  add() {
    const { currentId, projects } = useProjects.getState();
    const project = projects.find((p) => p.id === currentId) ?? null;
    const key = ++lastKey;
    const terminal = new Terminal(project?.id ?? null, (code) => {
      // Left with "exit": nothing to read. Otherwise the last messages stay.
      if (code === 0) get().close(key);
      else set((s) => ({ tabs: s.tabs.map((x) => (x.key === key ? { ...x, ended: true } : x)) }));
    });
    set((s) => ({ tabs: [...s.tabs, { key, project: project?.name ?? null, terminal, ended: false }], active: key }));
    get().setOpen(true);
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
}));
