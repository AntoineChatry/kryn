import { expect, it } from "vitest";
import type { Contestant, Duel, Session } from "@/lib/ipc";
import { endedCount, formatDuration, isOver, withDuels } from "./duels";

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

it("shows a duration", () => {
  const f = (n: number, digits: number) => n.toFixed(digits);
  expect([8400, 59_999, 60_000, 245_400].map((ms) => formatDuration(ms, f))).toEqual(["8.4 s", "60.0 s", "1 min 00 s", "4 min 05 s"]);
});
