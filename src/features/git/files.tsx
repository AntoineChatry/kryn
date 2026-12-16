import { ShieldAlert } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { FileDiffView } from "@/features/sessions/DiffView";
import { t } from "@/i18n";
import { errorMessage, ipc, type GitChange, type GitChangedFile, type GitDiff, type GitPlace } from "@/lib/ipc";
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

export function LineCount({ file }: { file: GitChangedFile }) {
  if (file.added === null || file.removed === null) return null;
  return (
    <span className="shrink-0 font-mono text-[11px]">
      <span className="text-ok">+{file.added}</span> <span className="text-destructive">-{file.removed}</span>
    </span>
  );
}

/** Changes of one file: since the last commit, in a given one, or between two. */
export function FileChanges({ place, file, commit, from = null, epoch }: {
  place: GitPlace;
  file: GitChange;
  commit: string | null;
  from?: string | null;
  epoch: number;
}) {
  const { data, error } = useRequest<GitDiff>(
    () => ipc.gitDiff(place, file, commit, from),
    [place, file.path, file.oldPath, file.kind, commit, from, epoch],
  );
  if (error) return <Hint>{error}</Hint>;
  if (!data) return <Hint>{t("diff.loading")}</Hint>;
  const notes = [
    data.deleted && t("git.deletedFile"),
    file.oldPath && t("git.renamedFrom", { path: visibleText(file.oldPath) }),
    data.mode && t("git.mode", { mode: data.mode }),
    data.binary && t("git.binary"),
    !data.binary && data.diff.lines.length === 0 && !data.diff.created && !data.deleted && t("git.noLine"),
  ].filter(Boolean);
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-2 p-3">
      {notes.length > 0 && <p className="text-xs text-muted-foreground">{notes.join(" · ")}</p>}
      {(data.diff.lines.length > 0 || (!data.binary && (data.diff.created || data.deleted))) && (
        // A new file starts again at its first line.
        <FileDiffView key={`${file.path} ${commit}`} diff={data.diff} className="min-h-0 flex-1" />
      )}
    </div>
  );
}
