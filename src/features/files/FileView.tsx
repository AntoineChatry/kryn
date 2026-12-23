import { Pencil } from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import { Hint } from "@/features/git/files";
import { t } from "@/i18n";
import { formatBytes } from "@/lib/format";
import { errorMessage, ipc, type GitPlace, type ProjectFile } from "@/lib/ipc";
import { languageOf } from "@/lib/language";
import { visibleLines, visibleText } from "@/lib/tool-calls";
import { fileKey, useDrafts } from "@/stores/drafts";
import { CodeView } from "./CodeView";

const Editor = lazy(() => import("./Editor"));

/** A file as the disk has it, or its text being edited. */
export function FileView({ place, path, epoch }: { place: GitPlace; path: string; epoch: number }) {
  const file = fileKey(place, path);
  const { start, drop } = useDrafts.getState();
  const id = useDrafts((s) => s.byFile[file]?.id);
  const version = useDrafts((s) => s.byFile[file]?.version);
  const unsaved = useDrafts((s) => s.unsaved.has(file));
  const editing = id !== undefined;
  const [reveal, setReveal] = useState(editing);
  /** `of`: the version edited when it was asked for. */
  const [{ data, error, of }, setDisk] = useState<{ data: ProjectFile | null; error: string | null; of?: string }>({ data: null, error: null });
  /** Why the text could not be saved, or edited. */
  const [failed, setFailed] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [saving, setSaving] = useState(false);
  /** First line in sight, from 0: the same when the editor opens and closes. */
  const top = useRef(0);

  const turn = useRef(0);
  const read = useCallback(async () => {
    const mine = ++turn.current;
    const disk = await ipc.filesRead(place, path, reveal).then(
      (data) => ({ data, error: null }),
      (e) => ({ data: null, error: errorMessage(e) }),
    );
    if (mine === turn.current) setDisk({ ...disk, of: version });
  }, [place, path, reveal, version]);
  useEffect(() => {
    void read();
    return () => void turn.current++;
  }, [read, epoch]);

  const onDisk = data?.kind === "text" ? data.version : null;
  const text = useMemo(() => (data?.kind === "text" ? visibleLines(data.text) : ""), [data]);
  /** The disk has something else than what was read or saved last. Not known right after a save. */
  const changed = editing && of === version && (error !== null || onDisk !== version);

  const edit = useCallback(async () => {
    if (data?.kind !== "text" || data.version === null) return;
    try {
      const { stateOf } = await import("./Editor");
      const state = await stateOf(path, data.text, top.current);
      if (!useDrafts.getState().unsaved.has(file)) start(place, path, state, data.version);
      setFailed(null);
    } catch (e) {
      setFailed(errorMessage(e));
    }
  }, [data, file, path, place, start]);
  // Nothing was typed: the text follows the disk.
  useEffect(() => {
    if (!changed || unsaved) return;
    if (onDisk === null) drop(file);
    else void edit();
  }, [changed, unsaved, onDisk, drop, file, edit]);

  const save = async (over: string | null) => {
    if (saving) return;
    setSaving(true);
    try {
      await useDrafts.getState().save(file, over);
      setFailed(null);
    } catch (e) {
      setFailed(errorMessage(e));
      void read();
    }
    setSaving(false);
  };
  const stop = () => {
    drop(file);
    setFailed(null);
  };
  useEffect(() => {
    if (version === undefined) return;
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || e.altKey || e.shiftKey || e.key.toLowerCase() !== "s") return;
      e.preventDefault();
      if (unsaved) void save(version);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const name = path.slice(path.lastIndexOf("/") + 1);
  const problem = failed ?? (changed && unsaved ? (error ?? t("files.changed")) : null);
  return (
    <>
      <div className="flex h-11 shrink-0 items-center gap-3 border-b border-border px-3 text-xs">
        <p className="min-w-0 flex-1 truncate font-mono select-text" title={path}>
          <span className="text-muted-foreground">{visibleText(path.slice(0, -name.length))}</span>
          <span className="font-medium">{visibleText(name)}</span>
        </p>
        {version !== undefined ? (
          <>
            <span role="status" className={unsaved ? "shrink-0 text-warn" : "shrink-0 text-muted-foreground"}>
              {t(unsaved ? "files.unsaved" : "files.saved")}
            </span>
            <Button size="sm" disabled={!unsaved} title="Ctrl+S" onClick={() => void save(version)}>
              {t("files.save")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => (unsaved ? setAsking(true) : stop())}>
              {t(unsaved ? "files.discard" : "files.done")}
            </Button>
          </>
        ) : (
          <>
            {data?.kind === "text" && !data.cut && <span className="shrink-0 text-muted-foreground">{t("files.lines", { count: text.split("\n").length })}</span>}
            {data && data.kind !== "secret" && <span className="shrink-0 text-muted-foreground">{formatBytes(data.size)}</span>}
            {data?.kind === "text" && (
              <span title={onDisk === null ? t("files.cannotEdit") : undefined}>
                <Button size="sm" variant="outline" disabled={onDisk === null} onClick={() => void edit()}>
                  <Pencil />
                  {t("files.edit")}
                </Button>
              </span>
            )}
          </>
        )}
      </div>
      {problem && (
        <div role="alert" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-border px-3 py-1.5 text-xs text-warn">
          <p className="min-w-0 flex-1 select-text">{problem}</p>
          {changed && unsaved && (
            <>
              {(error !== null || onDisk !== null) && (
                <Button size="sm" variant="outline" onClick={() => void save(onDisk)}>
                  {t("files.keepMine")}
                </Button>
              )}
              <Button size="sm" variant="outline" onClick={stop}>
                {t("files.dropMine")}
              </Button>
            </>
          )}
        </div>
      )}
      {editing ? (
        <Suspense>
          <Editor key={id} file={file} top={top} />
        </Suspense>
      ) : error ? (
        <Hint>{error}</Hint>
      ) : data?.kind === "binary" ? (
        <Hint>{t("files.binary")}</Hint>
      ) : data?.kind === "secret" ? (
        <div className="flex flex-col items-start gap-2 p-3 text-xs text-muted-foreground">
          <p>{t("files.secretText")}</p>
          <Button size="sm" variant="outline" onClick={() => setReveal(true)}>
            {t("files.reveal")}
          </Button>
        </div>
      ) : (
        data && (
          <>
            {data.cut && <p className="border-b border-border px-3 py-1.5 text-xs text-warn">{t("files.textCut")}</p>}
            {!data.utf8 && <p className="border-b border-border px-3 py-1.5 text-xs text-warn">{t("files.notUtf8")}</p>}
            <CodeView text={text} language={languageOf(path)} top={top} />
          </>
        )
      )}
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("files.discardTitle", { name: visibleText(name) })}</AlertDialogTitle>
            <AlertDialogDescription>{t("files.discardText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <Button
              variant="destructive"
              onClick={() => {
                setAsking(false);
                stop();
              }}
            >
              {t("files.discardConfirm")}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
