import { create } from "zustand";
import { errorMessage, ipc, type SideAnswer } from "@/lib/ipc";

/** A question asked beside a session. */
export interface SideQuestion {
  id: number;
  question: string;
  /** Text so far while it is being answered. */
  text: string;
  state: "running" | "queued" | "thinking" | "ended";
  /** Its provider is busy: when it is asked again, in milliseconds since 1970. */
  retryAt?: number | null;
  /** `null`: not ended, or failed. */
  answer: SideAnswer | null;
  error: string | null;
}

interface Side {
  open: boolean;
  /** Question being written: kept while another view is shown. */
  draft: string;
  questions: SideQuestion[];
}

let lastId = 0;

const NONE: Side = { open: false, draft: "", questions: [] };

interface SideState {
  /** Kept until Kryn closes, never stored. */
  bySession: Record<number, Side>;
  of(session: number): Side;
  setOpen(session: number, open: boolean): void;
  setDraft(session: number, draft: string): void;
  ask(session: number): Promise<void>;
  stop(session: number): Promise<void>;
  /** Starts again without the previous questions; one being answered is stopped. */
  clear(session: number): void;
  /** The session was deleted: another one may take its number. */
  forget(session: number): void;
}

export const isAnswering = (side: { questions: SideQuestion[] }) => side.questions.some((q) => q.state !== "ended");

export const useSide = create<SideState>((set, get) => {
  const patch = (session: number, p: Partial<Side>) =>
    set((s) => ({ bySession: { ...s.bySession, [session]: { ...(s.bySession[session] ?? NONE), ...p } } }));

  return {
    bySession: {},
    of: (session) => get().bySession[session] ?? NONE,
    setOpen: (session, open) => patch(session, { open }),
    setDraft: (session, draft) => patch(session, { draft }),

    async ask(session) {
      const { draft, questions } = get().of(session);
      const question = draft.trim();
      if (!question || isAnswering({ questions })) return;
      const id = ++lastId;
      const asked: SideQuestion = { id, question, text: "", state: "running", answer: null, error: null };
      patch(session, { draft: "", questions: [...questions, asked] });
      const update = (change: (q: SideQuestion) => Partial<SideQuestion>) => {
        const side = get().bySession[session];
        // Erased meanwhile, or already ended.
        if (!side?.questions.some((q) => q.id === id && q.state !== "ended")) return;
        patch(session, { questions: side.questions.map((q) => (q.id === id ? { ...q, ...change(q) } : q)) });
      };
      // A question without an answer says nothing to the model.
      const earlier = questions.flatMap((q) =>
        q.answer?.text.trim() ? [{ question: q.question, answer: q.answer.text, destination: q.answer.destination }] : [],
      );
      try {
        const answer = await ipc.sideAsk(session, question, earlier, (ev) =>
          update((q) => {
            if (ev.type === "retry") return { retryAt: ev.seconds === null ? null : Date.now() + ev.seconds * 1000 };
            if (ev.type === "text") return { text: q.text + ev.text, state: "running" };
            return { state: ev.type === "thinking" ? "thinking" : ev.queued ? "queued" : "running" };
          }),
        );
        update(() => ({ state: "ended", text: answer.text, answer }));
      } catch (e) {
        update(() => ({ state: "ended", error: errorMessage(e) }));
      }
    },

    async stop(session) {
      await ipc.sideStop(session);
    },

    clear(session) {
      const { questions } = get().of(session);
      if (questions.length === 0) return;
      if (isAnswering({ questions })) void ipc.sideStop(session);
      patch(session, { questions: [] });
    },

    forget(session) {
      set((s) => {
        const { [session]: _gone, ...bySession } = s.bySession;
        return { bySession };
      });
    },
  };
});
