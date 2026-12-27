import { useMemo } from "react";
import { formatNumber, formatPercent, t } from "@/i18n";
import { contextUse, NEARLY_FULL } from "@/lib/context";
import { formatContext } from "@/lib/format";
import type { Session } from "@/lib/ipc";
import { currentSummary } from "@/lib/summary";
import { cn } from "@/lib/utils";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";

/** Context of the model of the session, in tokens. `null`: not known. */
export const useContextLength = (session: Session) =>
  useProviders((s) => {
    const e = s.models[session.providerId];
    return e && !e.loading && "data" in e ? (e.data.find((m) => m.id === session.model)?.contextLength ?? null) : null;
  });

/** `null` until a server has counted the conversation. */
export function useContextUse(session: Session) {
  const messages = useSessions((s) => s.messages[session.id]);
  const runtime = useProviders((s) => s.runtime?.find((r) => r.id === session.providerId));
  const maximum = useContextLength(session);
  const destination = useProviders((s) => s.providers.find((p) => p.id === session.providerId)?.baseUrl);
  const summary = useSessions((s) => currentSummary(s.summaries[session.id], destination)?.id);
  // Read at each key typed in the box.
  return useMemo(() => contextUse(messages ?? [], session.model, runtime, maximum, summary), [messages, session.model, runtime, maximum, summary]);
}

/** How much of the context of the model the conversation takes, next to the message being written. */
export function ContextGauge({ session, compact }: { session: Session; compact: boolean }) {
  const use = useContextUse(session);
  if (!use) return null;
  const { used, size, percent, cut, uncounted } = use;
  const full = cut || (percent !== null && percent >= NEARLY_FULL);
  const hint =
    size === null
      ? t("chat.contextUnknown", { used: formatNumber(used) })
      : t("chat.contextHint", { used: formatNumber(used), size: formatNumber(size) });
  const notes = [hint, uncounted && t("chat.contextUncounted"), cut ? t("chat.contextCut") : full && t("chat.contextFull")];

  return (
    <span
      title={notes.filter(Boolean).join("\n\n")}
      className={cn("flex items-center gap-1.5 text-[0.6875rem] whitespace-nowrap text-muted-foreground tabular-nums", full && "text-warn")}
    >
      {percent !== null && (
        <span
          role="meter"
          aria-label={t("chat.context")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.min(percent, 100)}
          className="h-1.5 w-12 overflow-hidden rounded-full bg-accent"
        >
          <span className={cn("block h-full rounded-full bg-primary", full && "bg-warn")} style={{ width: `${Math.min(percent, 100)}%` }} />
        </span>
      )}
      {percent === null
        ? t("chat.contextTokens", { n: formatContext(used) })
        : compact
          ? formatPercent(percent)
          : `${formatContext(used)} / ${formatContext(size)} (${formatPercent(percent)})`}
    </span>
  );
}
