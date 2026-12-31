import { useMemo, useState } from "react";
import { Button } from "@/components/ui/button";
import { FileChanges, FileName, LineCount, useRequest } from "@/features/git/files";
import { MergeDialog } from "@/features/git/MergeDialog";
import { t } from "@/i18n";
import { errorMessage, ipc, type GitChangedFile, type GitWork, type Plan, type PlanTask } from "@/lib/ipc";
import { broughtAlong, sharedFiles } from "@/lib/plans";
import { cn } from "@/lib/utils";

interface Result {
  task: PlanTask;
  session: number;
  work: GitWork | null;
  error: string | null;
}

const sum = (files: GitChangedFile[], of: "added" | "removed") => files.reduce((n, f) => n + (f[of] ?? 0), 0);

/** Copies read at once. With more, a slow disk could make Git exceed its time limit. */
const AT_ONCE = 4;

async function readWorks(plan: Plan): Promise<Result[]> {
  const read = async (task: PlanTask, session: number): Promise<Result> => {
    try {
      return { task, session, work: await ipc.gitWork(plan.projectId, session), error: null };
    } catch (e) {
      return { task, session, work: null, error: errorMessage(e) };
    }
  };
  const todo = plan.tasks.flatMap((task) => (task.status === "done" && task.sessionId !== null ? [{ task, session: task.sessionId }] : []));
  const results: Result[] = [];
  let next = 0;
  const reader = async () => {
    while (next < todo.length) {
      const i = next++;
      results[i] = await read(todo[i].task, todo[i].session);
    }
  };
  await Promise.all(Array.from({ length: AT_ONCE }, reader));
  return results;
}

/** What each agent changed, side by side, and its merge into the project. */
export function Results({ plan }: { plan: Plan }) {
  const [epoch, setEpoch] = useState(0);
  const key = JSON.stringify(plan.tasks.map((x) => [x.status, x.sessionId, x.endedAt]));
  const { data } = useRequest(() => readWorks(plan), [plan.id, key, epoch]);
  /** Tasks whose work is not to be merged. */
  const [left, setLeft] = useState<ReadonlySet<number>>(new Set());
  const [open, setOpen] = useState<{ number: number; path: string } | null>(null);
  const [merging, setMerging] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const place = useMemo(() => ({ project: plan.projectId, session: null }), [plan.projectId]);

  if (!plan.tasks.some((x) => x.status === "done" && x.sessionId !== null)) return null;
  const results = data ?? [];
  const merged = results.filter((r) => r.work?.merged);
  const changed = results.filter((r) => r.work?.total !== 0 && !r.work?.merged);
  const idle = results.filter((r) => r.work?.total === 0);
  const shared = sharedFiles(changed.map((r) => ({ number: r.task.number, files: r.work?.files ?? [] })));
  const chosen = changed.filter((r) => r.work && !left.has(r.task.number));
  const along = broughtAlong(plan, chosen.map((r) => r.task.number)).filter((n) => changed.some((r) => r.task.number === n));
  const toggle = (n: number) => {
    const next = new Set(left);
    if (!next.delete(n)) next.add(n);
    setLeft(next);
  };

  return (
    <div className="border-t border-border">
      <div className="flex items-center px-3 pt-2.5">
        <h3 className="font-medium">{t("plans.results")}</h3>
        <Button size="xs" variant="ghost" className="ml-auto" onClick={() => setEpoch((n) => n + 1)}>
          {t("common.refresh")}
        </Button>
      </div>
      {!data && <p className="px-3 py-2 text-xs text-muted-foreground">{t("common.loading")}</p>}
      <ul className="divide-y divide-border">
        {changed.map(({ task, work, error }) => (
          <li key={task.number} className="flex flex-col gap-1 px-3 py-2 text-xs">
            <label className="flex items-center gap-2">
              <input
                type="checkbox"
                className="accent-primary"
                disabled={!work}
                checked={work !== null && !left.has(task.number)}
                onChange={() => toggle(task.number)}
              />
              <span className="min-w-0 truncate font-medium">{task.number}. {task.title}</span>
              <span className="shrink-0 text-muted-foreground">{task.agentName} · {task.model}</span>
              {work && (
                <span className="ml-auto shrink-0">
                  {t("plans.files", { count: work.total })}{" "}
                  <span className="font-mono text-ok">+{sum(work.files, "added")}</span>{" "}
                  <span className="font-mono text-destructive">-{sum(work.files, "removed")}</span>
                </span>
              )}
            </label>
            {error && <p className="break-words text-destructive select-text">{error}</p>}
            {work?.files.map((f) => {
              const others = (shared.get(f.path) ?? []).filter((n) => n !== task.number);
              const shown = open?.number === task.number && open.path === f.path;
              return (
                <div key={f.path}>
                  <button
                    type="button"
                    aria-expanded={shown}
                    onClick={() => setOpen(shown ? null : { number: task.number, path: f.path })}
                    className={cn("flex w-full items-center gap-2 rounded px-1 py-0.5 text-left hover:bg-accent/60", shown && "bg-primary/10")}
                  >
                    <FileName file={f} />
                    {others.length > 0 && (
                      <span className="shrink-0 text-warn">{t("plans.alsoChanged", { tasks: others.join(", ") })}</span>
                    )}
                    <span className="ml-auto" />
                    <LineCount file={f} />
                  </button>
                  {shown && (
                    <div className="mt-1 flex h-80 flex-col rounded-md border border-border">
                      <FileChanges place={place} file={f} commit={work.to} from={work.from} epoch={epoch} />
                    </div>
                  )}
                </div>
              );
            })}
            {work && work.total > work.files.length && (
              <p className="text-muted-foreground">{t("git.shownOnly", { shown: work.files.length, total: work.total })}</p>
            )}
          </li>
        ))}
      </ul>
      <div className="flex flex-col items-start gap-2 px-3 pb-3 text-xs text-muted-foreground">
        {idle.length > 0 && <p>{t("plans.noFile", { tasks: idle.map((r) => r.task.number).join(", ") })}</p>}
        {along.length > 0 && <p className="text-warn">{t("plans.along", { tasks: along.join(", ") })}</p>}
        {done && <p className="text-ok">{done}</p>}
        {merged.length > 0 && (
          <p>
            <span className="text-ok">{t("plans.merged", { tasks: merged.map((r) => r.task.number).join(", ") })}</span>{" "}
            {t("plans.mergedWhere")}
          </p>
        )}
        {changed.length > 0 && (
          <>
            <p>{t("plans.mergeHint")}</p>
            <Button size="sm" disabled={chosen.length === 0} onClick={() => setMerging(true)}>
              {t("plans.merge", { count: chosen.length })}
            </Button>
          </>
        )}
      </div>
      {merging && (
        <MergeDialog
          project={plan.projectId}
          sessions={chosen.map((r) => r.session)}
          title={chosen.length === 1 && changed.length + merged.length > 1 ? chosen[0].task.title : plan.title}
          onClose={() => setMerging(false)}
          onDone={(text) => {
            setDone(text);
            setEpoch((n) => n + 1);
          }}
        />
      )}
    </div>
  );
}
