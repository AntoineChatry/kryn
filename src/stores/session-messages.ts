import type { Message, SessionEvent } from "@/lib/ipc";

// Pure helpers of the sessions store (testable without the IPC and settings modules).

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
  const reasoning = m.reasoning ?? "";
  if (m.content.length !== ev.textOffset || reasoning.length !== ev.reasoningOffset) return null;
  const next = msgs.slice();
  next[i] = {
    ...m,
    content: m.content + ev.text,
    reasoning: ev.reasoning ? reasoning + ev.reasoning : m.reasoning,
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
