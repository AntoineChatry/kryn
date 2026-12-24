import { expect, it } from "vitest";
import type { Message, Summary } from "./ipc";
import { currentSummary, erasesSummary, sizeAfter } from "./summary";

const summary = (id: number, destination: string) => ({ id, destination, readTo: id * 10 }) as Summary;
const answer = (promptTokens: number | null, summary?: number) => ({ metrics: { promptTokens, summary } }) as unknown as Message;

it("takes the last summary written by the server", () => {
  const all = [summary(1, "a"), summary(2, "a"), summary(3, "b")];
  expect(currentSummary(all, "a")?.id).toBe(2);
  expect(currentSummary(all, "c")).toBeUndefined();
  expect(currentSummary(undefined, "a")).toBeUndefined();
});

it("compares with the first answer counted with this summary", () => {
  expect(sizeAfter([answer(900), answer(null, 1), answer(500), answer(80, 1), answer(90, 1)], summary(1, "a"))).toBe(80);
  expect(sizeAfter([answer(900), answer(70, 2)], summary(1, "a"))).toBeNull();
});

it("is erased by starting again from a message it was written with", () => {
  expect([erasesSummary([summary(1, "a")], 10), erasesSummary([summary(1, "a")], 11), erasesSummary(undefined, 1)]).toEqual([true, false, false]);
});
