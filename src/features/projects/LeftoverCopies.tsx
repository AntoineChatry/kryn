import { Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { CopyWarning, losesFiles } from "@/features/sessions/SessionsPage";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type Leftover } from "@/lib/ipc";
import { useProjects } from "@/stores/projects";

/** Copies of the projects in `.kryn-wt` that no session uses any more. Nothing shown without one. */
export function LeftoverCopies() {
  const [list, setList] = useState<Leftover[]>([]);
  const [asked, setAsked] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const projects = useProjects((s) => s.projects);

  const load = () => ipc.worktreesLeftover().then(setList, (e) => setError(errorMessage(e)));
  useEffect(() => {
    void load();
  }, [projects]);

  const remove = async (l: Leftover) => {
    setBusy(true);
    setError(null);
    try {
      await ipc.worktreesRemoveLeftover(l.projectId, l.worktree.top, losesFiles(l.state));
      setAsked(null);
    } catch (e) {
      setError(translateMessage(errorMessage(e)));
    }
    await load();
    setBusy(false);
  };

  if (list.length === 0 && !error) return null;
  return (
    <SectionCard icon={Trash2} title={t("leftovers.title", { count: list.length })}>
      <p className="px-3 pt-3 text-xs text-muted-foreground">{t("leftovers.intro")}</p>
      {error && (
        <div className="mx-3 mt-2 flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-xs text-destructive">
          <span className="flex-1 select-text">{error}</span>
          <button type="button" onClick={() => setError(null)} title={t("common.close")}>
            <X className="size-3.5" />
          </button>
        </div>
      )}
      <ul className="divide-y divide-border">
        {list.map((l) => (
          <li key={l.worktree.top} className="flex items-start gap-3 px-3 py-2">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <span className="truncate font-mono text-xs" title={l.worktree.top}>
                {l.worktree.top}
              </span>
              <span className="text-xs text-muted-foreground">
                {projects.find((p) => p.id === l.projectId)?.name ?? "?"}
                {l.worktree.branch && ` · ${l.worktree.branch}`}
              </span>
              {asked === l.worktree.top && <CopyWarning state={l.state} copy={l.worktree} />}
            </div>
            {asked === l.worktree.top ? (
              <>
                <Button size="sm" variant="ghost" disabled={busy} onClick={() => setAsked(null)}>
                  {t("common.cancel")}
                </Button>
                <Button size="sm" variant="destructive" disabled={busy} onClick={() => void remove(l)}>
                  {t("leftovers.confirm")}
                </Button>
              </>
            ) : (
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => setAsked(l.worktree.top)}>
                <Trash2 /> {t("leftovers.remove")}
              </Button>
            )}
          </li>
        ))}
      </ul>
    </SectionCard>
  );
}
