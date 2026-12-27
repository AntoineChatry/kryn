import { create } from "zustand";
import { ipc, type Agent, type AgentRole, type AgentSpec, type Route, type ToolInfo } from "@/lib/ipc";
import { useProjects } from "./projects";

interface AgentsState {
  /** Presets first, then the agents of the user. */
  agents: Agent[];
  /** Every tool an agent can have. */
  tools: ToolInfo[];
  /** Chosen for the sessions without agent; `null`: not read yet. */
  assistantTools: string[] | null;
  /** Model of each type of task. */
  routes: Route[];
  /** Forms not saved yet, by agent id: they survive a change of agent or screen. */
  edits: Partial<Record<number | "new", AgentSpec>>;
  /** `null`: forget the changes. */
  edit(key: number | "new", spec: AgentSpec | null): void;
  load(): Promise<void>;
  /** Throws the backend error (shown by the form). */
  save(id: number | null, spec: AgentSpec): Promise<Agent>;
  remove(id: number): Promise<void>;
  /** `null`: back to the default model. Throws the backend error. */
  setRoute(role: AgentRole, model: Omit<Route, "role"> | null): Promise<void>;
}

export const useAgents = create<AgentsState>((set, get) => ({
  agents: [],
  tools: [],
  assistantTools: null,
  routes: [],
  edits: {},

  edit(key, spec) {
    set((s) => {
      const { [key]: _old, ...edits } = s.edits;
      return { edits: spec ? { ...edits, [key]: spec } : edits };
    });
  },

  async load() {
    set({ agents: await ipc.agentsList(), tools: await ipc.agentsTools(), routes: await ipc.routingList(), assistantTools: await ipc.agentsAssistantTools() });
  },

  async save(id, spec) {
    const saved = await ipc.agentsSave(id, spec);
    set({ agents: await ipc.agentsList() });
    get().edit(id ?? "new", null);
    return saved;
  },

  async remove(id) {
    await ipc.agentsDelete(id);
    get().edit(id, null);
    set({ agents: await ipc.agentsList() });
    // Those that preferred it no longer do.
    await useProjects.getState().reload();
  },

  async setRoute(role, model) {
    set({ routes: await ipc.routingSet(role, model) });
  },
}));
