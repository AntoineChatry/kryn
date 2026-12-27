import { Database } from "lucide-react";
import { useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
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
import { Switch } from "@/components/ui/switch";
import { formatDateTime, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { formatBytes } from "@/lib/format";
import { errorMessage, ipc, type AutoBackup, type BackupInfo } from "@/lib/ipc";
import { useUi } from "@/stores/ui";

/** Folder of the data, and their backup in a file. */
export function DataSection() {
  const status = useUi((s) => s.status);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [found, setFound] = useState<BackupInfo | null>(null);
  const daily = useUi((s) => s.autoBackup);
  const [changing, setChanging] = useState(false);
  const [dailyError, setDailyError] = useState<string | null>(null);

  const change = async (action: () => Promise<AutoBackup | null>) => {
    setChanging(true);
    setDailyError(null);
    try {
      const state = await action();
      if (state) useUi.getState().setAutoBackup(state);
    } catch (e) {
      setDailyError(errorMessage(e));
    }
    setChanging(false);
  };

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setSaved(null);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
      setFound(null);
    }
    setBusy(false);
  };

  const save = () =>
    run(async () => {
      const s = await ipc.backupSave();
      if (s) setSaved(t("backup.saved", { path: s.path, size: formatBytes(s.size) }));
    });

  const row = "flex items-start gap-4";
  const label = "w-[12.5rem] shrink-0 text-muted-foreground";

  return (
    <SectionCard icon={Database} title={t("settings.data")}>
      <div className="flex flex-col gap-3 px-3 py-3">
        <div className={row}>
          <span className={label}>{t("settings.dataFolder")}</span>
          <code className="min-w-0 flex-1 font-mono text-xs break-all select-text">{status?.dataDir}</code>
        </div>
        <div className={row}>
          <span className={label}>{t("backup.title")}</span>
          <div className="flex min-w-0 flex-1 flex-col items-start gap-1.5">
            <div className="flex gap-2">
              {!status?.storageError && (
                <Button size="sm" variant="outline" disabled={busy} onClick={() => void save()}>
                  {t("backup.save")}
                </Button>
              )}
              <Button size="sm" variant="outline" disabled={busy} onClick={() => void run(async () => setFound(await ipc.backupOpen()))}>
                {t("backup.restore")}
              </Button>
            </div>
            <p className="text-xs text-muted-foreground">{t("backup.hint")}</p>
            <p className="text-xs text-muted-foreground">{t("backup.auto")}</p>
            {saved && <p role="status" className="text-xs break-all select-text">{saved}</p>}
            {error && <p className="text-xs text-destructive select-text">{error}</p>}
          </div>
        </div>
        {daily && (
          <div className={row}>
            <span className={label}>{t("backup.daily")}</span>
            <div className="flex min-w-0 flex-1 flex-col items-start gap-1.5">
              <Switch checked={daily.on} disabled={changing} label={t("backup.daily")} onChange={(on) => void change(() => ipc.backupAutoTurn(on))} />
              <p className="text-xs text-muted-foreground">{t("backup.dailyHint")}</p>
              {daily.on && (
                <>
                  <code className="font-mono text-xs break-all select-text">{daily.folder}</code>
                  <div className="flex gap-2">
                    <Button size="sm" variant="outline" disabled={changing} onClick={() => void change(ipc.backupAutoPick)}>
                      {t("backup.dailyFolder")}
                    </Button>
                    {daily.chosen && (
                      <Button size="sm" variant="outline" disabled={changing} onClick={() => void change(ipc.backupAutoUsualFolder)}>
                        {t("backup.dailyUsual")}
                      </Button>
                    )}
                  </div>
                  <p className="text-xs text-muted-foreground">{t("backup.dailyWhere")}</p>
                </>
              )}
              {daily.last && (
                <p role="status" title={daily.last.path} className="text-xs">
                  {t("backup.dailyLast", { date: formatDateTime(daily.last.at) })}
                </p>
              )}
              {(dailyError ?? daily.error) && (
                <p className="text-xs break-all text-destructive select-text">{dailyError ?? translateMessage(daily.error ?? "")}</p>
              )}
            </div>
          </div>
        )}
      </div>

      <AlertDialog open={found !== null} onOpenChange={(open) => !open && !busy && setFound(null)}>
        {found && (
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{t("backup.ask", { date: formatDateTime(found.createdAt) })}</AlertDialogTitle>
              <AlertDialogDescription asChild>
                <div className="flex flex-col gap-2">
                  <p>{t("backup.content", { projects: found.projects, sessions: found.sessions, version: found.version })}</p>
                  <p>{t(status?.storageError ? "backup.replacesBroken" : "backup.replaces")}</p>
                  <p>{t("backup.trust")}</p>
                </div>
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel disabled={busy}>{t("common.cancel")}</AlertDialogCancel>
              <Button variant="destructive" disabled={busy} onClick={() => void run(() => ipc.backupRestore())}>
                {t(busy ? "backup.restarting" : "backup.confirm")}
              </Button>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
    </SectionCard>
  );
}
