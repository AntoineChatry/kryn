import { ArrowDownToLine, ArrowUpFromLine, RefreshCw, Sparkles, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useState } from "react";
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
import { relativeTime, sessionTitle } from "@/lib/format";
import {
  errorMessage,
  ipc,
  type GitBranch,
  type GitChange,
  type GitChanges,
  type GitCommit,
  type GitCommitDetail,
  type GitExchanged,
  type GitPlace,
  type RepoStatus,
} from "@/lib/ipc";
import { KEYS, settings } from "@/lib/settings";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { readSmallModel } from "@/features/settings/SmallModelSection";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";
import {
  FileChanges,
  FileName,
  Hint,
  partsOf,
  useRequest,
  type Blocks,
} from "./files";
import { FIRST_VIEW, GithubLists, type GithubView } from "./Github";
import { GithubDetail } from "./GithubDetail";
import { GithubNew } from "./GithubNew";
import { NotesPanel, useNotes } from "./notes";

type Tab = "changes" | "history" | "branches" | "github";
const TABS: Tab[] = ["changes", "history", "branches", "github"];

/** Git lists a repository inside this one as a folder. */
const canCommit = (f: GitChange) => f.kind !== "conflicted" && !f.path.endsWith("/");

/** Drafts survive a change of screen. */
const drafts = new Map<string, string>();
const keyOf = (p: GitPlace) => `${p.project} ${p.session}`;

/** A merge in progress: each file in conflict, then its end or its cancellation. */
/** `onCommitted`: the message to show once the panel is gone. */
function MergePanel({
  place,
  changes,
  onDone,
  onCommitted,
}: {
  place: GitPlace;
  changes: GitChanges;
  onDone(): void;
  onCommitted(text: string): void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [aborting, setAborting] = useState(false);
  const conflicted = changes.files.filter((f) => f.kind === "conflicted");
  const act = async (action: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
    }
    setBusy(false);
    onDone();
  };
  return (
    <div className="flex flex-col gap-2 border-t border-border p-3 text-xs">
      <p className="font-medium">
        {t("git.merging", {
          message: changes.merging || t("git.mergeUnnamed"),
        })}
      </p>
      <p className="text-muted-foreground">
        {conflicted.length > 0
          ? t("git.conflictsHint")
          : t("git.conflictsDone")}
      </p>
      {conflicted.length > 0 && (
        <div className="max-h-48 overflow-auto rounded-md border border-border py-0.5">
          {conflicted.map((f) => (
            <div key={f.path} className="flex items-center gap-1 px-2 py-0.5">
              <span
                className="min-w-0 flex-1 truncate font-mono"
                title={f.path}
              >
                {visibleText(f.path)}
              </span>
              <Button
                size="xs"
                variant="ghost"
                disabled={busy}
                title={t("git.takeOursHint")}
                onClick={() =>
                  act(() => ipc.gitConflictTake(place, f.path, "ours"))
                }
              >
                {t("git.takeOurs")}
              </Button>
              <Button
                size="xs"
                variant="ghost"
                disabled={busy}
                title={t("git.takeTheirsHint")}
                onClick={() =>
                  act(() => ipc.gitConflictTake(place, f.path, "theirs"))
                }
              >
                {t("git.takeTheirs")}
              </Button>
              <Button
                size="xs"
                variant="outline"
                disabled={busy}
                title={t("git.resolvedHint")}
                onClick={() =>
                  act(() => ipc.gitConflictResolved(place, f.path))
                }
              >
                {t("git.resolved")}
              </Button>
            </div>
          ))}
        </div>
      )}
      {error && (
        <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-destructive">
          <pre className="max-h-40 min-w-0 flex-1 overflow-auto font-mono whitespace-pre-wrap select-text">
            {error}
          </pre>
          <button
            type="button"
            onClick={() => setError(null)}
            title={t("common.close")}
          >
            <X className="size-3.5" />
          </button>
        </div>
      )}
      <div className="flex gap-2">
        <Button
          size="sm"
          className="flex-1"
          disabled={busy || conflicted.length > 0}
          onClick={() =>
            act(async () => {
              const { head } = await ipc.gitConflictFinish(place);
              onCommitted(t("git.committed", { head }));
            })
          }
        >
          {t("git.finishMerge")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={busy}
          onClick={() => setAborting(true)}
        >
          {t("git.abortMerge")}
        </Button>
      </div>
      <AlertDialog open={aborting} onOpenChange={setAborting}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("git.abortTitle")}</AlertDialogTitle>
            <AlertDialogDescription>
              {t("git.abortText")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              onClick={() => act(() => ipc.gitConflictAbort(place))}
            >
              {t("git.abortMerge")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function ChangesTab({
  place,
  branch,
  changes,
  selected,
  onSelect,
  onDone,
  checked,
  setChecked,
  blocks,
  onCommitted,
}: {
  place: GitPlace;
  /** `null`: on no branch; `undefined`: not read yet. */
  branch: string | null | undefined;
  changes: GitChanges;
  selected: GitChange | null;
  onSelect(f: GitChange): void;
  onDone(): void;
  checked: ReadonlySet<string>;
  setChecked(s: ReadonlySet<string>): void;
  blocks: Readonly<Record<string, Blocks>>;
  onCommitted(): void;
}) {
  const [text, setTextState] = useState(drafts.get(keyOf(place)) ?? "");
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);
  // Only when a small model writes the messages of commits (Settings).
  const canPropose = readSmallModel(settings.get<unknown>(KEYS.smallModel, null))?.commits === true;

  const setText = (v: string) => {
    drafts.set(keyOf(place), v);
    setTextState(v);
  };
  // During a merge, only the whole merge can be committed.
  const possible =
    changes.merging === null ? changes.files.filter(canCommit) : [];
  // A file that has no change any more is left out.
  const checkedFiles = possible.filter((f) => checked.has(f.path));
  const { whole, partial } = partsOf(
    checkedFiles.map((f) => f.path),
    blocks,
  );
  // Those of which every block is left out are not committed.
  const chosen = checkedFiles.filter(
    (f) => whole.includes(f.path) || partial.some((p) => p.path === f.path),
  );
  const blocksOf = (f: GitChange) => {
    const p = partial.find((x) => x.path === f.path);
    return (
      p &&
      t("git.blocks", {
        count: p.hunks.length,
        total: blocks[f.path].all.length,
      })
    );
  };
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
      const { head } = await ipc.gitCommit(place, whole, text, partial);
      setText("");
      setChecked(new Set());
      onCommitted();
      setDone(t("git.committed", { head }));
    } catch (e) {
      setError(errorMessage(e));
    }
    setBusy(false);
    onDone();
  };
  const secrets = chosen.filter((f) => f.sensitive);

  const propose = async () => {
    setWriting(true);
    setError(null);
    try {
      setText(await ipc.assistCommitMessage(place, whole, partial));
    } catch (e) {
      setError(errorMessage(e));
    }
    setWriting(false);
  };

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
            checked={
              possible.length > 0 && checkedFiles.length === possible.length
            }
            onChange={(e) =>
              setChecked(
                new Set(e.target.checked ? possible.map((f) => f.path) : []),
              )
            }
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
              title={
                f.path.endsWith("/") ? t("git.otherRepository") : undefined
              }
              disabled={busy || !possible.includes(f)}
              checked={possible.includes(f) && checked.has(f.path)}
              onClick={(e) => e.stopPropagation()}
              onChange={() => toggle(f)}
            />
            <FileName file={f} />
            {checked.has(f.path) && blocksOf(f) && (
              <span className="ml-auto shrink-0 text-[11px] text-muted-foreground">
                {blocksOf(f)}
              </span>
            )}
          </div>
        ))}
        {changes.total > changes.files.length && (
          <Hint>{t("git.shownOnly", { shown: changes.files.length, total: changes.total })}</Hint>
        )}
      </div>
      {changes.merging !== null ? (
        <MergePanel
          place={place}
          changes={changes}
          onDone={onDone}
          onCommitted={setDone}
        />
      ) : (
        <div className="flex flex-col gap-2 border-t border-border p-3">
          {error && (
            <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-xs text-destructive">
              <pre className="max-h-40 min-w-0 flex-1 overflow-auto font-mono whitespace-pre-wrap select-text">
                {error}
              </pre>
              <button
                type="button"
                onClick={() => setError(null)}
                title={t("common.close")}
              >
                <X className="size-3.5" />
              </button>
            </div>
          )}
          {done && <p className="text-xs text-ok">{done}</p>}
          {canPropose && (
            <Button
              variant="ghost"
              size="sm"
              className="self-end"
              disabled={busy || writing || chosen.length === 0}
              onClick={() => void propose()}
              title={t("git.proposeHint")}
            >
              <Sparkles />
              {writing ? t("git.proposing") : t("git.propose")}
            </Button>
          )}
          <textarea
            value={text}
            rows={3}
            disabled={busy || writing}
            onChange={(e) => setText(e.target.value)}
            placeholder={t("git.message")}
            aria-label={t("git.message")}
            className="resize-none rounded-md border border-input bg-input/20 px-2 py-1.5 text-[13px] outline-none select-text placeholder:text-muted-foreground focus:border-ring"
          />
          <Button
            size="sm"
            disabled={
              busy ||
              branch === undefined ||
              chosen.length === 0 ||
              !text.trim()
            }
            onClick={() => setConfirming(true)}
          >
            {busy
              ? t("git.committing")
              : t("git.commit", { count: chosen.length })}
          </Button>
        </div>
      )}

      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {t("git.confirmTitle", { count: chosen.length, branch: branch ?? t("git.detached") })}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {t(
                partial.length > 0
                  ? "git.confirmTextBlocks"
                  : "git.confirmText",
              )}
            </AlertDialogDescription>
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
                  {blocksOf(f) && (
                    <span className="ml-auto shrink-0 text-muted-foreground">
                      {blocksOf(f)}
                    </span>
                  )}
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

function HistoryTab({ place, epoch, selected, onSelect }: {
  place: GitPlace;
  epoch: number;
  selected: string | null;
  onSelect(hash: string): void;
}) {
  const { data, error } = useRequest<GitCommit[]>(() => ipc.gitLog(place, 0), [place, epoch]);
  const [more, setMore] = useState<{ of: GitCommit[]; commits: GitCommit[]; end: boolean; error: string | null } | null>(null);
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>…</Hint>;
  if (data.length === 0) return <Hint>{t("git.noCommit")}</Hint>;
  // What was added to a list that was read again since is dropped.
  const next = more?.of === data ? more : { of: data, commits: [], end: false, error: null };
  const commits = [...data, ...next.commits];

  const loadMore = async () => {
    try {
      const page = await ipc.gitLog(place, commits.length);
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

function CommitView({ place, hash }: { place: GitPlace; hash: string }) {
  const { data, error } = useRequest<GitCommitDetail>(() => ipc.gitCommitDetail(place, hash), [place, hash]);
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
      {shown && <FileChanges place={place} file={shown} commit={hash} epoch={0} />}
    </>
  );
}

const visibleMessage = (text: string) => text.split("\n").map(visibleText).join("\n");

function BranchesTab({ place, epoch, onDone }: { place: GitPlace; epoch: number; onDone(): void }) {
  const { data, error } = useRequest<GitBranch[]>(() => ipc.gitBranches(place), [place, epoch]);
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
          if (name.trim()) void run(() => ipc.gitCreateBranch(place, name.trim()));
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
                onClick={() => run(() => ipc.gitSwitchBranch(place, b.name))}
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

/** Sending and bringing commits, in the folder of the project. */
function ServerBar({
  project,
  status,
  onDone,
  pushAsked,
  onPushAsked,
}: {
  project: number;
  status: RepoStatus;
  onDone(): void;
  /** Another part of the screen asks to send the branch. */
  pushAsked: boolean;
  /** The question is shown: not again when this bar comes back. */
  onPushAsked(): void;
}) {
  const [busy, setBusy] = useState<"push" | "pull" | "merge" | "fetch" | null>(
    null,
  );
  const [confirming, setConfirming] = useState(false);
  /** Commits to merge, once the server has new ones and so does the branch. */
  const [proposed, setProposed] = useState<GitExchanged | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const { branch, upstream, ahead, behind } = status;
  useEffect(() => {
    if (!pushAsked) return;
    setConfirming(true);
    onPushAsked();
  }, [pushAsked, onPushAsked]);

  const run = async (what: "push" | "pull" | "merge" | "fetch") => {
    setConfirming(false);
    setProposed(null);
    setBusy(what);
    setError(null);
    setDone(null);
    try {
      if (what === "fetch") await ipc.gitFetch(project);
      else {
        const r =
          what === "push"
            ? await ipc.gitPush(project)
            : await ipc.gitPull(project, what === "merge");
        if (r.merge === "proposed") setProposed(r);
        // The merge panel shows its conflicts.
        else if (r.merge !== "conflicts") {
          const key =
            r.merge === "done"
              ? "git.pulledMerged"
              : r.commits === 0
                ? "git.upToDate"
                : what === "push"
                  ? "git.pushed"
                  : "git.pulled";
          setDone(t(key, { count: r.commits, upstream: r.upstream }));
        }
      }
    } catch (e) {
      setError(errorMessage(e));
    }
    setBusy(null);
    onDone();
  };

  return (
    <div className="flex shrink-0 flex-col gap-1 border-b border-border px-3 py-1.5 text-xs">
      <div className="flex items-center gap-1.5">
        <span
          className="min-w-0 flex-1 truncate text-muted-foreground"
          title={upstream ? t("git.trackingHint", { upstream, ahead: ahead ?? 0, behind: behind ?? 0 }) : undefined}
        >
          {upstream
            ? t("git.tracking", { upstream, ahead: ahead ?? 0, behind: behind ?? 0 })
            : branch
              ? t("git.noUpstream")
              : t("git.detached")}
        </span>
        <button
          type="button"
          title={t("git.fetchHint")}
          disabled={busy !== null || !branch}
          onClick={() => void run("fetch")}
          className="rounded-md p-1 text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
        >
          <RefreshCw className={cn("size-3.5", busy === "fetch" && "animate-spin")} />
        </button>
        <Button size="xs" variant="outline" disabled={busy !== null || !upstream} title={t("git.pullHint")} onClick={() => void run("pull")}>
          <ArrowDownToLine className="size-3.5" />
          {busy === "pull" || busy === "merge" ? "…" : t("git.pull")}
        </Button>
        <Button size="xs" variant="outline" disabled={busy !== null || !branch} title={t("git.pushHint")} onClick={() => setConfirming(true)}>
          <ArrowUpFromLine className="size-3.5" />
          {busy === "push" ? "…" : t("git.push")}
        </Button>
      </div>
      {error && (
        <div className="flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-destructive">
          <pre className="max-h-40 min-w-0 flex-1 overflow-auto font-mono whitespace-pre-wrap select-text">{error}</pre>
          <button type="button" onClick={() => setError(null)} title={t("common.close")}>
            <X className="size-3.5" />
          </button>
        </div>
      )}
      {done && <p className="text-ok">{done}</p>}

      <AlertDialog open={confirming} onOpenChange={setConfirming}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {upstream ? t("git.pushTitle", { branch, upstream }) : t("git.pushFirstTitle", { branch })}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {upstream ? t("git.pushText", { count: ahead ?? 0 }) : t("git.pushFirstText")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void run("push")}>{t("git.push")}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>

      <AlertDialog
        open={proposed !== null}
        onOpenChange={(open) => !open && setProposed(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {t("git.mergeTitle", {
                upstream: proposed?.upstream,
                branch: proposed?.branch,
              })}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {t("git.mergeText", {
                count: proposed?.commits ?? 0,
                upstream: proposed?.upstream,
                branch: proposed?.branch,
              })}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void run("merge")}>
              {t("git.mergeAction")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

function Repository({ place }: { place: GitPlace }) {
  const [tab, setTab] = useState<Tab>("changes");
  /** Incremented to read everything again. */
  const [epoch, setEpoch] = useState(0);
  const [file, setFile] = useState<GitChange | null>(null);
  const [commit, setCommit] = useState<string | null>(null);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [blocks, setBlocks] = useState<Readonly<Record<string, Blocks>>>({});
  const [github, setGithub] = useState<GithubView>(FIRST_VIEW);
  const [pushAsked, setPushAsked] = useState(false);
  const forgetPush = useCallback(() => setPushAsked(false), []);
  const notes = useNotes(place);
  const { data: changes, error } = useRequest<GitChanges>(
    () => ipc.gitChanges(place),
    [place, epoch],
  );
  const { project, session } = place;
  const git = useProjects((s) => s.git[project]);
  const status = git && !git.loading && "status" in git && git.status.state === "repo" ? git.status : null;
  // Kept while the state is read again.
  const [branch, setBranch] = useState<string | null>();
  const [lastStatus, setLastStatus] = useState<RepoStatus | null>(null);
  useEffect(() => {
    if (status) setLastStatus(status);
  }, [status]);
  useEffect(() => {
    if (status && session === null) setBranch(status.branch);
  }, [status, session]);
  useEffect(() => {
    if (session === null) return;
    let stale = false;
    // If it fails, so does the list of changes, which shows why.
    ipc.gitBranches(place).then((b) => !stale && setBranch(b.find((x) => x.current)?.name ?? null), () => undefined);
    return () => void (stale = true);
  }, [place, session, epoch]);

  const refresh = useCallback(() => {
    setEpoch((e) => e + 1);
    void useProjects.getState().refreshGit(project);
  }, [project]);
  // The branch may have changed since it was last read.
  useEffect(() => void useProjects.getState().refreshGit(project), [project]);

  // The kind of a file changes when it is staged in a terminal, for example.
  const shown = changes?.files.find((f) => f.path === file?.path) ?? null;
  const shownPath = shown?.path;
  const setFileBlocks = useCallback(
    (b: Blocks) => {
      if (shownPath !== undefined)
        setBlocks((all) => ({ ...all, [shownPath]: b }));
    },
    [shownPath],
  );

  return (
    <div className="flex min-h-0 flex-1">
      <section className="flex w-[360px] shrink-0 flex-col border-r border-border">
        <div className="flex h-10 shrink-0 items-center gap-1 border-b border-border px-2">
          {/* The copies of the sessions have no server. */}
          {TABS.filter((x) => x !== "github" || session === null).map((x) => (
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
        {session === null && lastStatus && <ServerBar project={project} status={lastStatus} onDone={refresh} pushAsked={pushAsked} onPushAsked={forgetPush} />}
        {error ? (
          <Hint>{error}</Hint>
        ) : tab === "changes" ? (
          changes && (
            <ChangesTab
              place={place}
              branch={branch}
              changes={changes}
              selected={shown}
              onSelect={setFile}
              onDone={refresh}
              checked={checked}
              setChecked={setChecked}
              blocks={blocks}
              onCommitted={() => setBlocks({})}
            />
          )
        ) : tab === "history" ? (
          <HistoryTab place={place} epoch={epoch} selected={commit} onSelect={setCommit} />
        ) : tab === "branches" ? (
          <BranchesTab place={place} epoch={epoch} onDone={refresh} />
        ) : (
          <GithubLists project={project} epoch={epoch} view={github} onView={setGithub} />
        )}
      </section>
      <section className="flex min-w-0 flex-1 flex-col">
        {tab === "changes" &&
          (shown ? (
            <FileChanges
              place={place}
              file={shown}
              commit={null}
              epoch={epoch}
              blocks={
                checked.has(shown.path)
                  ? {
                      kept: blocks[shown.path],
                      onChange: setFileBlocks,
                    }
                  : undefined
              }
              comments={notes}
            />
          ) : (
            changes !== null && changes.files.length > 0 && <Hint>{t("git.selectFile")}</Hint>
          ))}
        {tab === "changes" && (shown || notes.list.length > 0) && <NotesPanel place={place} notes={notes} />}
        {tab === "history" &&
          (commit ? <CommitView key={commit} place={place} hash={commit} /> : !error && <Hint>{t("git.selectCommit")}</Hint>)}
        {tab === "github" &&
          github.repo !== null &&
          (github.open === null ? (
            <Hint>{t("github.select")}</Hint>
          ) : github.open === "new" ? (
            <GithubNew
              key={github.repo}
              project={project}
              repo={github.repo}
              epoch={epoch}
              onPush={() => setPushAsked(true)}
              onOpen={(number) => {
                setGithub({ ...github, kind: "pull", open: { kind: "pull", number } });
                refresh();
              }}
            />
          ) : (
            <GithubDetail
              key={`${github.repo} ${github.open.kind} ${github.open.number}`}
              place={place}
              repo={github.repo}
              kind={github.open.kind}
              number={github.open.number}
              epoch={epoch}
            />
          ))}
      </section>
    </div>
  );
}

/** The folder of the project and the copies of its sessions. */
function Places({ project }: { project: number }) {
  const { sessions, projectId, loadProject } = useSessions();
  const { gitSession, setGitSession } = useUi();
  useEffect(() => void loadProject(project), [project, loadProject]);
  const copies = projectId === project ? sessions.filter((s) => s.worktree) : [];
  const session = copies.some((s) => s.id === gitSession) ? gitSession : null;
  const place = useMemo(() => ({ project, session }), [project, session]);
  return (
    <div className="flex h-full flex-col">
      {copies.length > 0 && (
        <label className="flex h-10 shrink-0 items-center gap-2 border-b border-border px-3 text-xs text-muted-foreground">
          {t("git.place")}
          <select
            value={session ?? ""}
            onChange={(e) => setGitSession(e.target.value ? Number(e.target.value) : null)}
            className="h-7 max-w-[480px] min-w-0 truncate rounded-md border border-input bg-popover px-2 text-foreground outline-none focus-visible:border-ring"
          >
            <option value="">{t("git.projectFolder")}</option>
            {copies.map((s) => (
              <option key={s.id} value={s.id}>
                {t("git.copyOf", { title: sessionTitle(s.title), branch: s.worktree?.branch ?? "" })}
              </option>
            ))}
          </select>
        </label>
      )}
      <Repository key={session ?? 0} place={place} />
    </div>
  );
}

export function GitPage() {
  const project = useCurrentProject();
  if (!project) return <Hint>{t("git.noProject")}</Hint>;
  return <Places key={project.id} project={project.id} />;
}
