import { create } from "zustand";
import { ipc, type McpInput, type McpServer } from "@/lib/ipc";
import { useAgents } from "./agents";
import { useSessions } from "./sessions";

interface McpState {
  servers: McpServer[];
  load(): Promise<void>;
  /** Throws the backend error (shown by the form). */
  save(input: McpInput): Promise<number>;
  restart(id: number): Promise<void>;
  remove(id: number): Promise<void>;
  signIn(id: number, page: string): Promise<void>;
  signOut(id: number): Promise<void>;
}

export const useMcp = create<McpState>((set, get) => ({
  servers: [],

  async load() {
    set({ servers: await ipc.mcpList() });
  },

  async save(input) {
    try {
      return await ipc.mcpSave(input);
    } finally {
      await get().load();
    }
  },

  async restart(id) {
    await ipc.mcpRestart(id);
    await get().load();
  },

  async signIn(id, page) {
    await ipc.mcpSignIn(id, page);
    await get().load();
  },

  async signOut(id) {
    await ipc.mcpSignOut(id);
    await get().load();
  },

  async remove(id) {
    const name = get().servers.find((s) => s.id === id)?.name;
    try {
      await ipc.mcpDelete(id);
      // The agents no longer have its tools, nor must the forms not saved yet.
      const { edits, edit } = useAgents.getState();
      for (const [key, spec] of Object.entries(edits)) {
        if (!spec) continue;
        const tools = spec.tools.filter((tool) => !tool.startsWith(`${name}__`));
        if (tools.length < spec.tools.length) edit(key === "new" ? "new" : Number(key), { ...spec, tools });
      }
      // Nor do the sessions without agent.
      useSessions.setState((st) => ({
        sessions: st.sessions.map((s) => ({ ...s, mcpTools: s.mcpTools.filter((tool) => !tool.startsWith(`${name}__`)) })),
      }));
    } finally {
      await useAgents.getState().load();
      await get().load();
    }
  },
}));
