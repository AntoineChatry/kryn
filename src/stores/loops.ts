import { create } from "zustand";
import { t } from "@/i18n";
import { errorMessage, ipc, type CheckLoop, type RelayStep } from "@/lib/ipc";

interface LoopsState {
  bySession: Record<number, CheckLoop>;
  load(): Promise<void>;
  apply(loop: CheckLoop): void;
  /** Returns why it did not start. */
  start(session: number, maxFixes: number, now: boolean, relay: RelayStep[]): Promise<string | null>;
  stop(session: number): Promise<void>;
  dismiss(session: number): Promise<void>;
}

export const atWork = (l: CheckLoop | undefined) => l?.state === "answering" || l?.state === "checking";

/** Whether Kryn checks the answers of this session: their end is not the end of the work. */
export const looping = (session: number) => atWork(useLoops.getState().bySession[session]);

export const useLoops = create<LoopsState>((set, get) => ({
  bySession: {},
  async load() {
    const all = await ipc.loopsList();
    // What arrived meanwhile is newer.
    set((s) => ({ bySession: { ...Object.fromEntries(all.map((l) => [l.sessionId, l])), ...s.bySession } }));
  },
  apply: (loop) => set((s) => ({ bySession: { ...s.bySession, [loop.sessionId]: loop } })),
  async start(session, maxFixes, now, relay) {
    try {
      // Completed by the engine, in the language of the interface.
      await ipc.loopsStart(session, maxFixes, now, relay, {
        message: t("loop.toAgent", { command: "{command}", ending: "{ending}", output: "{output}", fence: "{fence}" }),
        exitCode: t("check.exitCode", { code: "{code}" }),
        timedOut: t("check.timedOut").toLowerCase(),
        takeOver: t("loop.takeOver"),
      });
      return null;
    } catch (e) {
      return errorMessage(e);
    }
  },
  stop: (session) => ipc.loopsStop(session),
  async dismiss(session) {
    if (atWork(get().bySession[session])) return;
    set((s) => {
      const { [session]: _, ...rest } = s.bySession;
      return { bySession: rest };
    });
    await ipc.loopsDismiss(session);
  },
}));
