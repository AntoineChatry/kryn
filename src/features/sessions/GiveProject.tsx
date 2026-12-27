import { FolderInput, FolderPlus } from "lucide-react";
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
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { errorMessage, ipc, type Session } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useProjects } from "@/stores/projects";
import { openSession } from "./ActiveSessions";

/** Gives a project to a conversation that has none, then shows it among the sessions of this project. */
export function GiveProject({ session }: { session: Session }) {
  const { projects, pickAndAdd, error: notAdded } = useProjects();
  const [open, setOpen] = useState(false);
  const [chosen, setChosen] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const give = async () => {
    if (chosen === null) return;
    setBusy(true);
    try {
      await ipc.sessionsGiveProject(session.id, chosen);
      setOpen(false);
      await openSession({ id: session.id, projectId: chosen });
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="ghost"
        disabled={session.status === "running"}
        title={t("giveProject.hint")}
        onClick={() => {
          setChosen(null);
          setError(null);
          useProjects.getState().clearError();
          setOpen(true);
        }}
      >
        <FolderInput /> {t("giveProject.button")}
      </Button>
      <AlertDialog open={open} onOpenChange={setOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("giveProject.title")}</AlertDialogTitle>
            <AlertDialogDescription>{t("giveProject.text")}</AlertDialogDescription>
          </AlertDialogHeader>
          {projects.length > 0 && (
            <div className="flex max-h-60 flex-col gap-1 overflow-y-auto">
              {projects.map((p) => (
                <button
                  key={p.id}
                  type="button"
                  aria-pressed={chosen === p.id}
                  onClick={() => setChosen(p.id)}
                  className={cn("rounded-md border border-border px-2.5 py-1.5 text-left hover:bg-accent/60", chosen === p.id && "border-primary bg-accent")}
                >
                  <span className="block truncate font-medium">{p.name}</span>
                  <span className="block truncate font-mono text-[0.6875rem] text-muted-foreground" title={p.path}>
                    {p.path}
                  </span>
                </button>
              ))}
            </div>
          )}
          <Button type="button" size="sm" variant="outline" className="justify-self-start" onClick={() => void pickAndAdd().then((p) => p && setChosen(p.id))}>
            <FolderPlus /> {t("projects.addFolder")}
          </Button>
          {(error ?? notAdded) && <p className="text-xs text-destructive select-text">{error ?? notAdded}</p>}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              disabled={chosen === null || busy}
              onClick={(e) => {
                // It stays open if it is refused.
                e.preventDefault();
                void give();
              }}
            >
              {t("giveProject.confirm")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  );
}
