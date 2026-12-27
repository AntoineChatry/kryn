import { useEffect, useMemo, type ReactNode } from "react";
import { useShallow } from "zustand/react/shallow";
import { t } from "@/i18n";
import { sessionTitle } from "@/lib/format";
import type { GitPlace } from "@/lib/ipc";
import { useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";

/** The folder of the project and the copies of its sessions: `children` shows the one chosen. */
export function Places({ project, children }: { project: number; children: (place: GitPlace) => ReactNode }) {
  const { sessions, projectId, loadProject } = useSessions(
    useShallow((s) => ({ sessions: s.sessions, projectId: s.projectId, loadProject: s.loadProject })),
  );
  const { gitSession, setGitSession } = useUi(useShallow((s) => ({ gitSession: s.gitSession, setGitSession: s.setGitSession })));
  useEffect(() => void loadProject(project), [project, loadProject]);
  const copies = projectId === project ? sessions.filter((s) => s.worktree) : [];
  const session = copies.some((s) => s.id === gitSession) ? gitSession : null;
  const place = useMemo(() => ({ project, session }), [project, session]);
  return (
    <div className="flex h-full flex-col">
      {copies.length > 0 && (
        <label className="flex h-10 shrink-0 items-center gap-2 border-b border-border px-3 text-xs text-muted-foreground">
          {t("git.place")}
          <select
            value={session ?? ""}
            onChange={(e) => setGitSession(e.target.value ? Number(e.target.value) : null)}
            className="h-7 max-w-[30rem] min-w-0 truncate rounded-md border border-input bg-popover px-2 text-foreground outline-none focus-visible:border-ring"
          >
            <option value="">{t("git.projectFolder")}</option>
            {copies.map((s) => (
              <option key={s.id} value={s.id}>
                {t("git.copyOf", { title: sessionTitle(s.title), branch: s.worktree?.branch ?? "" })}
              </option>
            ))}
          </select>
        </label>
      )}
      {children(place)}
    </div>
  );
}
