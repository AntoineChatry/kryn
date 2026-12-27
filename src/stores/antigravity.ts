import { create } from "zustand";
import { errorMessage, ipc, type AgyQuota } from "@/lib/ipc";

interface AntigravityState {
  /** `null`: not known yet. The last one known stays when it cannot be read again. */
  quota: AgyQuota[] | null;
  error: string | null;
  /** Reads what is left of the quota: asks nothing from a model. */
  load(): Promise<void>;
}

let reading: Promise<void> | null = null;

export const useAntigravity = create<AntigravityState>((set) => ({
  quota: null,
  error: null,
  load: () =>
    // Shown in several places: its program is started once.
    (reading ??= ipc
      .antigravityQuota()
      .then(
        (quota) => set({ quota, error: null }),
        (e) => set({ error: errorMessage(e) }),
      )
      .finally(() => (reading = null))),
}));
