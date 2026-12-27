import { RefreshCw, RotateCcw } from "lucide-react";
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
import { erasesSummary } from "@/lib/summary";
import { cn } from "@/lib/utils";
import { atWork, useLoops } from "@/stores/loops";
import { useSessions } from "@/stores/sessions";

/**
 * "Start again from here" on a message of the user: it goes back to the message being written.
 * `resend`: "Regenerate" after the last answer: the message is sent again as it is.
 */
export function RestartFrom({
  m,
  session,
  resend = false,
  onRestarted,
}: {
  m: Message;
  session: Session;
  resend?: boolean;
  onRestarted(m: Message): void;
}) {
  const { restart, send } = useSessions.getState();
  const erases = useSessions((s) => erasesSummary(s.summaries[session.id], m.id));
  const looping = useLoops((s) => atWork(s.bySession[session.id]));
  const [undo, setUndo] = useState(false);
  const [busy, setBusy] = useState(false);
  const [left, setLeft] = useState<LeftBehind | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Antigravity keeps its own history: it would still know what is hidden here.
  if (session.status === "running" || looping || session.rootId !== null || session.antigravity) return null;

  const go = async (undoFirst: boolean) => {
    setBusy(true);
    const back = await restart(session.id, m.id, undoFirst);
    // Refused: the message is not lost, it goes back to the box.
    if (back && !(resend && (await send(session.id, back.content, back.attachments)))) onRestarted(back);
    setBusy(false);
  };
  const open = async () => {
    try {
      const found = await ipc.sessionsRestartPreview(session.id, m.id);
      setError(null);
      setUndo(false);
      // Nothing was done on the disk: nothing to decide.
      if (resend && !erases && leftBehindLines(found).length === 0) await go(false);
      else setLeft(found);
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
        disabled={busy}
        onClick={() => void open()}
        title={t(resend ? "chat.resendHint" : "chat.restartHint")}
        className={cn(
          "flex items-center gap-1 rounded px-1 text-[0.6875rem] text-muted-foreground hover:text-foreground",
          !resend && "ml-auto opacity-0 group-hover:opacity-100 focus-visible:opacity-100",
        )}
      >
        {resend ? <RefreshCw className="size-3" /> : <RotateCcw className="size-3" />} {t(resend ? "chat.resend" : "chat.restart")}
      </button>
      {error && <span className="text-[0.6875rem] text-destructive">{translateMessage(error)}</span>}
      <AlertDialog open={left !== null} onOpenChange={(o) => !o && setLeft(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t(resend ? "chat.resendTitle" : "chat.restartTitle")}</AlertDialogTitle>
            <AlertDialogDescription>{resend ? t("chat.resendText") : t("chat.restartText", { count: left?.messages ?? 0 })}</AlertDialogDescription>
          </AlertDialogHeader>
          {erases && <p className="text-xs text-warn">{t("summary.erased")}</p>}
          {lines.length > 0 && (
            <div className="rounded-md border border-warn/40 bg-warn/10 px-3 py-2 text-xs text-warn">
              <p>{t("chat.restartStays")}</p>
              <ul className="mt-1 list-disc pl-4">
                {lines.map((l) => (
                  <li key={l}>{l}</li>
                ))}
              </ul>
              {left !== null && left.undoable > 0 && (
                <label className="mt-2 flex items-center gap-2 text-foreground">
                  <input type="checkbox" className="accent-primary" checked={undo} onChange={(e) => setUndo(e.target.checked)} />
                  {t("chat.restartUndo", { count: left.undoable })}
                </label>
              )}
            </div>
          )}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void go(undo)}>{t(resend ? "chat.resend" : "chat.restartConfirm")}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
