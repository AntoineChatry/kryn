import { useEffect } from "react";
import type { ModelInfo, ProviderConfig } from "@/lib/ipc";
import { useProviders } from "@/stores/providers";

export interface ProviderModels {
  provider: ProviderConfig;
  /** Models usable in a chat (chat or unknown kind); `null` while loading. */
  models: ModelInfo[] | null;
  error: string | null;
}

/** Chat-capable models of every enabled provider, loaded on first use. */
export function useChatModels(): ProviderModels[] {
  const providers = useProviders((s) => s.providers);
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
