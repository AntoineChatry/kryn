import { Activity } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { agentName } from "@/features/agents/identity";
import { t } from "@/i18n";
import { formatElapsed, sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type Session } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useDuels } from "@/stores/duels";
import { useProjects } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";
import { useWaits } from "./waits";
import { useUi } from "@/stores/ui";

/** Shows a session of any project, or of none. */
export async function openSession(s: Pick<Session, "id" | "projectId">) {
  await useProjects.getState().open(s.projectId);
  await useSessions.getState().loadProject(s.projectId);
  await useSessions.getState().select(s.id);
  useDuels.getState().show(null);
  useUi.getState().setView("sessions");
}

/** Each session, then the agents working for it; those whose session is not listed at the end. */
export function rows(active: Session[], asked: Session[]): { s: Session; asked: boolean }[] {
  const out = active.flatMap((s) => [{ s, asked: false }, ...asked.filter((a) => a.rootId === s.id).map((a) => ({ s: a, asked: true }))]);
  return [...out, ...asked.filter((a) => !active.some((s) => s.id === a.rootId)).map((a) => ({ s: a, asked: true }))];
}

/** `onlyAwaiting`: nothing unless one waits for a decision of the user. */
export function ActiveSessions({ onlyAwaiting }: { onlyAwaiting?: boolean }) {
  const [active, setActive] = useState<Session[] | null>(null);
  /** The agents they asked that are working. */
  const [asked, setAsked] = useState<Session[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const tick = useSessions((s) => s.statusTick);
  const projects = useProjects((s) => s.projects);
  const waits = useWaits();

  useEffect(() => {
    ipc.sessionsActive().then(setActive, (e) => setError(errorMessage(e)));
    ipc.sessionsActiveAsked().then(setAsked, () => setAsked([]));
  }, [tick]);

  // Live durations, only while something runs.
  useEffect(() => {
    if (!active?.length) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [active]);

  if (onlyAwaiting && !error && ![...(active ?? []), ...asked].some((s) => s.awaiting)) return null;
  return (
    <SectionCard icon={Activity} title={t("dashboard.activeSessions")} className="xl:col-span-2">
      {error && <p className="px-3 py-3 text-destructive">{error}</p>}
      {active?.length === 0 && <p className="px-3 py-3 text-muted-foreground">{t("dashboard.noActiveSession")}</p>}
      {active && active.length > 0 && (
        <table className="w-full table-fixed text-left text-xs">
          <thead className="text-muted-foreground">
            <tr className="border-b border-border">
              <th className="w-[32%] px-3 py-1.5 font-medium">{t("dashboard.session")}</th>
              <th className="w-[12%] px-3 py-1.5 font-medium">{t("dashboard.agent")}</th>
              <th className="w-[22%] px-3 py-1.5 font-medium">{t("dashboard.model")}</th>
              <th className="w-[16%] px-3 py-1.5 font-medium">{t("dashboard.project")}</th>
              <th className="w-[10%] px-3 py-1.5 font-medium">{t("dashboard.state")}</th>
              <th className="w-[8%] px-3 py-1.5 font-medium">{t("dashboard.duration")}</th>
            </tr>
          </thead>
          <tbody>
            {rows(active, asked).map(({ s, asked: by }) => (
              <tr
                key={s.id}
                onClick={() => void openSession({ id: s.rootId ?? s.id, projectId: s.projectId })}
                title={by ? t("dashboard.openAsking") : t("dashboard.openSession")}
                className="border-b border-border last:border-0 hover:bg-accent/60"
              >
                <td className={cn("truncate px-3 py-1.5", by && "pl-7 text-muted-foreground")}>
                  {by && "↳ "}
                  {sessionTitle(s.title)}
                </td>
                <td className="truncate px-3 py-1.5">{agentName(s.agent)}</td>
                <td className="truncate px-3 py-1.5" title={`${s.model} (${s.providerName})`}>
                  {s.model}
                </td>
                <td className="truncate px-3 py-1.5">{s.projectId === null ? t("projects.without") : (projects.find((p) => p.id === s.projectId)?.name ?? "?")}</td>
                <td className="px-3 py-1.5">
                  <span className={cn("inline-flex items-center gap-1.5", s.awaiting ? "text-warn" : waits(s.id) ? "text-muted-foreground" : "text-ok")}>
                    <span className="size-1.5 animate-pulse rounded-full bg-current" />{" "}
                    {s.awaiting ? t("dashboard.toConfirm") : (waits(s.id) ?? t("dashboard.generating"))}
                  </span>
                </td>
                <td className="px-3 py-1.5 font-mono" title={t("dashboard.durationHint")}>
                  {formatElapsed(now - new Date(s.updatedAt).getTime())}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </SectionCard>
  );
}
