import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Message } from "@/lib/ipc";

const kept = vi.hoisted(() => ({ content: "", reads: 0, during: () => {} }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string) => {
    if (command === "sessions_messages") {
      kept.reads++;
      const read = [message(kept.content)];
      kept.during();
      return Promise.resolve(read);
    }
    return Promise.resolve([]);
  },
}));

import { useSessions } from "./sessions";

function message(content: string) {
  return { id: 7, sessionId: 1, role: "assistant", content, reasoning: null, attachments: [], toolCalls: [], status: "streaming" } as unknown as Message;
}
const store = () => useSessions.getState();
const piece = (textOffset: number, text: string, sessionId = 1) =>
  store().apply({ type: "delta", sessionId, messageId: 7, textOffset, text, reasoningOffset: 0, reasoning: "" });
const text = (id = 1) => store().messages[id][0].content;

beforeEach(() => {
  vi.useFakeTimers();
  kept.reads = 0;
  useSessions.setState({ messages: { 1: [message("")], 2: [message("")] } });
});
afterEach(() => {
  vi.runAllTimers();
  vi.useRealTimers();
});

it("shows the pieces of all the sessions together", () => {
  let shown = 0;
  const stop = useSessions.subscribe(() => shown++);
  for (let i = 0; i < 20; i++) for (const id of [1, 2]) piece(i, "a", id);
  expect(text()).toBe("");
  vi.advanceTimersByTime(1100);
  stop();
  expect([text(), text(2), shown]).toEqual(["a".repeat(20), "a".repeat(20), 1]);
});

it("shows what is left before the end of the answer", () => {
  piece(0, "end");
  store().apply({ type: "queued", sessionId: 1, queued: false });
  expect(text()).toBe("end");
});

it("reads the messages again when a piece is missing, and keeps those that came since", async () => {
  kept.content = "abc";
  piece(2, "cd");
  await vi.advanceTimersByTimeAsync(1100);
  expect([text(), kept.reads]).toEqual(["abcd", 1]);
  // Never again and again for a piece that goes nowhere.
  piece(50, "z");
  await vi.advanceTimersByTimeAsync(5000);
  expect([text(), kept.reads]).toEqual(["abc", 2]);
});

it("does not replace the end of an answer by what was read before it", async () => {
  kept.content = "ab";
  kept.during = () => {
    kept.during = () => {};
    kept.content = "abcd, the end";
    store().apply({ type: "message", sessionId: 1, message: message("abcd, the end") });
  };
  piece(4, "e");
  await vi.advanceTimersByTimeAsync(1100);
  expect([text(), kept.reads]).toEqual(["abcd, the end", 2]);
});

it("reads a session late in the database a few times only", async () => {
  kept.content = "";
  for (let i = 1; i <= 40; i++) {
    piece(i * 10, "0123456789");
    await vi.advanceTimersByTimeAsync(50);
  }
  expect(kept.reads).toBeLessThan(6);
  // What was saved meanwhile joins the pieces that came since.
  kept.content = "0123456789".repeat(41);
  piece(410, "end");
  await vi.advanceTimersByTimeAsync(1500);
  expect(text().endsWith("end")).toBe(true);
});
