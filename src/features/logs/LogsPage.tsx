import { History, MessageSquare, RefreshCw, Wrench, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { openSession } from "@/features/sessions/ActiveSessions";
import { formatMs } from "@/features/sessions/Conversation";
import { formatDateTime, t } from "@/i18n";
import { sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type LogEntry, type LogSource } from "@/lib/ipc";
import { describeEntry, entryError, entryStatus, refreshed } from "@/lib/log";
import { cn } from "@/lib/utils";
import { useSessions } from "@/stores/sessions";

const PAGE = 100;
const ICONS: Record<LogSource, LucideIcon> = { answer: MessageSquare, tool: Wrench, event: History };
const SOURCES: (LogSource | null)[] = [null, "answer", "tool", "event"];

export function LogsPage() {
  const [source, setSource] = useState<LogSource | null>(null);
  const [problems, setProblems] = useState(false);
  const [entries, setEntries] = useState<LogEntry[] | null>(null);
  /** There may be older ones. */
  const [more, setMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [asked, setAsked] = useState(0);
  const tick = useSessions((s) => s.statusTick);
  /** Incremented when the list starts again: an older page that comes later is dropped. */
  const list = useRef(0);
  const busy = useRef(false);
  /** Filter of the entries shown. */
  const shown = useRef("");

  useEffect(() => {
    const mine = ++list.current;
    const filter = `${source} ${problems}`;
    busy.current = true;
    ipc.activityLog({ source, problems, before: null }, PAGE).then(
      (page) => {
        if (mine !== list.current) return;
        busy.current = false;
        // Someone may be reading older entries: they stay.
        const same = shown.current === filter;
        shown.current = filter;
        setEntries((e) => (same && e ? refreshed(page, e) : page));
        setMore(page.length === PAGE);
        setError(null);
      },
      (e) => {
        if (mine !== list.current) return;
        busy.current = false;
        setError(errorMessage(e));
      },
    );
    return () => {
      list.current++;
    };
  }, [source, problems, tick, asked]);

  const older = async () => {
    const last = entries?.at(-1);
    if (!last || busy.current) return;
    const mine = list.current;
    busy.current = true;
    try {
      const page = await ipc.activityLog({ source, problems, before: { ts: last.ts, source: last.source, id: last.id } }, PAGE);
      if (mine !== list.current) return;
      setEntries((e) => [...(e ?? []), ...page]);
      setMore(page.length === PAGE);
    } catch (e) {
      if (mine === list.current) setError(errorMessage(e));
    } finally {
      if (mine === list.current) busy.current = false;
    }
  };

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border px-3">
        {SOURCES.map((s) => (
          <button
            key={s ?? "all"}
            type="button"
            aria-pressed={s === source}
            onClick={() => setSource(s)}
            className={cn(
              "rounded-md px-2 py-1 text-[0.8125rem]",
              s === source ? "bg-primary/12 text-foreground" : "text-muted-foreground hover:bg-accent hover:text-foreground",
            )}
          >
            {s ? t(`logs.sources.${s}`) : t("logs.all")}
          </button>
        ))}
        <label className="ml-3 flex items-center gap-2 text-[0.8125rem]">
          <Switch checked={problems} onChange={setProblems} label={t("logs.problems")} />
          {t("logs.problems")}
        </label>
        <Button size="sm" variant="ghost" className="ml-auto" onClick={() => setAsked((n) => n + 1)}>
          <RefreshCw /> {t("common.refresh")}
        </Button>
      </div>
      <div className="min-h-0 flex-1 overflow-auto">
        {error && <p className="px-3 py-3 text-destructive">{error}</p>}
        {entries?.length === 0 && <p className="px-3 py-3 text-muted-foreground">{t("logs.empty")}</p>}
        <ul className="divide-y divide-border text-xs">
          {entries?.map((e) => (
            <Entry key={`${e.source}-${e.id}`} entry={e} />
          ))}
        </ul>
        {more && (
          <div className="p-3">
            <Button size="sm" variant="outline" onClick={() => void older()}>
              {t("logs.more")}
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

function Entry({ entry: e }: { entry: LogEntry }) {
  const Icon = ICONS[e.source];
  const { name, detail } = describeEntry(e);
  const error = entryError(e);
  const { session } = e;
  return (
    <li className="flex items-start gap-3 px-3 py-1.5">
      <span className="w-44 shrink-0 whitespace-nowrap text-muted-foreground tabular-nums">{formatDateTime(e.ts)}</span>
      <span title={t(`logs.sources.${e.source}`)} className={cn("mt-px shrink-0", e.problem ? "text-destructive" : "text-muted-foreground")}>
        <Icon className="size-3.5" strokeWidth={1.75} />
      </span>
      <div className="min-w-0 flex-1 select-text">
        <div className="flex gap-2">
          <span className="max-w-full shrink-0 truncate">{name}</span>
          {detail && (
            <span title={detail} className={cn("truncate text-muted-foreground", e.source === "tool" && "font-mono")}>
              {detail}
            </span>
          )}
        </div>
        {error && <p className="line-clamp-3 break-words text-destructive">{error}</p>}
      </div>
      {session && (
        <button
          type="button"
          title={t("dashboard.openSession")}
          onClick={() => void openSession(session)}
          className="w-44 shrink-0 truncate text-left text-muted-foreground hover:text-foreground hover:underline"
        >
          {sessionTitle(session.title)}
        </button>
      )}
      <span className={cn("w-20 shrink-0 truncate", e.problem ? "text-destructive" : "text-muted-foreground")}>{entryStatus(e)}</span>
      <span className="w-16 shrink-0 text-right text-muted-foreground tabular-nums">{e.durationMs !== null && formatMs(e.durationMs)}</span>
    </li>
  );
}
