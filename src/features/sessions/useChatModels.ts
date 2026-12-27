import { useEffect, useMemo } from "react";
import type { Preferred, Proposed } from "@/lib/agent-model";
import type { ModelInfo, ProviderConfig } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { useProviders } from "@/stores/providers";
import type { LastModel } from "@/stores/sessions";

export interface ProviderModels {
  provider: ProviderConfig;
  /** Models usable in a chat (chat or unknown kind); `null` while loading. */
  models: ModelInfo[] | null;
  error: string | null;
}

/**
 * Whether Antigravity is among the models: it only answers in the conversations that the user creates with it.
 * "alone": for what starts or goes on by itself, which is not for ChatGPT either.
 */
export type WithAgy = "without" | "with" | "only" | "alone";

/** Chat-capable models of every enabled provider, loaded on first use. */
export function useChatModels(agy: WithAgy = "without"): ProviderModels[] {
  const all = useProviders((s) => s.providers);
  const providers = useMemo(() => all.filter((p) => agy === "with" || ((p.kind === "antigravity") === (agy === "only") && !(agy === "alone" && p.kind === "chatgpt"))), [all, agy]);
  const models = useProviders((s) => s.models);
  const loadModels = useProviders((s) => s.loadModels);

  useEffect(() => {
    for (const p of providers) if (p.enabled && !models[p.id]) void loadModels(p.id);
  }, [providers, models, loadModels]);

  return providers
    .filter((p) => p.enabled)
    .map((provider) => {
      const e = models[provider.id];
      if (!e || e.loading) return { provider, models: null, error: null };
      if ("error" in e) return { provider, models: [], error: e.error };
      return { provider, models: e.data.filter((m) => m.kind === "chat" || m.kind === "unknown"), error: null };
    });
}

/** Whether the model is given tools; `null`: nobody says (or not known yet), so it is not. */
export function useSupportsTools(providerId: number, model: string): boolean | null {
  const e = useProviders((s) => s.models[providerId]);
  if (!e || e.loading || "error" in e) return null;
  const m = e.data.find((m) => m.id === model);
  return m?.toolsSetting ?? m?.supportsTools ?? null;
}

export const modelKey = (providerId: number, model: string) => `${providerId}::${model}`;

export function parseModelKey(key: string): { providerId: number; model: string } | null {
  const i = key.indexOf("::");
  if (i < 0) return null;
  return { providerId: Number(key.slice(0, i)), model: key.slice(i + 2) };
}

/** A model proposed for what starts by itself: not one of ChatGPT (see `WithAgy`). */
export function forAlone(p: Proposed | null): Proposed | null {
  const kind = p && useProviders.getState().providers.find((x) => x.id === p.model.providerId)?.kind;
  return kind === "chatgpt" ? null : p;
}

/** What the project prefers, for what starts by itself: its model is as if not chosen if it is one of ChatGPT. */
export function preferredAlone(project?: Preferred | null): Preferred | null {
  if (!project?.preferredModel || forAlone({ model: project.preferredModel, source: "project" })) return project ?? null;
  return { ...project, preferredModel: null };
}

/** Model preferred in the project, otherwise the default one (star in Providers), otherwise the last one used. */
export function usualModel(project?: Preferred | null): Proposed | null {
  if (project?.preferredModel) return { model: project.preferredModel, source: "project" };
  const chosen = settings.get<LastModel | null>(KEYS.defaultModel, null);
  if (chosen) return { model: chosen, source: "default" };
  const last = settings.get<LastModel | null>(KEYS.lastModel, null);
  return last && { model: last, source: "last" };
}
