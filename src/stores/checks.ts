import { create } from "zustand";
import { errorMessage, ipc, type CheckRun } from "@/lib/ipc";

/** Check of a session: running, or its last result. */
export interface CheckState {
  running: boolean;
  /** Output so far while it runs. */
  output: string;
  result: CheckRun | null;
  error: string | null;
}

interface ChecksState {
  bySession: Record<number, CheckState>;
  run(session: number): Promise<void>;
  stop(session: number): Promise<void>;
  dismiss(session: number): void;
}

export const useChecks = create<ChecksState>((set, get) => {
  const patch = (session: number, p: Partial<CheckState>) =>
    set((s) => ({
      bySession: {
        ...s.bySession,
        [session]: { ...(s.bySession[session] ?? { running: false, output: "", result: null, error: null }), ...p },
      },
    }));
  return {
    bySession: {},
    async run(session) {
      if (get().bySession[session]?.running) return;
      patch(session, { running: true, output: "", result: null, error: null });
      try {
        const result = await ipc.checksRun(session, (output) => {
          if (get().bySession[session]?.running) patch(session, { output });
        });
        patch(session, { running: false, result, output: result.output });
      } catch (e) {
        patch(session, { running: false, error: errorMessage(e) });
      }
    },
    async stop(session) {
      await ipc.checksStop(session);
    },
    dismiss(session) {
      set((s) => {
        const { [session]: _, ...rest } = s.bySession;
        return { bySession: rest };
      });
    },
  };
});

/** Characters of output given to the agent: the end, where the errors usually are. */
export const OUTPUT_FOR_AGENT = 8000;

/** End of the output, cut at the start of a line when it is too long. */
export function outputForAgent(output: string, max = OUTPUT_FOR_AGENT): string {
  const text = output.trim();
  if (text.length <= max) return text;
  const end = text.slice(-max);
  const line = end.indexOf("\n");
  return `[…]\n${line >= 0 && line < 200 ? end.slice(line + 1) : end}`;
}
