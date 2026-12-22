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
import { errorMessage, ipc, type Session, type ToolCall } from "@/lib/ipc";
import { changedPaths, isExternal, visibleText } from "@/lib/tool-calls";
import { useProjects } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";

/** Puts back the file as it was before an accepted change, or those that an MCP server changed. */
export function UndoChange({ call, session }: { call: ToolCall; session: Session }) {
  // Only the sessions that work in the same folder.
  const running = useSessions((s) =>
    s.sessions.some((x) => x.status === "running" && (session.worktree ? x.id === (session.rootId ?? session.id) : !x.worktree)),
  );
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const dataDir = useUi((s) => s.status?.dataDir);
  if (!call.undoable) return null;
  const many = isExternal(call.tool);
  const isCreated = (path: string) => many && call.files.some((f) => f.kept && f.kind === "created" && f.path === path);
  const created = many && call.files.some((f) => f.kept && f.kind === "created");
  const paths = many ? call.files.filter((f) => f.kept).map((f) => f.path) : changedPaths(call);

  const undo = async () => {
    setBusy(true);
    setError(null);
    try {
      const message = await ipc.toolCallsUndo(call.id);
      setOpen(false);
      useSessions.getState().apply({ type: "message", sessionId: message.sessionId, message });
      if (session.projectId !== null) void useProjects.getState().refreshGit(session.projectId);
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
        <Undo2 /> {t(many ? "undo.buttonFiles" : "undo.button")}
      </Button>
      <AlertDialog open={open} onOpenChange={setOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t(many ? "undo.titleFiles" : "undo.title")}</AlertDialogTitle>
            <AlertDialogDescription>
              <span className="block max-h-48 overflow-auto font-mono break-all">
                {paths.map((p) => (
                  <span key={p} className="block">
                    {visibleText(p)}
                    {isCreated(p) && <span className="font-sans text-warn"> · {t("undo.moved")}</span>}
                  </span>
                ))}
              </span>
              {t(many ? "undo.textFiles" : "undo.text")}
              {created && ` ${t("undo.textCreated", { folder: `${dataDir}\\removed\\${call.id}` })}`}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {error && <p className="text-xs text-destructive">{error}</p>}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("undo.keep")}</AlertDialogCancel>
            <Button variant="destructive" disabled={busy} onClick={undo}>
              {t(many ? "undo.buttonFiles" : "undo.button")}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
