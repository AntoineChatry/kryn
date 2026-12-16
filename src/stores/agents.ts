import { create } from "zustand";
import { ipc, type Agent, type AgentSpec, type ToolInfo } from "@/lib/ipc";

interface AgentsState {
  /** Presets first, then the agents of the user. */
  agents: Agent[];
  /** Every tool an agent can have. */
  tools: ToolInfo[];
  /** Forms not saved yet, by agent id: they survive a change of agent or screen. */
  edits: Partial<Record<number | "new", AgentSpec>>;
  /** `null`: forget the changes. */
  edit(key: number | "new", spec: AgentSpec | null): void;
  load(): Promise<void>;
  /** Throws the backend error (shown by the form). */
  save(id: number | null, spec: AgentSpec): Promise<Agent>;
  remove(id: number): Promise<void>;
}

export const useAgents = create<AgentsState>((set, get) => ({
  agents: [],
  tools: [],
  edits: {},

  edit(key, spec) {
    set((s) => {
      const { [key]: _old, ...edits } = s.edits;
      return { edits: spec ? { ...edits, [key]: spec } : edits };
    });
  },

  async load() {
    set({ agents: await ipc.agentsList(), tools: await ipc.agentsTools() });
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
  },
}));
