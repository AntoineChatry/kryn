import { expect, it } from "vitest";
import type { Message, Summary } from "./ipc";
import type { ContextUse } from "./context";
import { currentSummary, erasesSummary, proposesSummary, readSummaryAt, sizeAfter, summaryInstruction } from "./summary";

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

const use = (used: number, size: number | null): ContextUse => ({ used, size, percent: size && Math.round((used / size) * 100), cut: false, uncounted: false });

it("proposes a summary when the context fills up, or from the size chosen", () => {
  expect([proposesSummary(use(6900, 10000), 50000, null), proposesSummary(use(7000, 10000), 50000, null)]).toEqual([false, true]);
  expect([proposesSummary(use(49999, 1e6), 50000, null), proposesSummary(use(50000, 1e6), 50000, null)]).toEqual([false, true]);
  expect([proposesSummary(use(50000, null), 50000, null), proposesSummary(use(50000, null), "full", null)]).toEqual([true, false]);
  expect([proposesSummary(use(9900, 10000), "never", null), proposesSummary(null, 1, null)]).toEqual([false, false]);
});

it("does not insist", () => {
  const no = { used: 7000, size: 10000, summary: undefined };
  expect([proposesSummary(use(8000, 10000), "full", null, no), proposesSummary(use(8800, 10000), "full", null, no)]).toEqual([false, true]);
  // A smaller context, then a conversation started again from an old message.
  expect(proposesSummary(use(7100, 9000), "full", null, no)).toBe(true);
  expect(proposesSummary(use(60000, 1e6), 50000, null, { used: 120000, size: 1e6, summary: undefined })).toBe(true);
  // Answered before the current summary: says nothing of the conversation since.
  expect(proposesSummary(use(8000, 10000), "full", 3000, no, 4)).toBe(true);
  // What is left after a summary is already over the limit.
  expect(proposesSummary(use(7500, 10000), "full", 7200, undefined, 4)).toBe(false);
});

it("keeps a message written after the instruction", () => {
  expect(summaryInstruction("keep\nthe names\n \nand now\n\ngo")).toEqual({ instruction: "keep\nthe names", rest: "and now\n\ngo" });
  expect(summaryInstruction("\n\ngo")).toEqual({ instruction: "", rest: "go" });
  expect(summaryInstruction("")).toEqual({ instruction: "", rest: "" });
});

it("reads the choice of the user", () => {
  expect(["never", "full", 50000, null, "x", -1].map(readSummaryAt)).toEqual(["never", "full", 50000, 100000, 100000, 100000]);
});
