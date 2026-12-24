import { useEffect } from "react";
import { useShallow } from "zustand/react/shallow";
import type { Message, ToolCall } from "@/lib/ipc";
import { withAsked } from "@/lib/tool-calls";
import { useSessions } from "@/stores/sessions";

const NONE: ReturnType<typeof withAsked> = { messages: [], missing: [] };

/** Read by several views at each piece of an answer: gathered once for all. */
const gathered = new WeakMap<Record<number, Message[]>, Map<number, ReturnType<typeof withAsked>>>();

function gather(all: Record<number, Message[]>, sessionId: number | null) {
  if (sessionId === null) return NONE;
  let bySession = gathered.get(all);
  if (!bySession) gathered.set(all, (bySession = new Map()));
  let found = bySession.get(sessionId);
  if (!found) bySession.set(sessionId, (found = withAsked(all, sessionId)));
  return found;
}

function useLoadMissing(sessionId: number | null) {
  const missing = useSessions((s) => gather(s.messages, sessionId).missing.join());
  const load = useSessions((s) => s.load);
  useEffect(() => {
    for (const id of missing ? missing.split(",") : []) void load(Number(id));
  }, [missing, load]);
}

export function useAllMessages(sessionId: number | null): Message[] {
  useLoadMissing(sessionId);
  return useSessions(useShallow((s) => gather(s.messages, sessionId).messages));
}

/** The calls of these messages: the same list as long as none changes, whatever is being written. */
export function useAllCalls(sessionId: number | null): ToolCall[] {
  useLoadMissing(sessionId);
  return useSessions(useShallow((s) => gather(s.messages, sessionId).messages.flatMap((m) => m.toolCalls)));
}
