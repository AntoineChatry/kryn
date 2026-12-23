import { useRef, useState, type FormEvent } from "react";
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
import { Input } from "@/components/ui/input";
import { t } from "@/i18n";
import { errorMessage, ipc, type GitPlace } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { fileKey, isWithin, useDrafts } from "@/stores/drafts";

export type Kind = "file" | "folder" | "link";
/** What the user wants to do. `path` of a creation: what the field starts with. */
export type Asked = { what: "file" | "folder"; path: string } | { what: "rename" | "delete"; path: string; kind: Kind };

interface Props<A> {
  place: GitPlace;
  asked: A;
  /** `from`: `null` for a creation. `to`: `null` once deleted. */
  onDone(from: string | null, to: string | null): void;
  onClose(): void;
  /** Gives the keyboard back to the tree. */
  onFocus(): void;
}

const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);

export function FileDialog({ asked, ...props }: Props<Asked>) {
  return asked.what === "delete" ? <DeleteDialog asked={asked} {...props} /> : <PathDialog asked={asked} {...props} />;
}

/** The whole path: the same field creates, renames and moves. */
function PathDialog({ place, asked, onDone, onClose, onFocus }: Props<Exclude<Asked, { what: "delete" }>>) {
  const [path, setPath] = useState(asked.path);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);
  const rename = asked.what === "rename";
  const wanted = path.trim();
  const ready = !busy && !/(^|[\\/])$/.test(wanted) && !(rename && wanted === asked.path);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!ready) return;
    setBusy(true);
    setError(null);
    try {
      if (asked.what === "rename") onDone(asked.path, await ipc.filesRename(place, asked.path, wanted));
      else onDone(null, await ipc.filesCreate(place, wanted, asked.what === "folder"));
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  /** The part of the path which usually changes: the name, without its extension. */
  const select = (e: Event) => {
    e.preventDefault();
    const start = path.lastIndexOf("/") + 1;
    const dot = asked.what === "rename" && asked.kind === "file" ? path.lastIndexOf(".") : -1;
    field.current?.focus();
    field.current?.setSelectionRange(start, dot > start ? dot : path.length);
  };
  return (
    <AlertDialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-lg" onOpenAutoFocus={select} onCloseAutoFocus={(e) => (e.preventDefault(), onFocus())}>
        <form onSubmit={(e) => void submit(e)} className="contents">
          <AlertDialogHeader>
            <AlertDialogTitle>{rename ? t("files.renameTitle", { name: visibleText(nameOf(asked.path)) }) : t(asked.what === "folder" ? "files.newFolder" : "files.newFile")}</AlertDialogTitle>
            <AlertDialogDescription>{t("files.pathHint")}</AlertDialogDescription>
          </AlertDialogHeader>
          <div className="flex min-w-0 flex-col gap-2">
            <Input ref={field} value={path} onChange={(e) => setPath(e.target.value)} aria-label={t("files.path")} spellCheck={false} autoComplete="off" className="font-mono text-xs md:text-xs" />
            {error && <p role="alert" className="text-xs break-words text-destructive select-text">{error}</p>}
          </div>
          <AlertDialogFooter>
            <AlertDialogCancel disabled={busy}>{t("common.cancel")}</AlertDialogCancel>
            <Button type="submit" disabled={!ready}>
              {t(rename ? "files.rename" : "common.create")}
            </Button>
          </AlertDialogFooter>
        </form>
      </AlertDialogContent>
    </AlertDialog>
  );
}

function DeleteDialog({ place, asked, onDone, onClose, onFocus }: Props<Extract<Asked, { kind: Kind }>>) {
  const { path, kind } = asked;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const unsaved = useDrafts((s) => [...s.unsaved].filter((f) => isWithin(f, fileKey(place, path))).length);
  const remove = async () => {
    setBusy(true);
    setError(null);
    try {
      // False: Windows asked whether to lose it for good, and the answer was no.
      if (await ipc.filesDelete(place, path)) onDone(path, null);
      onClose();
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  return (
    <AlertDialog open onOpenChange={(o) => !o && !busy && onClose()}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-lg" onCloseAutoFocus={(e) => (e.preventDefault(), onFocus())}>
        <AlertDialogHeader>
          <AlertDialogTitle>{t("files.deleteTitle", { name: visibleText(nameOf(path)) })}</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex min-w-0 flex-col gap-2">
              <p className="font-mono text-xs break-all text-foreground">{visibleText(path)}</p>
              <p>{t(`files.deleteText.${kind}`)}</p>
              {unsaved > 0 && <p className="text-warn">{t("files.deleteUnsaved", { count: unsaved })}</p>}
              {error && <p role="alert" className="text-destructive select-text">{error}</p>}
            </div>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={busy}>{t("common.cancel")}</AlertDialogCancel>
          <Button variant="destructive" disabled={busy} onClick={() => void remove()}>
            {t("common.delete")}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
