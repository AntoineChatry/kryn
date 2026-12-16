import { RefreshCw, X } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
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
import { Input } from "@/components/ui/input";
import { t } from "@/i18n";
import { relativeTime } from "@/lib/format";
import {
  errorMessage,
  ipc,
  type GitBranch,
  type GitChange,
  type GitChanges,
  type GitCommit,
  type GitCommitDetail,
} from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { FileChanges, FileName, Hint, useRequest } from "./files";

type Tab = "changes" | "history" | "branches";
const TABS: Tab[] = ["changes", "history", "branches"];

/** Git lists a repository inside this one as a folder. */
const canCommit = (f: GitChange) => f.kind !== "conflicted" && !f.path.endsWith("/");

/** Drafts survive a change of screen. */
const drafts = new Map<number, string>();

function ChangesTab({ project, branch, changes, selected, onSelect, onDone }: {
  project: number;
  /** `null`: on no branch; `undefined`: not read yet. */
  branch: string | null | undefined;
  changes: GitChanges;
  selected: GitChange | null;
  onSelect(f: GitChange): void;
  onDone(): void;
}) {
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [text, setTextState] = useState(drafts.get(project) ?? "");
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const setText = (v: string) => {
    drafts.set(project, v);
    setTextState(v);
  };
  const possible = changes.files.filter(canCommit);
  // A file that has no change any more is left out.
  const chosen = possible.filter((f) => checked.has(f.path));
  const toggle = (f: GitChange) => {
    const next = new Set(checked);
    if (!next.delete(f.path)) next.add(f.path);
    setChecked(next);
  };

  const commit = async () => {
    setConfirming(false);
    setBusy(true);
    setError(null);
    setDone(null);
    try {
      const { head } = await ipc.gitCommit(project, chosen.map((f) => f.path), text);
      setText("");
      setChecked(new Set());
      setDone(t("git.committed", { head }));
    } catch (e) {
      setError(errorMessage(e));
    }
    setBusy(false);
    onDone();
  };
  const secrets = chosen.filter((f) => f.sensitive);

  return (
    <>
      {changes.files.length === 0 ? (
        <Hint>{t("git.noChange")}</Hint>
      ) : (
        <label className="flex items-center gap-2 border-b border-border px-3 py-1.5 text-xs text-muted-foreground">
          <input
            type="checkbox"
            className="accent-primary"
            disabled={busy || possible.length === 0}
            checked={possible.length > 0 && chosen.length === possible.length}
            onChange={(e) => setChecked(new Set(e.target.checked ? possible.map((f) => f.path) : []))}
          />
          {t("git.selectAll")}
        </label>
      )}
      <div className="min-h-0 flex-1 overflow-auto">
        {changes.files.map((f) => (
          <div
            key={f.path}
            onClick={() => onSelect(f)}
            className={cn(
              "flex cursor-default items-center gap-2 px-3 py-1 hover:bg-accent/60",
              selected?.path === f.path && "bg-primary/10",
            )}
          >
            <input
              type="checkbox"
              className="accent-primary"
              aria-label={f.path}
              title={f.path.endsWith("/") ? t("git.otherRepository") : undefined}
              disabled={busy || !canCommit(f)}
              checked={canCommit(f) && checked.has(f.path)}
              onClick={(e) => e.stopPropagation()}
              onChange={() => toggle(f)}
            />
            <FileName file={f} />
          </div>
        ))}
        {changes.total > changes.files.length && (
          <Hint>{t("git.shownOnly", { shown: changes.files.length, total: changes.total })}</Hint>
        )}
      </div>
      <div className="flex flex-col gap-2 border-t border-border p-3">
        {error && (
          <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-xs text-destructive">
            <pre className="max-h-40 min-w-0 flex-1 overflow-auto font-mono whitespace-pre-wrap select-text">{error}</pre>
            <button type="button" onClick={() => setError(null)} title={t("common.close")}>
              <X className="size-3.5" />
            </button>
          </div>
        )}
        {done && <p className="text-xs text-ok">{done}</p>}
        <textarea
          value={text}
          rows={3}
          disabled={busy}
          onChange={(e) => setText(e.target.value)}
          placeholder={t("git.message")}
          aria-label={t("git.message")}
          className="resize-none rounded-md border border-input bg-input/20 px-2 py-1.5 text-[13px] outline-none select-text placeholder:text-muted-foreground focus:border-ring"
        />
        <Button size="sm" disabled={busy || branch === undefined || chosen.length === 0 || !text.trim()} onClick={() => setConfirming(true)}>
          {busy ? t("git.committing") : t("git.commit", { count: chosen.length })}
        </Button>
      </div>

      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {t("git.confirmTitle", { count: chosen.length, branch: branch ?? t("git.detached") })}
            </AlertDialogTitle>
            <AlertDialogDescription>{t("git.confirmText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <div className="flex min-w-0 flex-col gap-2 text-xs">
            {branch === null && <p className="text-warn">{t("git.confirmDetached")}</p>}
            {secrets.length > 0 && (
              <div className="text-warn">
                {t("git.confirmSensitive")}
                {secrets.map((f) => (
                  <div key={f.path} className="font-mono break-all">{visibleText(f.path)}</div>
                ))}
              </div>
            )}
            <pre className="max-h-32 overflow-auto rounded-md bg-accent/40 p-2 whitespace-pre-wrap select-text">{text.trim()}</pre>
            <div className="max-h-48 overflow-auto rounded-md border border-border py-1">
              {chosen.map((f) => (
                <div key={f.path} className="flex items-center gap-2 px-2 py-0.5">
                  <FileName file={f} />
                </div>
              ))}
            </div>
          </div>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction onClick={commit}>{t("git.confirm")}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}

function HistoryTab({ project, epoch, selected, onSelect }: {
  project: number;
  epoch: number;
  selected: string | null;
  onSelect(hash: string): void;
}) {
  const { data, error } = useRequest<GitCommit[]>(() => ipc.gitLog(project, 0), [project, epoch]);
  const [more, setMore] = useState<{ of: GitCommit[]; commits: GitCommit[]; end: boolean; error: string | null } | null>(null);
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>…</Hint>;
  if (data.length === 0) return <Hint>{t("git.noCommit")}</Hint>;
  // What was added to a list that was read again since is dropped.
  const next = more?.of === data ? more : { of: data, commits: [], end: false, error: null };
  const commits = [...data, ...next.commits];

  const loadMore = async () => {
    try {
      const page = await ipc.gitLog(project, commits.length);
      setMore({ of: data, commits: [...next.commits, ...page], end: page.length === 0, error: null });
    } catch (e) {
      setMore({ ...next, error: errorMessage(e) });
    }
  };

  return (
    <div className="min-h-0 flex-1 overflow-auto">
      {commits.map((c) => (
        <button
          key={c.hash}
          type="button"
          onClick={() => onSelect(c.hash)}
          className={cn(
            "flex w-full flex-col gap-0.5 border-b border-border px-3 py-1.5 text-left hover:bg-accent/60",
            selected === c.hash && "bg-primary/10",
          )}
        >
          <span className="w-full truncate text-[13px]" title={c.subject}>{visibleText(c.subject)}</span>
          <span className="flex w-full items-center gap-2 text-[11px] text-muted-foreground">
            <span className="shrink-0 font-mono">{c.short}</span>
            <span className="min-w-0 truncate">{t("git.author", { author: visibleText(c.author), date: relativeTime(c.date) })}</span>
            {c.refs.map((r) => (
              <span key={r} className="max-w-32 shrink-0 truncate rounded border border-primary/40 px-1 text-primary" title={r}>
                {r.replace("HEAD -> ", "")}
              </span>
            ))}
          </span>
        </button>
      ))}
      {next.error && <Hint>{next.error}</Hint>}
      {/* The first page is full: there may be others. */}
      {!next.end && data.length >= 50 && (
        <div className="p-3">
          <Button size="sm" variant="outline" onClick={loadMore}>{t("git.more")}</Button>
        </div>
      )}
    </div>
  );
}

function CommitView({ project, hash }: { project: number; hash: string }) {
  const { data, error } = useRequest<GitCommitDetail>(() => ipc.gitCommitDetail(project, hash), [project, hash]);
  const [file, setFile] = useState<GitChange | null>(null);
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>…</Hint>;
  const shown = file ?? data.files[0] ?? null;
  return (
    <>
      <pre className="max-h-40 shrink-0 overflow-auto border-b border-border px-3 py-2 font-sans text-[13px] whitespace-pre-wrap select-text">
        {visibleMessage(data.message)}
      </pre>
      <div className="max-h-40 shrink-0 overflow-auto border-b border-border py-1">
        {data.files.length === 0 && <Hint>{t("git.noFile")}</Hint>}
        {data.files.map((f) => (
          <button
            key={f.path}
            type="button"
            onClick={() => setFile(f)}
            className={cn("flex w-full items-center gap-2 px-3 py-0.5 text-left hover:bg-accent/60", shown === f && "bg-primary/10")}
          >
            <FileName file={f} />
          </button>
        ))}
        {data.total > data.files.length && (
          <Hint>{t("git.shownOnly", { shown: data.files.length, total: data.total })}</Hint>
        )}
      </div>
      {shown && <FileChanges project={project} file={shown} commit={hash} epoch={0} />}
    </>
  );
}

const visibleMessage = (text: string) => text.split("\n").map(visibleText).join("\n");

function BranchesTab({ project, epoch, onDone }: { project: number; epoch: number; onDone(): void }) {
  const { data, error } = useRequest<GitBranch[]>(() => ipc.gitBranches(project), [project, epoch]);
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setFailure(null);
    try {
      await action();
      setName("");
    } catch (e) {
      setFailure(errorMessage(e));
    }
    setBusy(false);
    onDone();
  };

  return (
    <>
      <form
        className="flex items-center gap-2 border-b border-border p-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) void run(() => ipc.gitCreateBranch(project, name.trim()));
        }}
      >
        <Input value={name} disabled={busy} onChange={(e) => setName(e.target.value)} placeholder={t("git.newBranch")} aria-label={t("git.newBranch")} />
        <Button size="sm" type="submit" disabled={busy || !name.trim()}>{t("git.createBranch")}</Button>
      </form>
      {failure && (
        <pre className="max-h-40 shrink-0 overflow-auto border-b border-border px-3 py-2 font-mono text-xs whitespace-pre-wrap text-destructive select-text">
          {failure}
        </pre>
      )}
      <div className="min-h-0 flex-1 overflow-auto">
        {error && <Hint>{error}</Hint>}
        {data?.length === 0 && <Hint>{t("git.noCommit")}</Hint>}
        {data?.map((b) => (
          <div key={b.name} className="flex items-center gap-2 border-b border-border px-3 py-1.5">
            <div className="min-w-0 flex-1">
              <div className="truncate font-mono text-xs" title={b.name}>
                {visibleText(b.name)}
                {b.upstream && <span className="text-muted-foreground"> → {b.upstream}</span>}
              </div>
              <div className="truncate text-[11px] text-muted-foreground" title={b.subject}>
                {relativeTime(b.date)} · {visibleText(b.subject)}
              </div>
            </div>
            {b.current ? (
              <span className="shrink-0 text-xs text-ok">{t("git.current")}</span>
            ) : (
              <Button
                size="xs"
                variant="outline"
                disabled={busy}
                title={t("git.switchHint")}
                onClick={() => run(() => ipc.gitSwitchBranch(project, b.name))}
              >
                {t("git.switch")}
              </Button>
            )}
          </div>
        ))}
      </div>
    </>
  );
}

function Repository({ project }: { project: number }) {
  const [tab, setTab] = useState<Tab>("changes");
  /** Incremented to read everything again. */
  const [epoch, setEpoch] = useState(0);
  const [file, setFile] = useState<GitChange | null>(null);
  const [commit, setCommit] = useState<string | null>(null);
  const { data: changes, error } = useRequest<GitChanges>(() => ipc.gitChanges(project), [project, epoch]);
  const git = useProjects((s) => s.git[project]);
  const status = git && !git.loading && "status" in git && git.status.state === "repo" ? git.status : null;
  // Kept while the state is read again.
  const [branch, setBranch] = useState<string | null>();
  useEffect(() => {
    if (status) setBranch(status.branch);
  }, [status]);

  const refresh = useCallback(() => {
    setEpoch((e) => e + 1);
    void useProjects.getState().refreshGit(project);
  }, [project]);
  // The branch may have changed since it was last read.
  useEffect(() => void useProjects.getState().refreshGit(project), [project]);

  // The kind of a file changes when it is staged in a terminal, for example.
  const shown = changes?.files.find((f) => f.path === file?.path) ?? null;

  return (
    <div className="flex h-full">
      <section className="flex w-[360px] shrink-0 flex-col border-r border-border">
        <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border px-2">
          {TABS.map((x) => (
            <button
              key={x}
              type="button"
              aria-pressed={tab === x}
              onClick={() => setTab(x)}
              className={cn(
                "rounded-md px-2 py-1 text-[13px]",
                tab === x ? "bg-primary/12 text-foreground" : "text-muted-foreground hover:bg-accent hover:text-foreground",
              )}
            >
              {t(`git.tabs.${x}`)}
              {x === "changes" && changes !== null && changes.total > 0 && ` (${changes.total})`}
            </button>
          ))}
          <button
            type="button"
            title={t("git.refresh")}
            onClick={refresh}
            className="ml-auto rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-foreground"
          >
            <RefreshCw className="size-3.5" />
          </button>
        </div>
        {error ? (
          <Hint>{error}</Hint>
        ) : tab === "changes" ? (
          changes && (
            <ChangesTab project={project} branch={branch} changes={changes} selected={shown} onSelect={setFile} onDone={refresh} />
          )
        ) : tab === "history" ? (
          <HistoryTab project={project} epoch={epoch} selected={commit} onSelect={setCommit} />
        ) : (
          <BranchesTab project={project} epoch={epoch} onDone={refresh} />
        )}
      </section>
      <section className="flex min-w-0 flex-1 flex-col">
        {tab === "changes" &&
          (shown ? (
            <FileChanges project={project} file={shown} commit={null} epoch={epoch} />
          ) : (
            changes !== null && changes.files.length > 0 && <Hint>{t("git.selectFile")}</Hint>
          ))}
        {tab === "history" &&
          (commit ? <CommitView key={commit} project={project} hash={commit} /> : !error && <Hint>{t("git.selectCommit")}</Hint>)}
      </section>
    </div>
  );
}

export function GitPage() {
  const project = useCurrentProject();
  if (!project) return <Hint>{t("git.noProject")}</Hint>;
  return <Repository key={project.id} project={project.id} />;
}
