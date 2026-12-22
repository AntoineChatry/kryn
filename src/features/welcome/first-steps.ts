import type { ProviderModels } from "@/features/sessions/useChatModels";
import { KEYS, settings } from "@/lib/settings";
import type { LastModel } from "@/stores/sessions";
import { useUi } from "@/stores/ui";

/** Whether to show the first steps. `saved`: `true` once shown, `false` once over, `null` before. */
export const isWelcome = (saved: boolean | null, providers: number, projects: number) => saved ?? (providers === 0 || projects === 0);

const setWelcome = (on: boolean) => {
  useUi.getState().setWelcome(on);
  settings.set(KEYS.welcome, on);
};

/** At startup. Kept, so that removing the last project later does not bring the first steps back. */
export const startWelcome = (providers: number, projects: number) =>
  setWelcome(isWelcome(settings.get<boolean | null>(KEYS.welcome, null), providers, projects));

export const endWelcome = () => setWelcome(false);

/**
 * The model proposed for the first request: the usual one, the only one, or one already loaded that
 * can use tools. Otherwise the user chooses: nothing tells which one suits the computer or the budget.
 */
export function proposedModel(groups: ProviderModels[], usual: LastModel | null): LastModel | null {
  const all = groups.flatMap((g) => (g.models ?? []).map((m) => ({ providerId: g.provider.id, m })));
  const found =
    all.find((x) => x.providerId === usual?.providerId && x.m.id === usual.model) ??
    (all.length === 1 ? all[0] : all.find((x) => x.m.loaded && (x.m.toolsSetting ?? x.m.supportsTools)));
  return found ? { providerId: found.providerId, model: found.m.id } : null;
}
