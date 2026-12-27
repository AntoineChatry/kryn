import { create } from "zustand";
import { t } from "@/i18n";
import { errorMessage, ipc, type CheckLoop, type LoopChoice, type PageReplay, type RelayStep } from "@/lib/ipc";

/** Those given to the agent: the others end the loop. */
const WHYS = ["notLoaded", "notMoved", "silent", "changed", "elsewhere", "notFound", "several", "asks", "asksNothing", "file", "refused", "missing"] as const satisfies readonly NonNullable<PageReplay["failure"]>["why"][];

interface LoopsState {
  bySession: Record<number, CheckLoop>;
  load(): Promise<void>;
  apply(loop: CheckLoop): void;
  /** Returns why it did not start. */
  start(session: number, maxFixes: number, now: boolean, chosen: LoopChoice, relay: RelayStep[]): Promise<string | null>;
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
  async start(session, maxFixes, now, chosen, relay) {
    try {
      // Completed by the engine, in the language of the interface.
      await ipc.loopsStart(session, maxFixes, now, chosen, relay, {
        message: t("loop.toAgent", { command: "{command}", ending: "{ending}", output: "{output}", fence: "{fence}" }),
        exitCode: t("check.exitCode", { code: "{code}" }),
        timedOut: t("check.timedOut").toLowerCase(),
        takeOver: t("loop.takeOver"),
        page: t("loop.pageToAgent", { name: "{name}", fence: "{fence}", report: "{report}" }),
        pageStart: t("preview.tests.failedStart"),
        pageStep: t("preview.tests.failedAt", { n: "{n}", total: "{total}" }),
        pageEnd: t("preview.tests.failedEnd"),
        pageShown: t("loop.pageShown"),
        whys: Object.fromEntries(WHYS.map((w) => [w, t(`preview.tests.why.${w}`)])),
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
