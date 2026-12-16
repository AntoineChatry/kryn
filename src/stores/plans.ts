import { create } from "zustand";
import { errorMessage, ipc, type Plan, type TaskInput } from "@/lib/ipc";
import { content, keptEdits } from "@/lib/plans";

interface Draft {
  title: string;
  tasks: TaskInput[];
  /** `content` of the plan they were made on. */
  base: string;
}

/** Last `refresh`: an older answer is ignored. */
let asked = 0;

interface PlansState {
  /** Project whose plans are listed. */
  projectId: number | null;
  /** The last one first; `null` while loading. */
  plans: Plan[] | null;
  /** `null`: the form of a new plan. */
  selectedId: number | null;
  /** Changes of drafts not saved yet, by plan: they survive a change of screen. */
  edits: Partial<Record<number, Draft>>;
  /** Text of a new plan not sent yet. */
  request: string;
  error: string | null;
  /** Incremented when a plan changes, any project (Dashboard refresh). */
  tick: number;

  loadProject(projectId: number): Promise<void>;
  /** Something may have changed: a plan, or the session of a task. */
  refresh(): Promise<void>;
  select(id: number | null): void;
  edit(id: number, draft: Draft | null): void;
  setRequest(text: string): void;
  create(agentId: number, providerId: number, model: string): Promise<void>;
  /** Saves the changes of a draft. Returns whether it is saved. */
  save(id: number): Promise<boolean>;
  /** Runs an action on a plan, then shows its result or its error. */
  act(action: () => Promise<unknown>): Promise<void>;
}

export const usePlans = create<PlansState>((set, get) => ({
  projectId: null,
  plans: null,
  selectedId: null,
  edits: {},
  request: "",
  error: null,
  tick: 0,

  async loadProject(projectId) {
    if (projectId !== get().projectId) set({ projectId, plans: null, selectedId: null, request: "", error: null });
    const first = get().plans === null;
    await get().refresh();
    if (first && get().projectId === projectId) set({ selectedId: get().plans?.[0]?.id ?? null });
  },

  async refresh() {
    set((s) => ({ tick: s.tick + 1 }));
    const { projectId } = get();
    if (projectId === null) return;
    const mine = ++asked;
    try {
      const plans = await ipc.plansList(projectId);
      if (get().projectId !== projectId || mine !== asked) return;
      set((s) => ({ plans, edits: keptEdits(s.edits, plans) }));
    } catch (e) {
      set({ error: errorMessage(e) });
    }
  },

  select: (selectedId) => set({ selectedId, error: null }),

  edit(id, draft) {
    set((s) => {
      const { [id]: _old, ...edits } = s.edits;
      return { edits: draft ? { ...edits, [id]: draft } : edits };
    });
  },

  setRequest: (request) => set({ request }),

  async create(agentId, providerId, model) {
    const { projectId, request } = get();
    if (projectId === null) return;
    await get().act(async () => {
      const plan = await ipc.plansCreate(projectId, agentId, providerId, model, request);
      if (get().projectId === projectId) set({ request: "", selectedId: plan.id });
    });
  },

  async save(id) {
    const draft = get().edits[id];
    if (!draft) return true;
    try {
      const saved = await ipc.plansSave(id, draft.title, draft.tasks);
      const now = get().edits[id];
      // What was typed meanwhile is not saved yet.
      const same = now === draft;
      get().edit(id, same || !now ? null : { ...now, base: content(saved) });
      set({ error: null });
      await get().refresh();
      return same;
    } catch (e) {
      set({ error: errorMessage(e) });
      return false;
    }
  },

  async act(action) {
    set({ error: null });
    try {
      await action();
    } catch (e) {
      set({ error: errorMessage(e) });
    }
    await get().refresh();
  },
}));
