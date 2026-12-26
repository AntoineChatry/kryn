import type { Message, Session, SessionEvent } from "@/lib/ipc";

// Pure helpers of the sessions store (testable without the IPC and settings modules).

/** What we have with this piece, which may be there already, in part or whole. `null`: something is missing before it. */
function join(have: string, offset: number, piece: string): string | null {
  const known = have.slice(offset);
  if (offset > have.length || !(piece.startsWith(known) || known.startsWith(piece))) return null;
  return known.length >= piece.length ? have : have + piece.slice(known.length);
}

/**
 * Applies a streamed delta. Returns `null` when the offsets do not match what we have
 * (missed event): the caller then reloads the session from the database.
 */
export function applyDelta(
  msgs: Message[],
  ev: Extract<SessionEvent, { type: "delta" }>,
): Message[] | null {
  const i = msgs.findIndex((m) => m.id === ev.messageId);
  if (i < 0) return null;
  const m = msgs[i];
  const content = join(m.content, ev.textOffset, ev.text);
  const reasoning = join(m.reasoning ?? "", ev.reasoningOffset, ev.reasoning);
  if (content === null || reasoning === null) return null;
  const next = msgs.slice();
  next[i] = {
    ...m,
    content,
    reasoning: ev.reasoning ? reasoning : m.reasoning,
  };
  return next;
}

/** The sessions just read, but the objects of `before` for those that did not change: what shows them is not drawn again. */
export function sameSessions(before: Session[], read: Session[]): Session[] {
  const known = new Map(before.map((s) => [s.id, s]));
  const next = read.map((s) => {
    const old = known.get(s.id);
    return old && JSON.stringify(old) === JSON.stringify(s) ? old : s;
  });
  return next.length === before.length && next.every((s, i) => s === before[i]) ? before : next;
}

/** The records of these sessions and of the agents they asked. The same object when there is nothing to forget. */
export function keepSessions<T>(records: Record<number, T>, kept: ReadonlySet<number>): Record<number, T> {
  const all = Object.entries(records);
  const left = all.filter(([id]) => kept.has(Number(id)));
  return left.length === all.length ? records : Object.fromEntries(left);
}

/** These sessions, and all those of the agents they asked. */
export function withTheirAgents(messages: Record<number, Message[]>, ids: number[]): Set<number> {
  const all = new Set(ids);
  // The set grows while it is read.
  for (const id of all) for (const m of messages[id] ?? []) for (const c of m.toolCalls) if (c.askedSession != null) all.add(c.askedSession);
  return all;
}

export function upsertMessage(msgs: Message[], message: Message): Message[] {
  const i = msgs.findIndex((m) => m.id === message.id);
  if (i < 0) return [...msgs, message];
  const next = msgs.slice();
  next[i] = message;
  return next;
}
