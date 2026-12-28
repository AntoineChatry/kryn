import type { Contestant, Duel, DuelResult, Session } from "@/lib/ipc";

const atWork = (c: Contestant) => c.status === "waiting" || c.status === "running" || c.status === "checking";

export const isOver = (d: Duel) => !d.contestants.some(atWork);
export const endedCount = (d: Duel) => d.contestants.filter((c) => !atWork(c)).length;

export const sessionsOf = (d: Duel) => d.contestants.flatMap((c) => c.sessionId ?? []);

export type Listed = { session: Session } | { duel: Duel; sessions: Session[] };

/** The list of sessions with those of a duel under it, at the place of the first one. Duels without a session in the list come first. */
export function withDuels(sessions: Session[], duels: Duel[]): Listed[] {
  const duelOf = new Map(duels.flatMap((duel) => sessionsOf(duel).map((id) => [id, duel] as const)));
  const groups = new Map<number, { duel: Duel; sessions: Session[] }>();
  const out: Listed[] = [];
  for (const session of sessions) {
    const duel = duelOf.get(session.id);
    if (!duel) {
      out.push({ session });
      continue;
    }
    let group = groups.get(duel.id);
    if (!group) {
      groups.set(duel.id, (group = { duel, sessions: [] }));
      out.push(group);
    }
    group.sessions.push(session);
  }
  for (const group of groups.values()) {
    const place = sessionsOf(group.duel);
    group.sessions.sort((a, b) => place.indexOf(a.id) - place.indexOf(b.id));
  }
  return [...duels.filter((d) => !groups.has(d.id)).map((duel) => ({ duel, sessions: [] })), ...out];
}

/** What a model did in the duels of a project where one result was kept. */
export interface Rank {
  key: string;
  model: string;
  providerName: string;
  /** From 1, the same for equal shares. `null`: too few duels to rank it. */
  place: number | null;
  duels: number;
  kept: number;
  /** One per other model of each duel: the kept one won against each, each of them lost against it. */
  matches: number;
  won: number;
  checked: number;
  passed: number;
  /** Medians, `null` if unknown. */
  workedMs: number | null;
  cost: number | null;
}

export const MIN_RANKED = 3;

const middle = (all: number[]) => {
  if (all.length === 0) return null;
  const s = [...all].sort((a, b) => a - b);
  return (s[(s.length - 1) >> 1] + s[s.length >> 1]) / 2;
};

function groupBy<K, T>(all: T[], keyOf: (x: T) => K): Map<K, T[]> {
  const groups = new Map<K, T[]>();
  for (const x of all) {
    const group = groups.get(keyOf(x));
    if (group) group.push(x);
    else groups.set(keyOf(x), [x]);
  }
  return groups;
}

/**
 * The models of these results (the last duel first), best first. The agents are not told apart.
 * `costOf`: `null` if the cost is unknown.
 */
export function ranking(results: DuelResult[], costOf: (r: DuelResult) => number | null): Rank[] {
  const modelOf = (r: DuelResult) => `${r.providerId} ${r.model}`;
  // The same model against itself, with two agents for instance, says nothing.
  const duels = [...groupBy(results, (r) => r.duelId).values()].map((d) => groupBy(d, modelOf)).filter((models) => models.size > 1);
  const ranks = [...groupBy(duels.flatMap((models) => [...models]), ([key]) => key)].map(([key, all]) => {
    const own = all.flatMap(([, rs]) => rs);
    const others = duels.filter((models) => models.has(key)).map((models) => models.size - 1);
    const kept = all.map(([, rs]) => rs.some((r) => r.kept));
    const sum = (of: (i: number) => number) => all.reduce((n, _, i) => n + of(i), 0);
    const checked = own.filter((r) => r.passed !== null);
    return {
      key,
      model: own[0].model,
      providerName: own[0].providerName,
      duels: all.length,
      kept: kept.filter(Boolean).length,
      matches: sum((i) => (kept[i] ? others[i] : 1)),
      won: sum((i) => (kept[i] ? others[i] : 0)),
      checked: checked.length,
      passed: checked.filter((r) => r.passed).length,
      workedMs: middle(own.map((r) => r.workedMs).filter((ms) => ms > 0)),
      cost: middle(own.map(costOf).filter((c) => c !== null)),
    };
  });
  type Unplaced = (typeof ranks)[number];
  const share = (r: Unplaced) => r.won / r.matches;
  const few = (r: Unplaced) => r.duels < MIN_RANKED;
  ranks.sort((a, b) => Number(few(a)) - Number(few(b)) || share(b) - share(a) || b.matches - a.matches || a.model.localeCompare(b.model));
  return ranks.map((r) => ({ ...r, place: few(r) ? null : ranks.findIndex((x) => share(x) === share(r)) + 1 }));
}

/** "8.4 s", "4 min 05 s". */
export function formatDuration(ms: number, format: (n: number, digits: number) => string): string {
  if (ms < 60_000) return `${format(ms / 1000, 1)} s`;
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s`;
}
