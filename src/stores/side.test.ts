import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SideAnswer, SideEvent } from "@/lib/ipc";

const asked: { question: string; earlier: unknown; onEvent(ev: SideEvent): void; end(a: SideAnswer): void; fail(e: unknown): void }[] = [];
vi.mock("@/lib/ipc", () => ({
  errorMessage: (e: unknown) => String(e),
  ipc: {
    sideAsk: (_: number, question: string, earlier: unknown, onEvent: (ev: SideEvent) => void) =>
      new Promise<SideAnswer>((end, fail) => asked.push({ question, earlier, onEvent, end, fail })),
  },
}));
const { useSide } = await import("./side");

const answer = (text: string): SideAnswer => ({
  text, destination: "here", wantedTools: false, stopped: false, cut: false, repeated: false, promptTokens: 1, cachedTokens: null, completionTokens: 1, totalMs: 1,
});
const ask = (question: string) => {
  useSide.getState().setDraft(1, question);
  return useSide.getState().ask(1);
};

describe("side questions", () => {
  beforeEach(() => {
    asked.length = 0;
    useSide.setState({ bySession: {} });
  });

  it("gives the earlier answers, not the failed questions", async () => {
    const first = ask("one");
    asked[0].onEvent({ type: "queued", queued: true });
    expect(useSide.getState().of(1).questions[0].state).toBe("queued");
    asked[0].onEvent({ type: "text", text: "A" });
    asked[0].onEvent({ type: "text", text: "B" });
    expect(useSide.getState().of(1).questions[0]).toMatchObject({ text: "AB", state: "running" });
    // One at a time: what is written meanwhile stays in the box.
    await ask("two");
    expect([asked.length, useSide.getState().of(1).draft]).toEqual([1, "two"]);
    asked[0].end(answer("ABC"));
    await first;
    // Late: the answer is whole already.
    asked[0].onEvent({ type: "text", text: "C" });
    expect(useSide.getState().of(1).questions[0]).toMatchObject({ text: "ABC", state: "ended" });

    const second = ask("two");
    asked[1].fail("no");
    await second;
    expect(useSide.getState().of(1).questions[1]).toMatchObject({ error: "no", state: "ended" });
    void ask("three");
    expect(asked[2].earlier).toEqual([{ question: "one", answer: "ABC", destination: "here" }]);
  });

  it("forgets a deleted session, whose number may be used again", async () => {
    const first = ask("one");
    useSide.getState().forget(1);
    asked[0].end(answer("late"));
    await first;
    expect(useSide.getState().bySession).toEqual({});
  });
});
