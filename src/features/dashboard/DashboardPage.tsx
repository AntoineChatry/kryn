import { Activity, Cpu, FolderGit2, History, ListTodo, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { agentName } from "@/features/agents/identity";
import { formatDateTime, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { describeEvent, formatBytes, formatContext, formatElapsed, relativeTime, sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type EventRecord, type Plan, type Session } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { usePlans } from "@/stores/plans";
import { useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";

// Only sections backed by real data. System RAM / GPU (MVP 4 monitoring) are added with
// the features that produce them.

function ActiveSessions() {
  const [active, setActive] = useState<Session[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const tick = useSessions((s) => s.statusTick);
  const projects = useProjects((s) => s.projects);
  const queued = useSessions((s) => s.queued);
  const openProject = useProjects((s) => s.open);
  const setView = useUi((s) => s.setView);

  useEffect(() => {
    ipc.sessionsActive().then(setActive, (e) => setError(errorMessage(e)));
  }, [tick]);

  // Live durations, only while something runs.
  useEffect(() => {
    if (!active?.length) return;
    const t = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(t);
  }, [active]);

  const open = async (s: Session) => {
    await openProject(s.projectId);
    await useSessions.getState().loadProject(s.projectId);
    await useSessions.getState().select(s.id);
    setView("sessions");
  };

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
            {active.map((s) => (
              <tr
                key={s.id}
                onClick={() => void open(s)}
                title={t("dashboard.openSession")}
                className="border-b border-border last:border-0 hover:bg-accent/60"
              >
                <td className="truncate px-3 py-1.5">{sessionTitle(s.title)}</td>
                <td className="truncate px-3 py-1.5">{agentName(s.agent)}</td>
                <td className="truncate px-3 py-1.5" title={`${s.model} (${s.providerName})`}>
                  {s.model}
                </td>
                <td className="truncate px-3 py-1.5">{projects.find((p) => p.id === s.projectId)?.name ?? "?"}</td>
                <td className="px-3 py-1.5">
                  <span className={cn("inline-flex items-center gap-1.5", s.awaiting ? "text-warn" : queued.has(s.id) ? "text-muted-foreground" : "text-ok")}>
                    <span className="size-1.5 animate-pulse rounded-full bg-current" />{" "}
                    {s.awaiting ? t("dashboard.toConfirm") : queued.has(s.id) ? t("sessions.queued") : t("dashboard.generating")}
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

/** Nothing is shown when no plan is under way. */
function PlansUnderWay() {
  const [plans, setPlans] = useState<Plan[]>([]);
  const tick = usePlans((s) => s.tick);
  const projects = useProjects((s) => s.projects);
  const openProject = useProjects((s) => s.open);
  const setView = useUi((s) => s.setView);

  useEffect(() => {
    // The error of the database is already shown by the sessions.
    ipc.plansUnderWay().then(setPlans, () => setPlans([]));
  }, [tick]);

  const open = async (p: Plan) => {
    await openProject(p.projectId);
    await usePlans.getState().loadProject(p.projectId);
    usePlans.getState().select(p.id);
    setView("plans");
  };

  if (plans.length === 0) return null;
  return (
    <SectionCard icon={ListTodo} title={t("dashboard.plans")} className="xl:col-span-2">
      <ul className="divide-y divide-border text-xs">
        {plans.map((p) => (
          <li key={p.id}>
            <button type="button" onClick={() => void open(p)} className="flex w-full items-center gap-3 px-3 py-1.5 text-left hover:bg-accent/60">
              <span className="min-w-0 flex-1 truncate">{p.title}</span>
              <span className="shrink-0 text-muted-foreground">{projects.find((x) => x.id === p.projectId)?.name ?? "?"}</span>
              <span className="w-28 shrink-0 text-right">
                {t("dashboard.planTasks", { done: p.tasks.filter((x) => x.status === "done").length, total: p.tasks.length })}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </SectionCard>
  );
}

function LocalRuntime() {
  const providers = useProviders((s) => s.providers);
  const runtime = useProviders((s) => s.runtime);
  const refresh = useProviders((s) => s.refreshRuntime);
  const setView = useUi((s) => s.setView);
  const enabled = providers.filter((p) => p.enabled);

  return (
    <SectionCard
      icon={Cpu}
      title={t("dashboard.localRuntime")}
      actions={
        enabled.length > 0 && (
          <Button size="sm" variant="ghost" onClick={() => void refresh(true)} title={t("dashboard.askNow")}>
            <RefreshCw /> {t("common.refresh")}
          </Button>
        )
      }
    >
      {enabled.length === 0 ? (
        <p className="px-3 py-3 text-muted-foreground">
          {t("dashboard.noProvider")}{" "}
          <button type="button" className="text-primary hover:underline" onClick={() => setView("providers")}>
            {t("dashboard.configure")}
          </button>
        </p>
      ) : (
        <ul className="divide-y divide-border text-xs">
          {enabled.map((p) => {
            const r = runtime?.find((x) => x.id === p.id);
            return (
              <li key={p.id} className="flex flex-col gap-1 px-3 py-2">
                <div className="flex items-center gap-2">
                  <span
                    className={cn(
                      "size-2 shrink-0 rounded-full",
                      r === undefined ? "bg-muted-foreground/40" : r.reachable ? "bg-ok" : "bg-destructive",
                    )}
                  />
                  <span className="font-medium">{p.name}</span>
                  <span className="truncate font-mono text-muted-foreground">{p.baseUrl}</span>
                  <span className="ml-auto shrink-0 text-muted-foreground">
                    {r === undefined ? t("dashboard.asking") : r.reachable ? t("dashboard.reachable") : t("common.unreachable")}
                  </span>
                </div>
                {r && !r.reachable && r.error && <p className="pl-4 text-destructive select-text">{translateMessage(r.error)}</p>}
                {r?.reachable && r.loaded === null && (
                  <p className="pl-4 text-muted-foreground">{t("dashboard.loadedUnknown")}</p>
                )}
                {r?.reachable && r.loaded?.length === 0 && <p className="pl-4 text-muted-foreground">{t("dashboard.noModelLoaded")}</p>}
                {r?.loaded?.map((m) => (
                  <p key={m.id} className="flex gap-3 pl-4">
                    <span className="truncate font-mono">{m.id}</span>
                    <span className="ml-auto shrink-0 text-muted-foreground">
                      {m.vramBytes != null ? `${formatBytes(m.vramBytes)} VRAM` : m.sizeBytes != null ? t("dashboard.size", { size: formatBytes(m.sizeBytes) }) : ""}
                      {m.contextLength != null && ` · ctx ${formatContext(m.contextLength)}`}
                    </span>
                  </p>
                ))}
              </li>
            );
          })}
        </ul>
      )}
    </SectionCard>
  );
}

export function DashboardPage() {
  const [events, setEvents] = useState<EventRecord[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const projects = useProjects((s) => s.projects);
  const openProject = useProjects((s) => s.open);
  const setView = useUi((s) => s.setView);
  const tick = useSessions((s) => s.statusTick);

  useEffect(() => {
    ipc.eventsRecent(20).then(setEvents, (e) => setError(errorMessage(e)));
  }, [projects, tick]);

  const recent = projects.slice(0, 5); // list() is ordered by last opening

  return (
    <div className="grid grid-cols-1 gap-4 p-4 xl:grid-cols-2">
      <ActiveSessions />
      <PlansUnderWay />

      <SectionCard icon={FolderGit2} title={t("dashboard.recentProjects")}>
        {recent.length === 0 ? (
          <p className="px-3 py-3 text-muted-foreground">
            {t("dashboard.noProject")}{" "}
            <button type="button" className="text-primary hover:underline" onClick={() => setView("projects")}>
              {t("dashboard.addFolder")}
            </button>
          </p>
        ) : (
          <ul className="divide-y divide-border">
            {recent.map((p) => (
              <li key={p.id}>
                <button
                  type="button"
                  onClick={() => openProject(p.id)}
                  title={t("dashboard.openProject", { path: p.path })}
                  className="flex w-full items-center gap-3 px-3 py-2 text-left hover:bg-accent/60"
                >
                  <span className="w-40 shrink-0 truncate font-medium">{p.name}</span>
                  <span className="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground">
                    {p.path}
                  </span>
                  <span className="shrink-0 text-xs text-muted-foreground">
                    {relativeTime(p.lastOpenedAt)}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        )}
      </SectionCard>

      <LocalRuntime />

      <SectionCard icon={History} title={t("dashboard.recentActivity")} className="xl:col-span-2">
        {error && <p className="px-3 py-3 text-destructive">{error}</p>}
        {events && events.length === 0 && (
          <p className="px-3 py-3 text-muted-foreground">{t("dashboard.noActivity")}</p>
        )}
        {events && events.length > 0 && (
          <ul className="divide-y divide-border text-xs">
            {events.map((ev) => (
              <li key={ev.id} className="flex gap-3 px-3 py-1.5">
                <span className="w-24 shrink-0 text-muted-foreground" title={formatDateTime(ev.ts)}>
                  {relativeTime(ev.ts)}
                </span>
                <span className="truncate">{describeEvent(ev)}</span>
              </li>
            ))}
          </ul>
        )}
      </SectionCard>
    </div>
  );
}
