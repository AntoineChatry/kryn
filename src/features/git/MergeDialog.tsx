import { useMemo, useState } from "react";
import {
  AlertDialog,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { errorMessage, ipc, type GitChangedFile, type MergePreview } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useProjects } from "@/stores/projects";
import { FileChanges, FileName, Hint, LineCount, useRequest } from "./files";

function Names({ text, files }: { text: string; files: string[] }) {
  return (
    <div className="text-warn">
      {text}
      <div className="max-h-32 overflow-auto">
        {files.map((f) => (
          <div key={f} className="font-mono break-all select-text">{visibleText(f)}</div>
        ))}
      </div>
    </div>
  );
}

/** Shows what merging the work of these sessions would do, then does it if the user agrees. */
export function MergeDialog({ project, sessions, title, onClose, onDone, onTaken }: {
  project: number;
  sessions: number[];
  /** First text of the commit message. */
  title: string;
  onClose(): void;
  onDone(text: string): void;
  /** The user took this work without Kryn. All of it or a part. */
  onTaken?: () => void;
}) {
  const [epoch, setEpoch] = useState(0);
  const { data, error } = useRequest<MergePreview>(() => ipc.gitMergePreview(project, sessions), [epoch]);
  const [message, setMessage] = useState(title);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [path, setPath] = useState<string | null>(null);
  const place = useMemo(() => ({ project, session: null }), [project]);
  const possible = data !== null && !data.done && data.conflicts.length === 0 && data.inTheWay.length === 0;
  const secrets = data?.files.filter((f) => f.sensitive && f.kind !== "deleted") ?? [];
  const file: GitChangedFile | undefined = data?.files.find((f) => f.path === path);

  const merge = async () => {
    if (!data) return;
    setBusy(true);
    setFailure(null);
    try {
      const { head } = await ipc.gitMerge(project, sessions, data, message);
      onDone(t("merge.merged", { head, branch: data.branch }));
      onClose();
    } catch (e) {
      setFailure(errorMessage(e));
      // What was shown may have changed.
      setEpoch((n) => n + 1);
      setBusy(false);
    }
    void useProjects.getState().refreshGit(project);
  };

  return (
    <AlertDialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-3xl">
        <AlertDialogHeader>
          <AlertDialogTitle>{data ? t("merge.title", { branch: data.branch }) : t(error ? "merge.impossible" : "merge.loading")}</AlertDialogTitle>
          <AlertDialogDescription>{t("merge.text")}</AlertDialogDescription>
        </AlertDialogHeader>
        <div className="flex max-h-[60vh] min-w-0 flex-col gap-2 overflow-auto text-xs">
          {failure && <pre className="max-h-40 shrink-0 overflow-auto font-mono whitespace-pre-wrap text-destructive select-text">{failure}</pre>}
          {error && <p className="break-words text-destructive select-text">{error}</p>}
          {data?.done && <p>{t("merge.already", { branch: data.branch })}</p>}
          {data && data.conflicts.length > 0 && (
            <>
              <Names text={t("merge.conflicts", { branch: data.branch })} files={data.conflicts} />
              <p>{t("merge.byHand")}</p>
              <code className="rounded-md bg-accent/40 p-2 break-all select-text">git merge {data.work}</code>
            </>
          )}
          {data && data.inTheWay.length > 0 && <Names text={t("merge.inTheWay")} files={data.inTheWay} />}
          {secrets.length > 0 && <Names text={t("git.confirmSensitive")} files={secrets.map((f) => f.path)} />}
          {data && data.files.length > 0 && (
            <div className="max-h-48 shrink-0 overflow-auto rounded-md border border-border py-1">
              {data.files.map((f) => (
                <button
                  key={f.path}
                  type="button"
                  aria-pressed={f === file}
                  onClick={() => setPath(f === file ? null : f.path)}
                  className={cn("flex w-full items-center gap-2 px-2 py-0.5 text-left hover:bg-accent/60", f === file && "bg-primary/10")}
                >
                  <FileName file={f} />
                  <span className="ml-auto" />
                  <LineCount file={f} />
                </button>
              ))}
              {data.total > data.files.length && <Hint>{t("git.shownOnly", { shown: data.files.length, total: data.total })}</Hint>}
            </div>
          )}
          {data && file && (
            <div className="flex h-72 shrink-0 flex-col rounded-md border border-border">
              <FileChanges place={place} file={file} commit={data.result} from={data.head} epoch={epoch} />
            </div>
          )}
          {possible && (
            <textarea
              value={message}
              rows={2}
              disabled={busy}
              onChange={(e) => setMessage(e.target.value)}
              placeholder={t("git.message")}
              aria-label={t("git.message")}
              className="shrink-0 resize-none rounded-md border border-input bg-input/20 px-2 py-1.5 text-[0.8125rem] outline-none select-text focus:border-ring"
            />
          )}
        </div>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={busy}>{t(possible ? "common.cancel" : "common.close")}</AlertDialogCancel>
          {onTaken && (data || error) && (
            <Button variant="outline" disabled={busy} title={t("duels.takenHint")} onClick={() => { onTaken(); onClose(); }}>
              {t("duels.taken")}
            </Button>
          )}
          {possible && (
            <Button disabled={busy || !message.trim()} onClick={() => void merge()}>
              {t(busy ? "merge.merging" : "merge.confirm")}
            </Button>
          )}
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
