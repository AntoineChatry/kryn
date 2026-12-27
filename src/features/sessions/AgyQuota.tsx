import { useEffect } from "react";
import { formatDateTime, formatPercent, t } from "@/i18n";
import { cn } from "@/lib/utils";
import { useAntigravity } from "@/stores/antigravity";

/** Under this, it is said in the colour of warnings. */
const LOW = 0.2;

/** What is left of the quota of the user, read again when `after` changes. */
export function AgyQuota({ after }: { after?: string }) {
  const { quota, error, load } = useAntigravity();
  useEffect(() => {
    if (after !== "running") void load();
  }, [after, load]);
  const least = quota && Math.min(...quota.map((q) => q.remaining));
  const lines = quota?.map((q) =>
    q.resetsAt
      ? t("antigravity.quotaLine", { group: q.group, left: formatPercent(Math.floor(q.remaining * 100)), time: formatDateTime(q.resetsAt) })
      : t("antigravity.quotaLineOnly", { group: q.group, left: formatPercent(Math.floor(q.remaining * 100)) }),
  );
  const low = least !== null && least < LOW;
  return (
    <span
      title={[...(lines ?? []), error, t("antigravity.quotaHint")].filter(Boolean).join("\n\n")}
      className={cn("flex items-center gap-1.5 text-[0.6875rem] whitespace-nowrap text-muted-foreground tabular-nums", (low || error) && "text-warn")}
    >
      {least !== null && (
        <span
          role="meter"
          aria-label={t("antigravity.quota")}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={Math.floor(least * 100)}
          className="h-1.5 w-12 overflow-hidden rounded-full bg-accent"
        >
          <span className={cn("block h-full rounded-full bg-primary", low && "bg-warn")} style={{ width: `${least * 100}%` }} />
        </span>
      )}
      {least !== null
        ? t(error ? "antigravity.quotaBefore" : "antigravity.quotaLeft", { left: formatPercent(Math.floor(least * 100)) })
        : t(error ? "antigravity.quotaUnknown" : "antigravity.quotaLoading")}
    </span>
  );
}
