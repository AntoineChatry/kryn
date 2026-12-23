import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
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
import { errorMessage, ipc } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { useDrafts } from "@/stores/drafts";

/** Asked when the window closes while files of the Files screen are not saved. */
export function UnsavedDialog() {
  const { byFile, unsaved, save } = useDrafts();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const off = listen("kryn://unsaved", () => {
      setError(null);
      setOpen(true);
    });
    void ipc.filesUnsaved(useDrafts.getState().unsaved.size > 0).catch(() => {});
    return () => {
      void off.then((f) => f());
      // The interface failed: nobody would answer, and the window could not be closed any more.
      void ipc.filesUnsaved(false).catch(() => {});
    };
  }, []);
  const close = async (first: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await first();
      await ipc.filesQuit();
    } catch (e) {
      setError(errorMessage(e));
    }
    setBusy(false);
  };
  const saveAll = async () => {
    for (const file of unsaved) await save(file, byFile[file].version);
  };
  return (
    <AlertDialog open={open} onOpenChange={(o) => !busy && setOpen(o)}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-lg">
        <AlertDialogHeader>
          <AlertDialogTitle>{t("files.closeTitle", { count: unsaved.size })}</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex min-w-0 flex-col gap-2">
              <p>{t("files.closeText")}</p>
              <ul className="max-h-40 overflow-y-auto font-mono text-xs break-all text-foreground">
                {[...unsaved].map((file) => (
                  <li key={file}>{visibleText(byFile[file].path)}</li>
                ))}
              </ul>
              {error && <p className="text-destructive select-text">{error}</p>}
            </div>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={busy}>{t("common.cancel")}</AlertDialogCancel>
          <Button variant="destructive" disabled={busy} onClick={() => void close(async () => {})}>
            {t("files.closeAnyway")}
          </Button>
          <Button disabled={busy} onClick={() => void close(saveAll)}>
            {t("files.saveAndClose")}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
