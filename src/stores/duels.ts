import { create } from "zustand";
import { errorMessage, ipc, type Duel, type DuelInput } from "@/lib/ipc";
import { useSessions } from "./sessions";

interface DuelsState {
  /** Project whose duels are listed. */
  projectId: number | null;
  /** The last one first. */
  duels: Duel[];
  /** Duel shown in place of the conversation. */
  shownId: number | null;
  /** Request of a new duel, kept while another view is shown. */
  request: string;
  error: string | null;

  loadProject(projectId: number | null): Promise<void>;
  /** A duel changed: its sessions may be new too. */
  refresh(): Promise<void>;
  show(id: number | null): void;
  setRequest(request: string): void;
  /** Whether it started. */
  create(input: DuelInput): Promise<boolean>;
  /** Runs an action, then shows its result or its error. Returns whether it went well. */
  act(action: () => Promise<unknown>): Promise<boolean>;
}

/** Last `refresh`: an older answer is ignored. */
let asked = 0;

export const useDuels = create<DuelsState>((set, get) => ({
  projectId: null,
  duels: [],
  shownId: null,
  request: "",
  error: null,

  async loadProject(projectId) {
    if (projectId !== get().projectId) set({ projectId, duels: [], shownId: null, request: "", error: null });
    await get().refresh();
  },

  async refresh() {
    const { projectId } = get();
    if (projectId === null) return;
    const mine = ++asked;
    try {
      const [duels] = await Promise.all([ipc.duelsList(projectId), useSessions.getState().refresh()]);
      if (get().projectId === projectId && mine === asked) set({ duels });
    } catch (e) {
      set({ error: errorMessage(e) });
    }
  },

  show: (shownId) => set({ shownId, error: null }),
  setRequest: (request) => set({ request }),

  async create(input) {
    let id: number | null = null;
    const done = await get().act(async () => (id = await ipc.duelsCreate(input)));
    if (done && get().projectId === input.projectId) set({ shownId: id, request: "" });
    return done;
  },

  async act(action) {
    set({ error: null });
    let done = true;
    try {
      await action();
    } catch (e) {
      done = false;
      set({ error: errorMessage(e) });
    }
    await get().refresh();
    return done;
  },
}));
