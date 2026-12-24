import { expect, it } from "vitest";
import { contextUse } from "./context";
import type { Message, Metrics, ProviderRuntime } from "./ipc";

const answer = (promptTokens: number | null, completionTokens: number | null, more: Partial<Metrics> = {}) =>
  ({ role: "assistant", status: "done", model: "m", createdAt: "2", toolCalls: [], metrics: { promptTokens, completionTokens, ...more } }) as unknown as Message;
const question = { role: "user", model: null, toolCalls: [], metrics: null } as unknown as Message;
const server = (loaded: ProviderRuntime["loaded"], reachable = true): ProviderRuntime => ({ id: 1, name: "S", reachable, error: null, loaded });
const loaded = (contextLength: number | null, id = "m") => [{ id, sizeBytes: null, vramBytes: null, contextLength }];

it("compares the last counted answer with the context loaded", () => {
  const messages = [question, answer(100, 50), question, answer(3000, 200), question, { ...answer(0, 0), status: "streaming" as const, metrics: null }];
  expect(contextUse(messages, "m", server(loaded(4000)), 32000)).toMatchObject({ used: 3200, size: 4000, percent: 80, cut: false, uncounted: false });
});

it("shows nothing until a server has counted", () => {
  expect(contextUse([], "m", server(loaded(4000)), null)).toBeNull();
  expect(contextUse([question, answer(null, null)], "m", server(loaded(4000)), null)).toBeNull();
});

it("never takes the maximum of a model for the context a local server loads", () => {
  const messages = [answer(1000, 0)];
  expect(contextUse(messages, "m", server([]), 32000)).toMatchObject({ used: 1000, size: null, percent: null });
  expect(contextUse(messages, "m", server(loaded(4000, "other")), 32000)?.size).toBeNull();
  expect(contextUse(messages, "m", server(null, false), 32000)?.size).toBeNull();
  expect(contextUse(messages, "m", undefined, 32000)?.size).toBeNull();
  // A remote API loads nothing: the maximum is the context.
  expect(contextUse(messages, "m", server(null), 200000)).toMatchObject({ used: 1000, size: 200000, percent: 1 });
});

it("uses the context asked from Ollama once the model is unloaded, for the same model only", () => {
  const messages = [answer(1000, 24, { params: { numCtx: 8192 } })];
  expect(contextUse(messages, "m", server([]), 32000)).toMatchObject({ used: 1024, size: 8192, percent: 13 });
  expect(contextUse(messages, "other", server([]), 32000)?.size).toBeNull();
  // Ollama loads no more than the maximum of the model.
  expect(contextUse(messages, "m", server([]), 4096)?.size).toBe(4096);
});

it("starts again from a summary", () => {
  const before = answer(9000, 100);
  const after = answer(500, 20, { summary: 3 });
  expect(contextUse([before], "m", server(loaded(10000)), null, 3)).toBeNull();
  expect(contextUse([before, after], "m", server(loaded(10000)), null, 3)).toMatchObject({ used: 520, cut: false });
  // Removed since: the whole conversation is sent again.
  expect(contextUse([before, after], "m", server(loaded(10000)), null)).toMatchObject({ used: 9100, uncounted: false });
});

it("says that the server left the beginning out, when it counts less than before", () => {
  const cut = (messages: Message[], s = server(loaded(4096))) => contextUse(messages, "m", s, null)?.cut;
  expect(cut([answer(3200, 100), question, answer(1800, 100)])).toBe(true);
  expect(cut([answer(3200, 100), question, answer(1800, 100), question, answer(2000, 100)])).toBe(true);
  expect(cut([answer(3200, 100), question, answer(3100, 100)])).toBe(false);
  // Kryn removed old results in between.
  const before = { ...answer(3200, 100), createdAt: "1", toolCalls: [{ removedAt: "15" }] } as unknown as Message;
  expect(cut([before, question, answer(1800, 100)])).toBe(false);
  expect(cut([before, question, answer(3000, 100), question, answer(1200, 100)])).toBe(true);
  // Another model counts in its own way; a remote API cuts nothing.
  expect(cut([{ ...answer(3200, 100), model: "other" }, question, answer(1800, 100)])).toBe(false);
  expect(cut([answer(3200, 100), question, answer(1800, 100)], server(null))).toBe(false);
});

it("says that the messages of a failed answer are not counted", () => {
  const failed = { ...answer(null, null), status: "error", metrics: null } as Message;
  expect(contextUse([answer(1000, 0), question, failed], "m", server(loaded(4096)), null)).toMatchObject({ used: 1000, uncounted: true });
  expect(contextUse([failed, question, answer(1000, 0)], "m", server(loaded(4096)), null)?.uncounted).toBe(false);
});
