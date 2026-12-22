import { create } from "zustand";
import { errorMessage, ipc, type Schedule } from "@/lib/ipc";

/** Last `refresh`: an older answer is ignored. */
let asked = 0;

export const useSchedules = create<{
  /** Every project; `null` while loading. */
  schedules: Schedule[] | null;
  error: string | null;
  refresh(): Promise<void>;
  /** Runs an action, then shows its result or its error. Returns whether it succeeded. */
  act(action: () => Promise<unknown>): Promise<boolean>;
}>((set, get) => ({
  schedules: null,
  error: null,

  async refresh() {
    const mine = ++asked;
    try {
      const schedules = await ipc.schedulesList();
      if (mine === asked) set({ schedules });
    } catch (e) {
      set({ error: errorMessage(e) });
    }
  },

  async act(action) {
    set({ error: null });
    let done = true;
    try {
      await action();
    } catch (e) {
      done = false;
      set({ error: errorMessage(e) });
    }
    await get().refresh();
    return done;
  },
}));
