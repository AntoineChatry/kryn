import { ShieldAlert } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { FileDiffView } from "@/features/sessions/DiffView";
import type { Notes } from "./notes";
import { t } from "@/i18n";
import {
  errorMessage,
  ipc,
  type GitChange,
  type GitChangedFile,
  type GitDiff,
  type GitPartial,
  type GitPlace,
} from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";

const KIND: Record<GitChange["kind"], { letter: string; className: string }> = {
  added: { letter: "A", className: "text-ok" },
  untracked: { letter: "N", className: "text-ok" },
  modified: { letter: "M", className: "text-warn" },
  renamed: { letter: "R", className: "text-primary" },
  deleted: { letter: "D", className: "text-destructive" },
  conflicted: { letter: "!", className: "text-destructive" },
};

export const Hint = ({ children }: { children: ReactNode }) => <p className="px-3 py-3 text-muted-foreground">{children}</p>;

/** Runs a request again when one of its inputs changes; late answers are dropped. */
export function useRequest<T>(request: (() => Promise<T>) | null, deps: unknown[]) {
  const [state, setState] = useState<{ data: T | null; error: string | null }>({ data: null, error: null });
  useEffect(() => {
    let stale = false;
    if (!request) {
      setState({ data: null, error: null });
      return;
    }
    request().then(
      (data) => !stale && setState({ data, error: null }),
      (e) => !stale && setState({ data: null, error: errorMessage(e) }),
    );
    return () => {
      stale = true;
    };
  }, deps);
  return state;
}

export function FileName({ file }: { file: GitChange }) {
  const { letter, className } = KIND[file.kind];
  return (
    <>
      <span className={cn("w-4 shrink-0 text-center font-mono text-xs font-medium", className)} title={t(`git.kind.${file.kind}`)}>
        {letter}
      </span>
      {/* The end of a path says more than its beginning. */}
      <span className="min-w-0 truncate font-mono text-xs" title={file.oldPath ? `${file.oldPath} → ${file.path}` : file.path}>
        {visibleText(file.path)}
      </span>
      {file.sensitive && (
        <span className="shrink-0" title={t("git.sensitive")}>
          <ShieldAlert className="size-3.5 text-warn" />
        </span>
      )}
    </>
  );
}

export function LineCount({ file }: { file: Pick<GitChangedFile, "added" | "removed"> }) {
  if (file.added === null || file.removed === null) return null;
  return (
    <span className="shrink-0 font-mono text-[0.6875rem]">
      <span className="text-ok">+{file.added}</span> <span className="text-destructive">-{file.removed}</span>
    </span>
  );
}

/** Blocks of a modified file left out of the commit; `all`: those shown. */
export interface Blocks {
  all: string[];
  out: string[];
}

/** The blocks kept of each file, when some are left out: an empty list leaves the file out. */
export function partsOf(
  paths: string[],
  blocks: Readonly<Record<string, Blocks>>,
): { whole: string[]; partial: GitPartial[] } {
  const whole: string[] = [];
  const partial: GitPartial[] = [];
  for (const path of paths) {
    const b = blocks[path];
    if (!b || b.out.length === 0) whole.push(path);
    else {
      const hunks = b.all.filter((id) => !b.out.includes(id));
      if (hunks.length > 0) partial.push({ path, hunks });
    }
  }
  return { whole, partial };
}

/** Its blocks can be committed one by one. */
function canSplit(file: GitChange, data: GitDiff): boolean {
  return file.kind === "modified" && !file.oldPath && !data.binary && !data.mode && data.hunks.length > 1;
}

/** What the lines of a file do not say. */
export function changeNotes(file: GitChange, data: GitDiff): string[] {
  return [
    data.deleted && t("git.deletedFile"),
    file.oldPath && t("git.renamedFrom", { path: visibleText(file.oldPath) }),
    data.mode && t("git.mode", { mode: data.mode }),
    data.binary && t("git.binary"),
    !data.binary && data.diff.lines.length === 0 && !data.diff.created && !data.deleted && t("git.noLine"),
  ].filter((n) => typeof n === "string");
}

/** An empty file created or deleted is shown as such. */
export const hasLines = (data: GitDiff) =>
  data.diff.lines.length > 0 || (!data.binary && (data.diff.created || data.deleted));

/** Changes of one file: since the last commit, in a given one, or between two.
 *  `blocks`: the file is chosen for a commit, which may leave some of its blocks out. */
export function FileChanges({ place, file, commit, from = null, epoch, blocks, comments }: {
  place: GitPlace;
  file: GitChange;
  commit: string | null;
  from?: string | null;
  epoch: number;
  blocks?: { kept?: Blocks; onChange(b: Blocks): void };
  /** Its lines can be commented. */
  comments?: Notes;
}) {
  const { data, error } = useRequest<GitDiff>(
    () => ipc.gitDiff(place, file, commit, from),
    [place, file.path, file.oldPath, file.kind, commit, from, epoch],
  );
  const kept = blocks?.kept;
  const onChange = blocks?.onChange;
  // The blocks kept follow the file as it is now: those gone are forgotten.
  useEffect(() => {
    if (!data || !kept || !onChange) return;
    const all = canSplit(file, data) ? data.hunks.map((h) => h.id) : [];
    const out = kept.out.filter((id) => all.includes(id));
    if (all.join() !== kept.all.join() || out.length !== kept.out.length) onChange({ all, out });
  }, [data, kept, onChange, file]);
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>{t("diff.loading")}</Hint>;
  const notes = changeNotes(file, data);
  const all = data.hunks.map((h) => h.id);
  const split = blocks && canSplit(file, data);
  const out = kept?.out ?? [];
  const shown = split
    ? data.hunks.map((h) => ({
        start: h.start,
        end: h.end,
        chosen: !out.includes(h.id),
        onToggle: () =>
          blocks.onChange({ all, out: out.includes(h.id) ? out.filter((x) => x !== h.id) : [...out, h.id] }),
      }))
    : undefined;
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 p-3">
      {notes.length > 0 && <p className="text-xs text-muted-foreground">{notes.join(" · ")}</p>}
      {split && <p className="text-xs text-muted-foreground">{t("git.blocksHint")}</p>}
      {hasLines(data) && (
        // A new file starts again at its first line.
        <FileDiffView
          key={`${file.path} ${commit}`}
          diff={data.diff}
          className="min-h-0 flex-1"
          blocks={shown}
          comments={comments && { has: (l) => comments.has(file.path, l), onPick: (l) => comments.pick(file.path, l) }}
        />
      )}
    </div>
  );
}
