import { Cpu, Server } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { ActiveSessions } from "@/features/sessions/ActiveSessions";
import { formatDateTime, formatNumber, formatPercent, t } from "@/i18n";
import { formatMemory, formatShare, relativeTime } from "@/lib/format";
import { errorMessage, ipc, type Load, type ModelUse } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useSessions } from "@/stores/sessions";
import { GAP_MS, History, SHOWN_MS, type Point } from "./History";

const EVERY_MS = 2000;

interface Sample {
  at: number;
  load: Load;
}

const percent = (used: number | null, total: number | null) => (used !== null && total ? (used / total) * 100 : null);

/** Measured only while this screen is shown. */
function Computer() {
  const [samples, setSamples] = useState<Sample[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let left = false;
    let timer: number | undefined;
    const measure = async () => {
      if (!document.hidden) {
        try {
          const load = await ipc.systemLoad();
          if (left) return;
          const at = Date.now();
          setSamples((s) => [...s.filter((x) => at - x.at <= SHOWN_MS), { at, load }]);
          setError(null);
        } catch (e) {
          if (left) return;
          setError(errorMessage(e));
        }
      }
      timer = window.setTimeout(() => void measure(), EVERY_MS);
    };
    void measure();
    return () => {
      left = true;
      window.clearTimeout(timer);
    };
  }, []);

  const last = samples.at(-1);
  const previous = samples.at(-2);
  // A usage needs two measures close to each other, also after the window was hidden.
  const first = !last || !previous || last.at - previous.at > GAP_MS;
  const points = (value: (l: Load) => number | null | undefined): Point[] => samples.map((s) => ({ at: s.at, value: value(s.load) ?? null }));
  const memory = (used: number | null, total: number | null) =>
    used !== null && total !== null ? t("monitoring.usedOf", { used: formatMemory(used), total: formatMemory(total) }) : null;

  return (
    <SectionCard icon={Cpu} title={t("monitoring.computer")}>
      {error && <p className="px-3 py-3 text-destructive">{error}</p>}
      {last && (
        <div className="grid grid-cols-2 gap-px overflow-hidden rounded-b-lg bg-border xl:grid-cols-4">
          <Tile label={t("monitoring.cpu")} points={points((l) => l.cpu)} first={first} />
          <Tile
            label={t("monitoring.memory")}
            detail={memory(last.load.memoryUsed, last.load.memoryTotal)}
            hint={t("monitoring.memoryHint")}
            points={points((l) => percent(l.memoryUsed, l.memoryTotal))}
          />
          {last.load.gpus.map((g, i) => [
            <Tile key={`${i}-usage`} label={t("monitoring.gpu")} detail={g.name} points={points((l) => l.gpus[i]?.usage)} first={first} />,
            <Tile
              key={`${i}-memory`}
              label={t("monitoring.vram")}
              detail={memory(g.memoryUsed, g.memoryTotal)}
              hint={t("monitoring.memoryHint")}
              points={points((l) => percent(l.gpus[i]?.memoryUsed ?? null, l.gpus[i]?.memoryTotal ?? null))}
            />,
          ])}
          {last.load.gpus.length === 0 && <p className="col-span-2 bg-background px-3 py-3 text-muted-foreground">{t("monitoring.noGpu")}</p>}
        </div>
      )}
    </SectionCard>
  );
}

/** `first`: nothing to compare the measure with yet. */
function Tile({ label, detail, hint, points, first }: { label: string; detail?: string | null; hint?: string; points: Point[]; first?: boolean }) {
  const value = points.at(-1)?.value ?? null;
  return (
    <div className="flex min-w-0 flex-col gap-1 bg-background px-3 py-2.5">
      <span className="text-xs text-muted-foreground">{label}</span>
      {value !== null ? (
        <span className="text-xl font-semibold">{formatPercent(value)}</span>
      ) : (
        <span className="text-[0.8125rem] leading-7 text-muted-foreground" title={first ? undefined : t("monitoring.unavailableHint")}>
          {first ? t("monitoring.measuring") : t("monitoring.unavailable")}
        </span>
      )}
      <span className="h-4 truncate text-xs text-muted-foreground" title={hint ?? detail ?? undefined}>
        {detail}
      </span>
      <History points={points} label={label} />
    </div>
  );
}

const PERIODS = { day: 24, week: 24 * 7, month: 24 * 30, all: null } as const;
type Period = keyof typeof PERIODS;

function Usage() {
  const [period, setPeriod] = useState<Period>("week");
  const [rows, setRows] = useState<ModelUse[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const tick = useSessions((s) => s.statusTick);

  useEffect(() => {
    let old = false;
    ipc.modelUsage(PERIODS[period]).then(
      (r) => {
        if (old) return;
        setRows(r);
        setError(null);
      },
      (e) => !old && setError(errorMessage(e)),
    );
    return () => {
      old = true;
    };
  }, [period, tick]);

  const count = (n: number | null) => (n === null ? "—" : formatNumber(n));
  const head = "px-3 py-1.5 text-right font-medium";
  const cell = "px-3 py-1.5 text-right tabular-nums";
  return (
    <SectionCard
      icon={Server}
      title={t("monitoring.usage")}
      actions={
        <div role="group" aria-label={t("monitoring.period")} className="flex gap-1">
          {(Object.keys(PERIODS) as Period[]).map((p) => (
            <button
              key={p}
              type="button"
              aria-pressed={p === period}
              onClick={() => setPeriod(p)}
              className={cn(
                "rounded-md px-2 py-1 text-xs",
                p === period ? "bg-primary/12 text-foreground" : "text-muted-foreground hover:bg-accent hover:text-foreground",
              )}
            >
              {t(`monitoring.periods.${p}`)}
            </button>
          ))}
        </div>
      }
    >
      {error && <p className="px-3 py-3 text-destructive">{error}</p>}
      {rows?.length === 0 && <p className="px-3 py-3 text-muted-foreground">{t("monitoring.noUse")}</p>}
      {rows && rows.length > 0 && (
        <>
          <table className="w-full table-fixed text-left text-xs">
            <thead className="text-muted-foreground">
              <tr className="border-b border-border">
                <th className="w-[34%] px-3 py-1.5 font-medium">{t("dashboard.model")}</th>
                <th className={head} title={t("monitoring.requestsHint")}>{t("monitoring.requests")}</th>
                <th className={head}>{t("monitoring.errors")}</th>
                <th className={head}>{t("monitoring.input")}</th>
                <th className={head}>{t("monitoring.output")}</th>
                <th className={head} title={t("monitoring.speedHint")}>{t("monitoring.speed")}</th>
                <th className={head}>{t("monitoring.tools")}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const partial = r.uncounted > 0 ? t("monitoring.uncounted", { count: r.uncounted }) : undefined;
                const cached = r.cached ? t("monitoring.cached", { n: formatShare(r.cached, r.input) }) : undefined;
                return (
                  <tr key={`${r.provider}\n${r.model}`} className="border-b border-border last:border-0">
                    <td className="px-3 py-1.5" title={`${r.model} (${r.provider})\n${formatDateTime(r.last)}`}>
                      <div className="truncate">{r.model}</div>
                      <div className="truncate text-muted-foreground">
                        {r.provider} · {relativeTime(r.last)}
                      </div>
                    </td>
                    <td className={cell}>{count(r.requests)}</td>
                    <td className={cn(cell, r.errors > 0 && "text-destructive")}>{count(r.errors)}</td>
                    <td className={cell} title={[cached, partial].filter(Boolean).join("\n") || undefined}>{count(r.input)}</td>
                    <td className={cell} title={partial}>{count(r.output)}</td>
                    <td className={cell}>{r.tokensPerSecond === null ? "—" : `${formatNumber(r.tokensPerSecond, 1)} tok/s`}</td>
                    <td className={cell}>{count(r.toolCalls)}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          <p className="border-t border-border px-3 py-2 text-xs text-muted-foreground">{t("monitoring.usageNote")}</p>
        </>
      )}
    </SectionCard>
  );
}

export function MonitoringPage() {
  return (
    <div className="flex flex-col gap-4 p-4">
      <Computer />
      <ActiveSessions />
      <Usage />
    </div>
  );
}
