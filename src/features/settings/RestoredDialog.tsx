import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { formatDateTime, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { useUi } from "@/stores/ui";

/** What became of the backup asked for before the restart, or of the one an update makes. */
export function RestoredDialog() {
  const status = useUi((s) => s.status);
  const done = status?.restored;
  const error = status?.restoreError;
  if (!status || (!done && !error && !status.unsaved)) return null;
  // One at a time: closing the first shows the other.
  const close = () =>
    useUi.getState().setStatus({ ...status, restored: null, restoreError: null, unsaved: done || error ? status.unsaved : null });
  return (
    <AlertDialog open onOpenChange={(open) => !open && close()}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{t(done ? "backup.done" : error ? "backup.failed" : "backup.unsaved")}</AlertDialogTitle>
          <AlertDialogDescription asChild>
            <div className="flex flex-col gap-2 select-text">
              {done ? (
                <>
                  <p>{t("backup.doneText", { date: formatDateTime(done.createdAt) })}</p>
                  <p>{t(done.readable ? "backup.before" : "backup.beforeFiles")}</p>
                  <code className="font-mono text-xs break-all">{done.before}</code>
                </>
              ) : error ? (
                <>
                  <p>{translateMessage(error)}</p>
                  {!status.storageError && <p>{t("backup.unchanged")}</p>}
                </>
              ) : (
                <>
                  <p>{t("backup.unsavedText")}</p>
                  <p>{translateMessage(status.unsaved ?? "")}</p>
                  <p>{t("backup.unsavedDo")}</p>
                </>
              )}
            </div>
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogAction>{t("common.close")}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
