import { Columns2, MessageSquare, RefreshCw, RotateCcw, Square, Trash2, Trophy } from "lucide-react";
import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { FileChanges, FileName, LineCount, useRequest } from "@/features/git/files";
import { MergeDialog } from "@/features/git/MergeDialog";
import { shownOutput } from "@/features/sessions/ProjectCheck";
import { useWaits } from "@/features/sessions/waits";
import { formatNumber, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { formatCost, totalCost } from "@/lib/cost";
import { formatDuration, isOver, sessionsOf } from "@/lib/duels";
import { ipc, type CheckRun, type Contestant, type Duel, type GitChangedFile, type GitWork } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useCosts } from "@/stores/costs";
import { useDuels } from "@/stores/duels";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";
import { Ranking } from "./Ranking";

const TONE: Record<Contestant["status"], StatusTone> = {
  waiting: "idle",
  running: "ok",
  checking: "ok",
  done: "done",
  error: "error",
  cancelled: "paused",
  interrupted: "warn",
};

const sum = (files: GitChangedFile[], of: "added" | "removed") => files.reduce((n, f) => n + (f[of] ?? 0), 0);
const ended = (c: Contestant) => c.status !== "waiting" && c.status !== "running" && c.status !== "checking";

function checkLabel(r: CheckRun): string {
  if (r.ending === "timedOut") return t("check.timedOut");
  if (r.ending === "stopped") return t("duels.checkStopped");
  return r.passed ? t("duels.passed") : t("duels.failed", { code: r.exitCode ?? "?" });
}

function Duration({ c }: { c: Contestant }) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!c.startedAt) return;
    setNow(Date.now());
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [c.startedAt]);
  const ms = c.workedMs + (c.startedAt ? Math.max(0, now - Date.parse(c.startedAt)) : 0);
  return <>{ms > 0 ? formatDuration(ms, formatNumber) : "—"}</>;
}

/** The files a contestant changed, and what it changed in the one that is open. */
function Files({ work, project }: { work: GitWork; project: number }) {
  const [open, setOpen] = useState<string | null>(null);
  const place = useMemo(() => ({ project, session: null }), [project]);
  return (
    <div className="flex flex-col">
      {work.files.map((f) => (
        <div key={f.path}>
          <button
            type="button"
            aria-expanded={open === f.path}
            onClick={() => setOpen(open === f.path ? null : f.path)}
            className={cn("flex w-full items-center gap-2 rounded px-1 py-0.5 text-left hover:bg-accent/60", open === f.path && "bg-primary/10")}
          >
            <FileName file={f} />
            <span className="ml-auto" />
            <LineCount file={f} />
          </button>
          {open === f.path && (
            <div className="my-1 flex h-80 flex-col rounded-md border border-border">
              <FileChanges place={place} file={f} commit={work.to} from={work.from} epoch={0} />
            </div>
          )}
        </div>
      ))}
      {work.total > work.files.length && (
        <p className="text-muted-foreground">{t("git.shownOnly", { shown: work.files.length, total: work.total })}</p>
      )}
    </div>
  );
}

function Rows({ duel, c, epoch, onOpen }: { duel: Duel; c: Contestant; epoch: number; onOpen(session: number): void }) {
  const session = useSessions((s) => s.sessions.find((x) => x.id === c.sessionId));
  const waits = useWaits();
  const act = useDuels((s) => s.act);
  const costs = useCosts((s) => s.costs);
  const providers = useProviders((s) => s.providers);
  const [shown, setShown] = useState<"files" | "output" | null>(null);
  const [merging, setMerging] = useState(false);
  const [merged, setMerged] = useState<string | null>(null);
  // Its files are still changing before, and again if the user goes on with it.
  const settled = c.sessionId !== null && ended(c) && session?.status !== "running";
  const { data: work, error } = useRequest(settled ? () => ipc.gitWork(duel.projectId, c.sessionId!) : null, [c.sessionId, settled, epoch]);

  const tokens = (k: "promptTokens" | "completionTokens") => c.uses.reduce((n, u) => n + (u.metrics?.[k] ?? 0), 0);
  const measured = c.uses.some((u) => u.metrics?.promptTokens != null || u.metrics?.completionTokens != null);
  const cost = costs.enabled ? totalCost(c.uses, costs.prices, providers) : null;
  const winner = duel.winner === c.number;
  const state = session?.awaiting ? t("sessions.awaiting") : (c.status === "running" && c.sessionId !== null && waits(c.sessionId)) || t(`duels.state.${c.status}`);
  const cell = "px-2 pt-2 align-top whitespace-nowrap";
  return (
    <Fragment>
      <tr className="border-t border-border">
        <td className="max-w-56 px-2 pt-2 align-top">
          <span className="flex items-center gap-1.5 font-medium">
            <span className="text-muted-foreground">{c.number}.</span>
            <span className="truncate" title={c.model}>{c.model}</span>
            {winner && <Trophy className="size-3.5 shrink-0 text-warn" aria-label={t("duels.winner")} />}
          </span>
          <span className="block truncate text-muted-foreground">{c.agentName ?? t("agents.assistant")} · {c.providerName}</span>
        </td>
        <td className={cell}>
          <StatusPill tone={session?.awaiting ? "warn" : TONE[c.status]} label={state} />
        </td>
        {duel.check && (
          <td className={cell}>
            {c.check ? (
              <button type="button" aria-expanded={shown === "output"} title={t("duels.showOutput")} onClick={() => setShown(shown === "output" ? null : "output")}>
                <StatusPill tone={c.check.passed ? "ok" : c.check.ending === "stopped" ? "paused" : "error"} label={checkLabel(c.check)} />
              </button>
            ) : (
              "—"
            )}
          </td>
        )}
        <td className={cell}>
          {work ? (
            <>
              {t("plans.files", { count: work.total })} <span className="font-mono text-ok">+{sum(work.files, "added")}</span>{" "}
              <span className="font-mono text-destructive">-{sum(work.files, "removed")}</span>
            </>
          ) : (
            "—"
          )}
        </td>
        <td className={cell}><Duration c={c} /></td>
        <td className={cell}>{measured ? `${formatNumber(tokens("promptTokens"))} / ${formatNumber(tokens("completionTokens"))}` : "—"}</td>
        {cost && (
          <td className={cell} title={cost.missing > 0 ? t("inspector.costMissing", { count: cost.missing }) : undefined}>
            {!measured || (cost.total === 0 && cost.missing > 0) ? "—" : `~${formatCost(cost.total, costs.currency, formatNumber)}${cost.missing > 0 ? " +?" : ""}`}
          </td>
        )}
      </tr>
      <tr>
        <td colSpan={7} className="px-2 pt-1 pb-2">
          <div className="flex flex-wrap items-center gap-1">
            {c.sessionId !== null && (
              <Button size="xs" variant="ghost" onClick={() => onOpen(c.sessionId!)}>
                <MessageSquare /> {t("plans.openSession")}
              </Button>
            )}
            {work && work.total > 0 && (
              <>
                <Button size="xs" variant="ghost" aria-expanded={shown === "files"} onClick={() => setShown(shown === "files" ? null : "files")}>
                  {t("duels.seeChanges")}
                </Button>
                <Button size="xs" variant="outline" onClick={() => setMerging(true)}>
                  <Trophy /> {t("duels.keep")}
                </Button>
              </>
            )}
            {duel.check && settled && (
              <Button size="xs" variant="ghost" onClick={() => void act(() => ipc.duelsCheck(duel.id, c.number))}>
                <RefreshCw /> {t(c.check ? "duels.checkAgain" : "duels.checkNow")}
              </Button>
            )}
            {(c.status === "error" || c.status === "cancelled" || c.status === "interrupted") && session?.status !== "running" && (
              <Button size="xs" variant="ghost" title={t("duels.retryHint")} onClick={() => void act(() => ipc.duelsRetry(duel.id, c.number))}>
                <RotateCcw /> {t("plans.retry")}
              </Button>
            )}
          </div>
          {c.error && <p className="mt-1 break-words whitespace-pre-wrap text-destructive select-text">{translateMessage(c.error)}</p>}
          {c.checkError && <p className="mt-1 break-words whitespace-pre-wrap text-destructive select-text">{t("check.error")} : {translateMessage(c.checkError)}</p>}
          {error && <p className="mt-1 break-words text-destructive select-text">{error}</p>}
          {merged && <p className="mt-1 text-ok">{merged}</p>}
          {shown === "files" && work && <Files work={work} project={duel.projectId} />}
          {shown === "output" && c.check && (
            <pre className="mt-1 max-h-72 overflow-auto rounded-md border border-border px-2.5 py-1.5 font-mono text-[0.6875rem] whitespace-pre-wrap text-muted-foreground select-text">
              {shownOutput(c.check.output) || "…"}
            </pre>
          )}
          {merging && c.sessionId !== null && (
            <MergeDialog
              project={duel.projectId}
              sessions={[c.sessionId]}
              title={duel.title}
              onClose={() => setMerging(false)}
              onDone={setMerged}
              onTaken={winner ? undefined : () => void act(() => ipc.duelsKeep(c.sessionId!))}
            />
          )}
        </td>
      </tr>
    </Fragment>
  );
}

/** A duel under way or over: its contestants compared, and the one to keep. */
export function DuelView({ duel, onOpen, onTogether }: { duel: Duel; onOpen(session: number): void; onTogether(sessions: number[]): void }) {
  const error = useDuels((s) => s.error);
  const act = useDuels((s) => s.act);
  const costs = useCosts((s) => s.costs.enabled);
  const [epoch, setEpoch] = useState(0);
  const [confirm, setConfirm] = useState(false);
  const [withSessions, setWithSessions] = useState(false);
  const [forget, setForget] = useState(false);
  const over = isOver(duel);
  const sessions = sessionsOf(duel);
  // One search at a time, and once more if it was asked meanwhile.
  const search = useRef({ looking: false, again: false });
  // The user may have merged one in a terminal meanwhile.
  const open = over && duel.winner === null;
  useEffect(() => {
    if (!open) return;
    const look = async () => {
      const s = search.current;
      s.again = true;
      if (s.looking) return;
      s.looking = true;
      while (s.again) {
        s.again = false;
        await ipc.duelsFindMerged(duel.id).catch(() => {});
      }
      s.looking = false;
    };
    const focused = () => void look();
    focused();
    window.addEventListener("focus", focused);
    return () => {
      search.current.again = false;
      window.removeEventListener("focus", focused);
    };
  }, [open, duel.id, epoch]);
  const remove = () =>
    act(async () => {
      for (const id of withSessions ? sessions : []) {
        await useSessions.getState().remove(id, true);
        // It could not be: the duel stays, to try again.
        if (useSessions.getState().sessions.some((s) => s.id === id)) throw new Error(useSessions.getState().error?.text ?? "");
      }
      await ipc.duelsDelete(duel.id, forget);
    });
  const head = "px-2 pb-1.5 text-left font-medium whitespace-nowrap";
  return (
    <div className="flex h-full flex-col">
      <div className="flex min-h-11 shrink-0 flex-wrap items-center gap-2 border-b border-border px-3 py-1.5">
        <span className="min-w-0 flex-1 basis-40 truncate font-medium" title={duel.title}>{t("duels.duel")} · {duel.title}</span>
        {sessions.length > 0 && (
          <Button size="sm" variant="ghost" onClick={() => onTogether(sessions)}>
            <Columns2 /> {t("duels.together")}
          </Button>
        )}
        {over ? (
          <>
            <Button size="sm" variant="ghost" onClick={() => setEpoch((n) => n + 1)}>
              {t("common.refresh")}
            </Button>
            <Button size="icon-sm" variant="ghost" title={t("duels.delete")} aria-label={t("duels.delete")} onClick={() => setConfirm(true)}>
              <Trash2 />
            </Button>
          </>
        ) : (
          <Button size="sm" variant="destructive" onClick={() => void act(() => ipc.duelsStop(duel.id))}>
            <Square /> {t("duels.stop")}
          </Button>
        )}
      </div>
      <div className="min-h-0 flex-1 overflow-auto p-3 text-xs">
        <details className="mb-3 rounded-md border border-border px-3 py-1.5">
          <summary className="cursor-default text-muted-foreground">{t("duels.request")}</summary>
          <p className="py-1.5 text-[0.8125rem] whitespace-pre-wrap select-text">{duel.request}</p>
          {duel.check && <p className="pb-1.5 text-muted-foreground">{t("duels.command")} : <code className="font-mono select-text">{duel.check.command}</code></p>}
        </details>
        {error && <p className="mb-2 text-destructive select-text">{error}</p>}
        <table className="w-full border-collapse">
          <thead className="text-muted-foreground">
            <tr>
              <th className={head}>{t("inspector.model")}</th>
              <th className={head}>{t("inspector.status")}</th>
              {duel.check && <th className={head}>{t("duels.check")}</th>}
              <th className={head}>{t("duels.changes")}</th>
              <th className={head} title={t("duels.durationHint")}>{t("inspector.duration")}</th>
              <th className={head} title={t("duels.tokensHint")}>{t("duels.tokens")}</th>
              {costs && <th className={head} title={t("inspector.costHint")}>{t("inspector.cost")}</th>}
            </tr>
          </thead>
          <tbody>
            {duel.contestants.map((c) => (
              <Rows key={c.number} duel={duel} c={c} epoch={epoch} onOpen={onOpen} />
            ))}
          </tbody>
        </table>
        {over && <p className="mt-2 border-t border-border pt-2 text-muted-foreground">{t("duels.judge")}</p>}
        <Ranking className="mt-3" />
      </div>
      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("sessions.deleteTitle", { title: duel.title })}</AlertDialogTitle>
            <AlertDialogDescription>{t("duels.deleteText")}</AlertDialogDescription>
          </AlertDialogHeader>
          {sessions.length > 0 && (
            <label className="flex items-start gap-2">
              <input type="checkbox" checked={withSessions} onChange={(e) => setWithSessions(e.target.checked)} className="mt-0.5 accent-primary" />
              <span>
                {t("duels.deleteSessions", { count: sessions.length })}
                <span className="block text-xs text-warn">{t("duels.deleteSessionsHint")}</span>
              </span>
            </label>
          )}
          {duel.winner !== null && (
            <label className="flex items-start gap-2">
              <input type="checkbox" checked={forget} onChange={(e) => setForget(e.target.checked)} className="mt-0.5 accent-primary" />
              <span>{t("duels.forget")}</span>
            </label>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => void remove()}>
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
