import { create } from "zustand";
import { errorMessage, ipc, type NewVersion, type UpdateProgress } from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";

const EVERY_MS = 24 * 3_600_000;

export const useUpdates = create<{
  /** Whether this build can update itself; `null` until known. */
  supported: boolean | null;
  /** The newer version found. */
  found: NewVersion | null;
  /** This version is the last one, as of the last check. */
  latest: boolean;
  checking: boolean;
  progress: UpdateProgress | null;
  installing: boolean;
  error: string | null;
  /** The window that shows the new version. */
  open: boolean;
  setOpen(open: boolean): void;
  /** `quiet`: by itself; a failure (no network…) is not shown. */
  check(quiet?: boolean): Promise<void>;
  install(): Promise<void>;
}>((set, get) => ({
  supported: null,
  found: null,
  latest: false,
  checking: false,
  progress: null,
  installing: false,
  error: null,
  open: false,
  setOpen: (open) => set(open ? { open } : { open, error: null }),

  async check(quiet = false) {
    if (get().checking || get().installing) return;
    set({ checking: true, error: null, latest: false });
    try {
      const found = await ipc.updateCheck();
      set({ found, latest: found === null });
    } catch (e) {
      if (!quiet) set({ error: errorMessage(e) });
    }
    set({ checking: false });
  },

  async install() {
    set({ installing: true, progress: null, error: null });
    try {
      // Kryn closes at once after the download.
      await settings.flush();
      await ipc.updateInstall((progress) => set({ progress }));
    } catch (e) {
      set({ error: errorMessage(e) });
    }
    set({ installing: false, progress: null });
  },
}));

/** Looks for updates now and once a day, unless the user turned it off. Returns how to stop. */
export function watchUpdates(): () => void {
  const look = () => {
    if (useUpdates.getState().supported && settings.get(KEYS.updates, true)) void useUpdates.getState().check(true);
  };
  void ipc.updateSupported().then((supported) => {
    useUpdates.setState({ supported });
    look();
  }, () => {});
  const timer = window.setInterval(look, EVERY_MS);
  return () => window.clearInterval(timer);
}
