import { ExternalLink } from "lucide-react";
import { useState } from "react";
import { Markdown } from "@/components/Markdown";
import { Button } from "@/components/ui/button";
import { openSession } from "@/features/sessions/ActiveSessions";
import { FileDiffView } from "@/features/sessions/DiffView";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { relativeTime, sessionTitle } from "@/lib/format";
import { githubMessage, reviewState } from "@/lib/github-text";
import { errorMessage, ipc, type GithubIssueDetail, type GithubPullDetail, type GithubPullDiff, type GithubRemark, type GitPlace } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useSessions } from "@/stores/sessions";
import { changeNotes, FileName, hasLines, Hint, LineCount, useRequest } from "./files";
import { CheckIcon, Tag, type GithubKind } from "./Github";
import { useTarget } from "./notes";

type Item = GithubPullDetail | GithubIssueDetail;
type Part = "talk" | "files";

const stateText = (state: string) =>
  state === "OPEN" || state === "CLOSED" || state === "MERGED" ? t(`github.state.${state}`) : visibleText(state);

function Remark({ remark }: { remark: GithubRemark }) {
  const review = remark.state && reviewState(remark.state);
  return (
    <li className="rounded-md border border-border">
      <div className="flex flex-wrap items-center gap-2 border-b border-border px-2.5 py-1 text-[0.6875rem] text-muted-foreground">
        <span className="font-medium text-foreground">{visibleText(remark.author)}</span>
        <span>{relativeTime(remark.date)}</span>
        {review && (
          <span className={cn(remark.state === "APPROVED" && "text-ok", remark.state === "CHANGES_REQUESTED" && "text-destructive")}>{review}</span>
        )}
        {remark.path && (
          <span className="min-w-0 truncate font-mono" title={remark.path}>
            {visibleText(remark.path)}
            {remark.line !== null && `:${remark.line}`}
          </span>
        )}
      </div>
      {remark.body.trim() && (
        <div className="px-2.5 py-1.5 text-[0.8125rem]">
          <Markdown text={remark.body} />
        </div>
      )}
    </li>
  );
}

function Talk({ item }: { item: Item }) {
  const checks = "checkList" in item ? item.checkList : [];
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto p-3">
      {item.body.trim() ? (
        <div className="text-[0.8125rem]">
          <Markdown text={item.body} />
        </div>
      ) : (
        <p className="text-muted-foreground">{t("github.noBody")}</p>
      )}
      {"checkList" in item && (
        <section className="text-xs">
          <h3 className="mb-1 font-medium">{t("github.checksTitle", { n: checks.length })}</h3>
          {checks.length === 0 && <p className="text-muted-foreground">{t("github.noCheck")}</p>}
          <ul className="flex max-h-40 flex-col gap-0.5 overflow-auto">
            {checks.map((c, i) => (
              <li key={i} className="flex items-center gap-1.5">
                <CheckIcon state={c.state} />
                <span className="min-w-0 truncate" title={c.name}>{visibleText(c.name)}</span>
              </li>
            ))}
          </ul>
        </section>
      )}
      <section className="text-xs">
        <h3 className="mb-1 font-medium">{t("github.remarks", { n: item.remarks.length + item.older })}</h3>
        {"linesError" in item && item.linesError && (
          <p className="mb-1 text-warn select-text">
            {t("github.linesError")} {translateMessage(item.linesError)}
          </p>
        )}
        {"linesCut" in item && item.linesCut && <p className="mb-1 text-warn">{t("github.linesCut")}</p>}
        {item.older > 0 && <p className="mb-1 text-warn">{t("github.older", { count: item.older })}</p>}
        <ul className="flex flex-col gap-2">
          {item.remarks.map((r, i) => (
            <Remark key={i} remark={r} />
          ))}
        </ul>
      </section>
    </div>
  );
}

function Files({ project, repo, item, epoch }: { project: number; repo: string; item: GithubPullDetail; epoch: number }) {
  const { data, error } = useRequest<GithubPullDiff[]>(() => ipc.githubPullDiff(project, repo, item.number), [project, repo, item.number, epoch]);
  const [path, setPath] = useState<string | null>(null);
  if (error)
    // GitHub refuses the largest ones.
    return (
      <div className="min-h-0 flex-1 overflow-auto">
        <p className="px-3 pt-3 text-xs text-warn select-text">
          {t("github.noDiff")} {error}
        </p>
        <ul className="px-3 py-2">
          {item.files.map((f) => (
            <li key={f.path} className="flex items-center gap-2 py-0.5">
              <span className="min-w-0 truncate font-mono text-xs" title={f.path}>{visibleText(f.path)}</span>
              <LineCount file={f} />
            </li>
          ))}
        </ul>
        {item.changedFiles > item.files.length && (
          <Hint>{t("github.filesShown", { shown: item.files.length, total: item.changedFiles })}</Hint>
        )}
      </div>
    );
  if (!data) return <Hint>{t("github.asking")}</Hint>;
  if (data.length === 0) return <Hint>{t("github.noFile")}</Hint>;
  const shown = data.find((f) => f.file.path === path) ?? data[0];
  const notes = changeNotes(shown.file, shown.changes);
  return (
    <>
      <div className="max-h-40 shrink-0 overflow-auto border-b border-border py-1">
        {data.map((f) => (
          <button
            key={f.file.path}
            type="button"
            onClick={() => setPath(f.file.path)}
            className={cn("flex w-full items-center gap-2 px-3 py-0.5 text-left hover:bg-accent/60", shown === f && "bg-primary/10")}
          >
            <FileName file={f.file} />
            <LineCount file={f.changes.diff} />
          </button>
        ))}
        {item.changedFiles > data.length && <Hint>{t("github.filesShown", { shown: data.length, total: item.changedFiles })}</Hint>}
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-2 p-3">
        {notes.length > 0 && <p className="text-xs text-muted-foreground">{notes.join(" · ")}</p>}
        {hasLines(shown.changes) && <FileDiffView key={shown.file.path} diff={shown.changes.diff} className="min-h-0 flex-1" />}
      </div>
    </>
  );
}

/** An issue or a pull request: read here, changed on GitHub. */
export function GithubDetail({ place, repo, kind, number, epoch }: {
  place: GitPlace;
  repo: string;
  kind: GithubKind;
  number: number;
  epoch: number;
}) {
  const { project } = place;
  const { data, error } = useRequest<Item>(
    () => (kind === "pull" ? ipc.githubPull(project, repo, number) : ipc.githubIssue(project, repo, number)),
    [project, repo, kind, number, epoch],
  );
  const [part, setPart] = useState<Part>("talk");
  const [failure, setFailure] = useState<string | null>(null);
  const target = useTarget(place);
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>{t("github.asking")}</Hint>;
  const pull = "head" in data ? data : null;
  const give = async () => {
    if (!target) return;
    useSessions.getState().giveBack(target.id, githubMessage(kind, data));
    await openSession(target);
  };
  return (
    <>
      <header className="flex shrink-0 flex-col gap-1.5 border-b border-border px-3 py-2">
        <h2 className="text-sm font-medium break-words select-text">
          <span className="font-mono text-muted-foreground">#{data.number}</span> {visibleText(data.title)}
        </h2>
        <div className="flex flex-wrap items-center gap-2 text-[0.6875rem] text-muted-foreground">
          <Tag>{stateText(data.state)}</Tag>
          {pull?.draft && <Tag>{t("github.draft")}</Tag>}
          <span>{t("git.author", { author: visibleText(data.author), date: relativeTime(data.createdAt) })}</span>
          {pull && (
            <span className="min-w-0 truncate font-mono select-text">
              {visibleText(pull.head)} → {visibleText(pull.base)}
            </span>
          )}
          {"labels" in data && data.labels.map((l) => <Tag key={l}>{visibleText(l)}</Tag>)}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            size="xs"
            variant="outline"
            title={data.url}
            onClick={() => void ipc.openExternal(data.url).catch((e) => setFailure(errorMessage(e)))}
          >
            <ExternalLink /> {t("github.open")}
          </Button>
          {target ? (
            <Button size="xs" className="max-w-80" title={t("github.giveHint")} onClick={() => void give()}>
              <span className="truncate">{t("diffNotes.give", { title: sessionTitle(target.title) })}</span>
            </Button>
          ) : (
            <span className="text-[0.6875rem] text-muted-foreground">{t("github.noSession")}</span>
          )}
        </div>
        {failure && <p className="text-xs text-destructive select-text">{failure}</p>}
        {pull && (
          <div className="flex gap-1 text-xs">
            {(["talk", "files"] as const).map((p) => (
              <button
                key={p}
                type="button"
                aria-pressed={part === p}
                onClick={() => setPart(p)}
                className={cn(
                  "rounded-md px-2 py-0.5",
                  part === p ? "bg-primary/12 text-foreground" : "text-muted-foreground hover:bg-accent hover:text-foreground",
                )}
              >
                {p === "talk" ? t("github.talk") : t("github.files", { n: pull.changedFiles })}
              </button>
            ))}
          </div>
        )}
      </header>
      {pull && part === "files" ? <Files project={project} repo={repo} item={pull} epoch={epoch} /> : <Talk item={data} />}
    </>
  );
}
