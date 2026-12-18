import { expect, test } from "vitest";
import type { Message } from "./ipc";
import { withAsked } from "./tool-calls";

const message = (id: number, ...asked: (number | null)[]) =>
  ({ id, toolCalls: asked.map((askedSession) => ({ askedSession })) }) as unknown as Message;

test("messages of the agents asked, at any depth", () => {
  const all = { 1: [message(10, 2, null), message(11, 4)], 2: [message(20, 3)], 3: [message(30, 5)] };
  const { messages, missing } = withAsked(all, 1);
  expect(messages.map((m) => m.id)).toEqual([10, 11, 20, 30]);
  expect(missing).toEqual([4, 5]);
  expect(withAsked(all, 9)).toEqual({ messages: [], missing: [] });
});
