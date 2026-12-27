import { Check, CircleDashed, Plus, X } from "lucide-react";
import { useEffect } from "react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { relativeTime } from "@/lib/format";
import { ipc, type GithubCheckState, type GithubIssue, type GithubListed, type GithubPull } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { Hint, useRequest } from "./files";

export type GithubKind = "pull" | "issue";

/** What the list shows, and what is open next to it. */
export interface GithubView {
  /** "owner/name", `null`: the first remote of the project. */
  repo: string | null;
  kind: GithubKind;
  open: { kind: GithubKind; number: number } | "new" | null;
}

export const FIRST_VIEW: GithubView = { repo: null, kind: "pull", open: null };

const CHECK: Record<GithubCheckState, { icon: typeof Check; className: string }> = {
  passed: { icon: Check, className: "text-ok" },
  pending: { icon: CircleDashed, className: "text-warn" },
  failed: { icon: X, className: "text-destructive" },
};

export function CheckIcon({ state }: { state: GithubCheckState }) {
  const { icon: Icon, className } = CHECK[state];
  const text = t(`github.checks.${state}`);
  return (
    <span className={cn("shrink-0", className)} title={text} role="img" aria-label={text}>
      <Icon className="size-3.5" />
    </span>
  );
}

export const Tag = ({ children, className }: { children: string; className?: string }) => (
  <span className={cn("max-w-32 shrink-0 truncate rounded border border-border px-1", className)} title={children}>
    {children}
  </span>
);

function Row({ item, selected, onOpen }: { item: GithubPull | GithubIssue; selected: boolean; onOpen(): void }) {
  const title = visibleText(item.title);
  return (
    <button
      type="button"
      aria-pressed={selected}
      onClick={onOpen}
      className={cn("flex w-full flex-col gap-0.5 border-b border-border px-3 py-1.5 text-left hover:bg-accent/60", selected && "bg-primary/10")}
    >
      <span className="flex w-full items-center gap-1.5 text-[0.8125rem]">
        <span className="shrink-0 font-mono text-xs text-muted-foreground">#{item.number}</span>
        <span className="min-w-0 flex-1 truncate" title={title}>{title}</span>
        {"checks" in item && item.checks && <CheckIcon state={item.checks} />}
      </span>
      <span className="flex w-full items-center gap-2 text-[0.6875rem] text-muted-foreground">
        <span className="min-w-0 truncate">
          {t("git.author", { author: visibleText(item.author), date: relativeTime(item.updatedAt) })}
        </span>
        {"head" in item ? (
          <>
            {item.draft && <Tag>{t("github.draft")}</Tag>}
            <span className="ml-auto max-w-40 min-w-0 truncate font-mono" title={`${item.head} → ${item.base}`}>
              {visibleText(item.head)}
            </span>
          </>
        ) : (
          item.labels.slice(0, 3).map((l) => <Tag key={l}>{visibleText(l)}</Tag>)
        )}
      </span>
    </button>
  );
}

function List({ project, repo, kind, epoch, view, onView }: {
  project: number;
  repo: string;
  kind: GithubKind;
  epoch: number;
  view: GithubView;
  onView(v: GithubView): void;
}) {
  const { data, error } = useRequest<GithubListed<GithubPull | GithubIssue>>(
    () => (kind === "pull" ? ipc.githubPulls(project, repo) : ipc.githubIssues(project, repo)),
    [project, repo, kind, epoch],
  );
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>{t("github.asking")}</Hint>;
  if (data.items.length === 0) return <Hint>{t(kind === "pull" ? "github.noPull" : "github.noIssue")}</Hint>;
  const { open } = view;
  return (
    <div className="min-h-0 flex-1 overflow-auto">
      {data.items.map((item) => (
        <Row
          key={item.number}
          item={item}
          selected={open !== null && open !== "new" && open.kind === kind && open.number === item.number}
          onOpen={() => onView({ ...view, open: { kind, number: item.number } })}
        />
      ))}
      {data.more && <Hint>{t("github.more", { n: data.items.length })}</Hint>}
    </div>
  );
}

/** Pull requests and issues of the project. GitHub is only asked once this is shown. */
export function GithubLists({ project, epoch, view, onView }: {
  project: number;
  epoch: number;
  view: GithubView;
  onView(v: GithubView): void;
}) {
  const { data: repos, error } = useRequest<string[]>(() => ipc.githubRepositories(project), [project, epoch]);
  const known = repos !== null && view.repo !== null && repos.includes(view.repo);
  useEffect(() => {
    if (repos && !known) onView({ ...view, repo: repos[0], open: null });
  }, [repos, known, view, onView]);
  if (error) return <Hint>{error}</Hint>;
  if (!repos || !known || !view.repo) return <Hint>…</Hint>;
  return (
    <>
      <div className="flex shrink-0 flex-col gap-1.5 border-b border-border px-3 py-1.5 text-xs">
        {repos.length > 1 ? (
          <select
            value={view.repo}
            aria-label={t("github.repository")}
            onChange={(e) => onView({ ...view, repo: e.target.value, open: null })}
            className="h-7 min-w-0 truncate rounded-md border border-input bg-popover px-2 text-foreground outline-none focus-visible:border-ring"
          >
            {repos.map((r) => (
              <option key={r} value={r}>{r}</option>
            ))}
          </select>
        ) : (
          <span className="truncate font-mono text-muted-foreground" title={view.repo}>{view.repo}</span>
        )}
        <div className="flex items-center gap-1">
          {(["pull", "issue"] as const).map((k) => (
            <button
              key={k}
              type="button"
              aria-pressed={view.kind === k}
              onClick={() => onView({ ...view, kind: k })}
              className={cn(
                "rounded-md px-2 py-0.5",
                view.kind === k ? "bg-primary/12 text-foreground" : "text-muted-foreground hover:bg-accent hover:text-foreground",
              )}
            >
              {t(`github.kinds.${k}`)}
            </button>
          ))}
          {view.kind === "pull" && (
            <Button size="xs" variant="outline" className="ml-auto" onClick={() => onView({ ...view, open: "new" })} title={t("github.newHint")}>
              <Plus /> {t("github.new")}
            </Button>
          )}
        </div>
      </div>
      <List key={`${view.repo} ${view.kind}`} project={project} repo={view.repo} kind={view.kind} epoch={epoch} view={view} onView={onView} />
    </>
  );
}
