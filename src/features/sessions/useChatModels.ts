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

/** Chat-capable models of every enabled provider, loaded on first use. `localOnly`: without those that run elsewhere. */
export function useChatModels(agy: WithAgy = "without", localOnly = false): ProviderModels[] {
  const all = useProviders((s) => s.providers);
  const providers = useMemo(() => all.filter((p) => (!localOnly || p.local) && (agy === "with" || ((p.kind === "antigravity") === (agy === "only") && !(agy === "alone" && p.kind === "chatgpt")))), [all, agy, localOnly]);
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
      return { provider, models: e.data.filter((m) => (m.kind === "chat" || m.kind === "unknown") && !(localOnly && m.remote)), error: null };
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

/** A model proposed in this project: not a remote one if it only uses local models. */
export function allowed(p: Proposed | null, project?: Preferred | null): Proposed | null {
  if (!p || !project?.localOnly) return p;
  const { providers, models } = useProviders.getState();
  if (providers.find((x) => x.id === p.model.providerId)?.local === false) return null;
  const e = models[p.model.providerId];
  return e && "data" in e && e.data.find((m) => m.id === p.model.model)?.remote ? null : p;
}

/** The same for what starts by itself: not one of ChatGPT either (see `WithAgy`). */
export function forAlone(p: Proposed | null, project?: Preferred | null): Proposed | null {
  const kind = p && useProviders.getState().providers.find((x) => x.id === p.model.providerId)?.kind;
  return kind === "chatgpt" ? null : allowed(p, project);
}

/** What the project prefers: its model is as if not chosen if `usable` refuses it. */
function preferredIf(usable: typeof allowed, project?: Preferred | null): Preferred | null {
  if (!project?.preferredModel || usable({ model: project.preferredModel, source: "project" }, project)) return project ?? null;
  return { ...project, preferredModel: null };
}

export const preferredAllowed = (project?: Preferred | null) => preferredIf(allowed, project);
export const preferredAlone = (project?: Preferred | null) => preferredIf(forAlone, project);

/** Model preferred in the project, otherwise the default one (star in Providers), otherwise the last one used: the first that the project allows. */
export function usualModel(project?: Preferred | null): Proposed | null {
  const chosen = settings.get<LastModel | null>(KEYS.defaultModel, null);
  const last = settings.get<LastModel | null>(KEYS.lastModel, null);
  return (
    allowed(project?.preferredModel ? { model: project.preferredModel, source: "project" } : null, project) ??
    allowed(chosen && { model: chosen, source: "default" }, project) ??
    allowed(last && { model: last, source: "last" }, project)
  );
}
