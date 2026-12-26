import type { Contestant, Duel, Session } from "@/lib/ipc";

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

/** "8.4 s", "4 min 05 s". */
export function formatDuration(ms: number, format: (n: number, digits: number) => string): string {
  if (ms < 60_000) return `${format(ms / 1000, 1)} s`;
  const s = Math.round(ms / 1000);
  return `${Math.floor(s / 60)} min ${String(s % 60).padStart(2, "0")} s`;
}
