import { useMemo } from "react";
import { formatNumber, formatPercent, t } from "@/i18n";
import { formatCost, totalCost } from "@/lib/cost";
import { formatDuration, MIN_RANKED, ranking } from "@/lib/duels";
import { cn } from "@/lib/utils";
import { useCosts } from "@/stores/costs";
import { useDuels } from "@/stores/duels";
import { useProviders } from "@/stores/providers";

/** The models of the duels of the project, best first. Nothing before a result was kept. */
export function Ranking({ className }: { className?: string }) {
  const results = useDuels((s) => s.results);
  const costs = useCosts((s) => s.costs);
  const providers = useProviders((s) => s.providers);
  const ranks = useMemo(
    () =>
      ranking(results, ({ uses }) => {
        const cost = uses && totalCost(uses, costs.prices, providers);
        return cost && cost.missing === 0 && uses.some((u) => u.metrics) ? cost.total : null;
      }),
    [results, costs.prices, providers],
  );
  if (ranks.length === 0) return null;
  const head = "px-2 pb-1 text-left font-medium whitespace-nowrap";
  const cell = "px-2 py-1 align-top whitespace-nowrap";
  const of = (n: number, total: number) => (total > 0 ? t("duels.outOf", { n, total }) : "—");
  return (
    <details className={cn("shrink-0 rounded-md border border-border px-3 py-1.5 text-xs", className)}>
      <summary className="cursor-default text-muted-foreground">{t("duels.ranking")}</summary>
      <div className="overflow-x-auto py-1.5">
        <table className="w-full border-collapse">
          <thead className="text-muted-foreground">
            <tr>
              <th className={head} aria-label={t("duels.place")} />
              <th className={head}>{t("inspector.model")}</th>
              <th className={head} title={t("duels.matchesHint")}>{t("duels.matches")}</th>
              <th className={head}>{t("duels.kept")}</th>
              <th className={head}>{t("duels.checksPassed")}</th>
              <th className={head} title={t("duels.durationHint")}>{t("duels.usualDuration")}</th>
              {costs.enabled && <th className={head} title={t("inspector.costHint")}>{t("duels.usualCost")}</th>}
            </tr>
          </thead>
          <tbody>
            {ranks.map((r) => (
              <tr key={r.key} className={cn("border-t border-border", r.place === null && "text-muted-foreground")}>
                <td className={cn(cell, "font-mono")}>{r.place ?? "—"}</td>
                <td className="max-w-56 px-2 py-1 align-top">
                  <span className="block truncate font-medium" title={r.model}>{r.model}</span>
                  <span className="block truncate text-muted-foreground">{r.providerName}</span>
                </td>
                <td className={cell}>{formatPercent((100 * r.won) / r.matches)} <span className="text-muted-foreground">({r.won}/{r.matches})</span></td>
                <td className={cell}>{of(r.kept, r.duels)}</td>
                <td className={cell}>{of(r.passed, r.checked)}</td>
                <td className={cell}>{r.workedMs === null ? "—" : formatDuration(r.workedMs, formatNumber)}</td>
                {costs.enabled && <td className={cell}>{r.cost === null ? "—" : `~${formatCost(r.cost, costs.currency, formatNumber)}`}</td>}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="pb-1 text-muted-foreground">{t("duels.rankingHint", { count: MIN_RANKED })}</p>
    </details>
  );
}
