import { Undo2 } from "lucide-react";
import { useState } from "react";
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
import { errorMessage, ipc, type ToolCall } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { useProjects } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";

/** Puts back the file as it was before an accepted change. */
export function UndoChange({ call }: { call: ToolCall }) {
  const session = useSessions((s) => s.sessions.find((x) => x.id === s.selectedId));
  // Only the sessions that work in the same folder.
  const running = useSessions((s) =>
    s.sessions.some((x) => x.status === "running" && (session?.worktree ? x.id === session.id : !x.worktree)),
  );
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  if (!call.undoable || !session) return null;

  const undo = async () => {
    setBusy(true);
    setError(null);
    try {
      const message = await ipc.toolCallsUndo(call.id);
      setOpen(false);
      useSessions.getState().apply({ type: "message", sessionId: message.sessionId, message });
      void useProjects.getState().refreshGit(session.projectId);
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        size="xs"
        variant="outline"
        className="self-start"
        disabled={running}
        title={running ? t("undo.running") : undefined}
        onClick={() => {
          setError(null);
          setOpen(true);
        }}
      >
        <Undo2 /> {t("undo.button")}
      </Button>
      <AlertDialog open={open} onOpenChange={setOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("undo.title")}</AlertDialogTitle>
            <AlertDialogDescription>
              <span className="font-mono break-all">{visibleText(call.target ?? "")}</span>
              <br />
              {t("undo.text")}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {error && <p className="text-xs text-destructive">{error}</p>}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("undo.keep")}</AlertDialogCancel>
            <Button variant="destructive" disabled={busy} onClick={undo}>
              {t("undo.button")}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
