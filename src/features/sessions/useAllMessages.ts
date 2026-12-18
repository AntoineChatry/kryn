import { useEffect } from "react";
import { useShallow } from "zustand/react/shallow";
import type { Message } from "@/lib/ipc";
import { useSessions } from "@/stores/sessions";

const NONE: Message[] = [];

const askedBy = (messages: Message[]) => messages.flatMap((m) => m.toolCalls).flatMap((c) => c.askedSession ?? []);

/** Messages of a session, then those of the agents it asked. */
export function useAllMessages(sessionId: number | null): Message[] {
  const own = useSessions((s) => (sessionId === null ? undefined : s.messages[sessionId])) ?? NONE;
  const asked = askedBy(own);
  const others = useSessions(useShallow((s) => asked.map((id) => s.messages[id])));
  const load = useSessions((s) => s.load);
  const missing = asked.filter((_, i) => !others[i]).join();
  useEffect(() => {
    for (const id of missing ? missing.split(",") : []) void load(Number(id));
  }, [missing, load]);
  return asked.length === 0 ? own : [...own, ...others.flatMap((m) => m ?? NONE)];
}
