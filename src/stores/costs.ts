import { create } from "zustand";
import { NO_COSTS, readCosts, type Costs } from "@/lib/cost";
import { KEYS, settings } from "@/lib/settings";

interface CostsState {
  costs: Costs;
  /** From the settings, at startup. */
  load(): void;
  change(c: Costs): void;
}

export const useCosts = create<CostsState>((set) => ({
  costs: NO_COSTS,
  load: () => set({ costs: readCosts(settings.get<unknown>(KEYS.costs, null)) }),
  change(costs) {
    set({ costs });
    settings.set(KEYS.costs, costs);
  },
}));
