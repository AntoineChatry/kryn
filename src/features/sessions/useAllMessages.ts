import { useEffect } from "react";
import { useShallow } from "zustand/react/shallow";
import type { Message } from "@/lib/ipc";
import { withAsked } from "@/lib/tool-calls";
import { useSessions } from "@/stores/sessions";

const NONE: Message[] = [];

export function useAllMessages(sessionId: number | null): Message[] {
  const messages = useSessions(useShallow((s) => (sessionId === null ? NONE : withAsked(s.messages, sessionId).messages)));
  const missing = useSessions((s) => (sessionId === null ? "" : withAsked(s.messages, sessionId).missing.join()));
  const load = useSessions((s) => s.load);
  useEffect(() => {
    for (const id of missing ? missing.split(",") : []) void load(Number(id));
  }, [missing, load]);
  return messages;
}
