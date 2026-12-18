import { RotateCcw } from "lucide-react";
import { useState } from "react";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type LeftBehind, type Message, type Session } from "@/lib/ipc";
import { leftBehindLines } from "@/lib/restart";
import { useSessions } from "@/stores/sessions";

/** "Start again from here" on a message of the user: it goes back to the message being written. */
export function RestartFrom({ m, session, onRestarted }: { m: Message; session: Session; onRestarted(m: Message): void }) {
  const restart = useSessions((s) => s.restart);
  const [left, setLeft] = useState<LeftBehind | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (session.status === "running" || session.parentId !== null) return null;

  const open = async () => {
    try {
      setLeft(await ipc.sessionsRestartPreview(session.id, m.id));
      setError(null);
    } catch (e) {
      setError(errorMessage(e));
      setTimeout(() => setError(null), 6000);
    }
  };
  const lines = left ? leftBehindLines(left) : [];

  return (
    <>
      <button
        type="button"
        onClick={() => void open()}
        title={t("chat.restartHint")}
        className="ml-auto flex items-center gap-1 rounded px-1 text-[11px] text-muted-foreground opacity-0 group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
      >
        <RotateCcw className="size-3" /> {t("chat.restart")}
      </button>
      {error && <span className="text-[11px] text-destructive">{translateMessage(error)}</span>}
      <AlertDialog open={left !== null} onOpenChange={(o) => !o && setLeft(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("chat.restartTitle")}</AlertDialogTitle>
            <AlertDialogDescription>{t("chat.restartText", { count: left?.messages ?? 0 })}</AlertDialogDescription>
          </AlertDialogHeader>
          {lines.length > 0 && (
            <div className="rounded-md border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
              <p>{t("chat.restartStays")}</p>
              <ul className="mt-1 list-disc pl-4">
                {lines.map((l) => (
                  <li key={l}>{l}</li>
                ))}
              </ul>
            </div>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              onClick={async () => {
                const back = await restart(session.id, m.id);
                if (back) onRestarted(back);
              }}
            >
              {t("chat.restartConfirm")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
