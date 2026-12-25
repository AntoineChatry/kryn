import { describe, expect, it } from "vitest";
import type { Message } from "@/lib/ipc";
import { applyDelta, upsertMessage } from "./session-messages";

const msg = (id: number, content: string, reasoning: string | null = null): Message => ({
  id,
  sessionId: 1,
  role: "assistant",
  content,
  reasoning,
  attachments: [],
  status: "streaming",
  error: null,
  providerName: null,
  model: null,
  metrics: null,
  createdAt: "",
  finishedAt: null,
  toolCalls: [],
  agent: null,
});

const delta = (messageId: number, textOffset: number, text: string, reasoningOffset = 0, reasoning = "") => ({
  type: "delta" as const,
  sessionId: 1,
  messageId,
  textOffset,
  text,
  reasoningOffset,
  reasoning,
});

describe("applyDelta", () => {
  it("appends text and reasoning when offsets match", () => {
    let m = [msg(1, "")];
    m = applyDelta(m, delta(1, 0, "Bon"))!;
    m = applyDelta(m, delta(1, 3, "jour 👋", 0, "je réfléchis"))!;
    expect(m[0].content).toBe("Bonjour 👋");
    expect(m[0].reasoning).toBe("je réfléchis");
    // Offsets are UTF-16 lengths, like the backend computes them.
    m = applyDelta(m, delta(1, "Bonjour 👋".length, "!", "je réfléchis".length, ""))!;
    expect(m[0].content).toBe("Bonjour 👋!");
  });

  it("reports a gap or an unknown message", () => {
    expect(applyDelta([msg(1, "abc")], delta(1, 5, "x"))).toBeNull();
    expect(applyDelta([msg(1, "abc", "r")], delta(1, 3, "x", 0, "y"))).toBeNull();
    expect(applyDelta([msg(1, "")], delta(2, 0, "x"))).toBeNull();
  });

  it("accepts what a reload has already brought", () => {
    expect(applyDelta([msg(1, "abcd")], delta(1, 1, "bc"))![0].content).toBe("abcd");
    expect(applyDelta([msg(1, "abc", "r")], delta(1, 1, "bcde", 0, "re"))![0]).toMatchObject({ content: "abcde", reasoning: "re" });
    expect(applyDelta([msg(1, "abc")], delta(1, 1, "xy"))).toBeNull();
  });

  it("does not mutate the input", () => {
    const input = [msg(1, "a")];
    applyDelta(input, delta(1, 1, "b"));
    expect(input[0].content).toBe("a");
  });
});

describe("upsertMessage", () => {
  it("replaces by id or appends", () => {
    const m = [msg(1, "a"), msg(2, "b")];
    expect(upsertMessage(m, msg(2, "B")).map((x) => x.content)).toEqual(["a", "B"]);
    expect(upsertMessage(m, msg(3, "c")).map((x) => x.id)).toEqual([1, 2, 3]);
  });
});
