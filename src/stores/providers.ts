import { create } from "zustand";
import {
  errorMessage,
  ipc,
  type Health,
  type ModelInfo,
  type ProviderConfig,
  type ProviderInput,
  type ProviderRuntime,
} from "@/lib/ipc";
import { useAgents } from "./agents";
import { useProjects } from "./projects";

export type Async<T> = { loading: true } | { loading: false; data: T } | { loading: false; error: string };

/** Runtime state refresh period (bottom of the sidebar). The backend asks remote servers less often. */
export const RUNTIME_REFRESH_MS = 30_000;

interface ProvidersState {
  providers: ProviderConfig[];
  health: Record<number, Async<Health>>;
  models: Record<number, Async<ModelInfo[]>>;
  /** `null` until the first refresh. */
  runtime: ProviderRuntime[] | null;

  load(): Promise<void>;
  /** Throws the backend error (shown by the form). */
  save(input: ProviderInput): Promise<ProviderConfig>;
  remove(id: number): Promise<void>;
  setSecret(id: number, value: string | null): Promise<void>;
  test(id: number): Promise<void>;
  loadModels(id: number): Promise<void>;
  /** After a change of the "tools" parameter of a model. */
  toolsSettingChanged(id: number, model: string, value: boolean | null): void;
  /** `force`: ask the remote servers again too. */
  refreshRuntime(force?: boolean): Promise<void>;
}

export const useProviders = create<ProvidersState>((set, get) => {
  const replace = (p: ProviderConfig) =>
    set((s) => ({ providers: s.providers.map((x) => (x.id === p.id ? p : x)) }));

  return {
    providers: [],
    health: {},
    models: {},
    runtime: null,

    async load() {
      set({ providers: await ipc.providersList() });
      void get().refreshRuntime();
    },

    async save(input) {
      const saved = await ipc.providersUpsert(input);
      set({ providers: await ipc.providersList() });
      // Address or kind may have changed: previous results no longer apply.
      set((s) => {
        const { [saved.id]: _h, ...health } = s.health;
        const { [saved.id]: _m, ...models } = s.models;
        return { health, models };
      });
      void get().refreshRuntime();
      return saved;
    },

    async remove(id) {
      await ipc.providersDelete(id);
      // The agents and the projects that had one of its models no longer have one.
      await useAgents.getState().load();
      await useProjects.getState().reload();
      set({ providers: await ipc.providersList() });
      void get().refreshRuntime();
    },

    async setSecret(id, value) {
      replace(await ipc.providersSetSecret(id, value));
      // What was read with the previous key is out of date.
      if (get().providers.find((p) => p.id === id)?.enabled) {
        void get().test(id);
        void get().loadModels(id);
      }
      void get().refreshRuntime(true);
    },

    async test(id) {
      set((s) => ({ health: { ...s.health, [id]: { loading: true } } }));
      try {
        const data = await ipc.providersTest(id);
        set((s) => ({ health: { ...s.health, [id]: { loading: false, data } } }));
      } catch (e) {
        set((s) => ({ health: { ...s.health, [id]: { loading: false, error: errorMessage(e) } } }));
      }
    },

    async loadModels(id) {
      set((s) => ({ models: { ...s.models, [id]: { loading: true } } }));
      try {
        const data = await ipc.providersModels(id);
        set((s) => ({ models: { ...s.models, [id]: { loading: false, data } } }));
      } catch (e) {
        set((s) => ({ models: { ...s.models, [id]: { loading: false, error: errorMessage(e) } } }));
      }
    },

    toolsSettingChanged(id, model, toolsSetting) {
      set((s) => {
        const e = s.models[id];
        if (!e || e.loading || "error" in e) return {};
        const data = e.data.map((m) => (m.id === model ? { ...m, toolsSetting } : m));
        return { models: { ...s.models, [id]: { loading: false, data } } };
      });
    },

    async refreshRuntime(force = false) {
      try {
        set({ runtime: await ipc.runtimeStatus(force) });
      } catch {
        // Storage errors are already reported by the top bar; keep the last state.
      }
    },
  };
});
