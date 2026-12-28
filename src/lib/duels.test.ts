import { expect, it } from "vitest";
import type { Contestant, Duel, DuelResult, Session } from "@/lib/ipc";
import { endedCount, formatDuration, isOver, ranking, withDuels } from "./duels";

const session = (id: number) => ({ id }) as Session;
const duel = (id: number, ...contestants: [Contestant["status"], number | null][]) =>
  ({ id, contestants: contestants.map(([status, sessionId], i) => ({ number: i + 1, status, sessionId })) }) as Duel;
const brief = (sessions: number[], duels: Duel[]) =>
  withDuels(sessions.map(session), duels).map((x) => ("duel" in x ? [`duel ${x.duel.id}`, ...x.sessions.map((s) => s.id)] : x.session.id));

it("puts the sessions of a duel under it, in its order", () => {
  const d = duel(1, ["done", 5], ["running", 7], ["waiting", null]);
  expect(brief([9, 7, 8, 5], [d])).toEqual([9, ["duel 1", 5, 7], 8]);
  expect(brief([9], [duel(3, ["waiting", null], ["waiting", null]), d])).toEqual([["duel 3"], ["duel 1"], 9]);
  expect(brief([2, 1], [])).toEqual([2, 1]);
});

it("is over when nobody works or waits", () => {
  expect([isOver(duel(1, ["done", 1], ["checking", 2])), endedCount(duel(1, ["done", 1], ["checking", 2]))]).toEqual([false, 1]);
  expect(isOver(duel(1, ["done", 1], ["error", null], ["cancelled", null], ["interrupted", 3]))).toBe(true);
});

let last = 0;
/** A duel where the first model was kept. */
const kept = (...models: string[]): DuelResult[] => {
  const duelId = ++last;
  return models.map((model, i) => ({ duelId, providerId: 1, providerName: "P", model, kept: i === 0, passed: null, workedMs: 0, uses: null }));
};
const ranks = (...duels: DuelResult[][]) => ranking(duels.flat(), () => null).map((r) => [r.place, r.model, `${r.kept}/${r.duels}`, `${r.won}/${r.matches}`]);

it("ranks the models by the matches they won", () => {
  // The one kept among four won three matches, each other one lost one.
  expect(ranks(kept("a", "b", "c", "d"), kept("b", "a"), kept("b", "a"))).toEqual([
    [1, "b", "2/3", "2/3"],
    [2, "a", "1/3", "3/5"],
    [null, "c", "0/1", "0/1"],
    [null, "d", "0/1", "0/1"],
  ]);
  const tie = [kept("a", "b"), kept("b", "a"), kept("a", "b"), kept("b", "a")];
  expect(ranks(...tie)).toEqual([[1, "a", "2/4", "2/4"], [1, "b", "2/4", "2/4"]]);
  const others = [1, 2, 3].flatMap(() => [kept("d", "c"), kept("e", "c")]);
  expect(ranks(...tie, ...others).map((r) => `${r[0]}${r[1]}`)).toEqual(["1d", "1e", "3a", "3b", "5c"]);
});

it("does not rank a model against itself", () => {
  expect(ranks()).toEqual([]);
  expect(ranks(kept("a", "a"), kept("a"))).toEqual([]);
  expect(ranks(kept("a", "b", "a"))).toEqual([[null, "a", "1/1", "1/1"], [null, "b", "0/1", "0/1"]]);
});

it("tells apart the same model at two providers, and sums up the checks, durations and costs", () => {
  const [a, b] = kept("a", "a");
  const [c, d] = kept("a", "b");
  const all = [{ ...a, passed: true, workedMs: 1000 }, { ...b, providerId: 2, passed: false, workedMs: 9000 }, { ...c, passed: false, workedMs: 4000 }, d];
  const got = ranking(all, (r) => (r.workedMs ? r.workedMs / 1000 : null));
  expect(got.map((r) => [r.key, r.passed, r.checked, r.workedMs, r.cost])).toEqual([["1 a", 1, 2, 2500, 2.5], ["2 a", 0, 1, 9000, 9], ["1 b", 0, 0, null, null]]);
});

it("shows a duration", () => {
  const f = (n: number, digits: number) => n.toFixed(digits);
  expect([8400, 59_999, 60_000, 245_400].map((ms) => formatDuration(ms, f))).toEqual(["8.4 s", "60.0 s", "1 min 00 s", "4 min 05 s"]);
});
