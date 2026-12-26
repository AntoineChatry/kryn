import { useShallow } from "zustand/react/shallow";
import { t } from "@/i18n";
import { useSessions } from "@/stores/sessions";

export const retryLabel = (at: number) => t("sessions.retry", { time: new Date(at).toLocaleTimeString() });

/** Says why a running session is not answering yet: other answers go first, or its provider is busy. */
export function useWaits(): (id: number | null) => string | null {
  const { queued, retries } = useSessions(useShallow((s) => ({ queued: s.queued, retries: s.retries })));
  return (id) => {
    if (id === null) return null;
    return retries[id] ? retryLabel(retries[id].at) : queued.has(id) ? t("sessions.queued") : null;
  };
}
