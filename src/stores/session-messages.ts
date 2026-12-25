import type { Message, SessionEvent } from "@/lib/ipc";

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

export function upsertMessage(msgs: Message[], message: Message): Message[] {
  const i = msgs.findIndex((m) => m.id === message.id);
  if (i < 0) return [...msgs, message];
  const next = msgs.slice();
  next[i] = message;
  return next;
}
