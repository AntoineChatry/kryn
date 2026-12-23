import { Cpu, FolderGit2, History, ListTodo, RefreshCw } from "lucide-react";
import { Fragment, useEffect, useState, type ReactNode } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { ActiveSessions } from "@/features/sessions/ActiveSessions";
import { formatDateTime, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { isHalf, useArrangement, type Block } from "@/lib/arrangement";
import { describeEvent, formatBytes, formatContext, relativeTime } from "@/lib/format";
import { errorMessage, ipc, type EventRecord, type Plan } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { usePlans } from "@/stores/plans";
import { useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";

// Only sections backed by real data. The load of the computer is in Monitoring.

/** Nothing is shown when no plan is under way, unless it is the only block (`alone`). */
function PlansUnderWay({ alone }: { alone: boolean }) {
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

  if (plans.length === 0 && !alone) return null;
  return (
    <SectionCard icon={ListTodo} title={t("dashboard.plans")} className="xl:col-span-2">
      {plans.length === 0 && <p className="px-3 py-3 text-muted-foreground">{t("dashboard.noPlan")}</p>}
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

function LocalRuntime({ className }: { className?: string }) {
  const providers = useProviders((s) => s.providers);
  const runtime = useProviders((s) => s.runtime);
  const refresh = useProviders((s) => s.refreshRuntime);
  const setView = useUi((s) => s.setView);
  const enabled = providers.filter((p) => p.enabled);

  return (
    <SectionCard
      icon={Cpu}
      className={className}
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

  const { blocks, blocksHidden } = useArrangement();
  const shown = blocks.filter((b) => !blocksHidden.includes(b));
  const width = (b: Block) => (isHalf(b, shown) ? undefined : "xl:col-span-2");
  const content: Record<Block, () => ReactNode> = {
    sessions: () => <ActiveSessions />,
    plans: () => <PlansUnderWay alone={shown.length === 1} />,
    servers: () => <LocalRuntime className={width("servers")} />,
    projects: () => (
      <SectionCard icon={FolderGit2} title={t("dashboard.recentProjects")} className={width("projects")}>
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
    ),
    activity: () => (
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
    ),
  };

  return (
    <div className="grid grid-cols-1 gap-4 p-4 xl:grid-cols-2">
      {/* What waits for the user is always shown. */}
      {blocksHidden.includes("sessions") && <ActiveSessions onlyAwaiting />}
      {shown.map((b) => (
        <Fragment key={b}>{content[b]()}</Fragment>
      ))}
      {shown.length === 0 && (
        <p className="text-muted-foreground xl:col-span-2">
          {t("arrangement.empty")}{" "}
          <button type="button" className="text-primary hover:underline" onClick={() => setView("settings")}>
            {t("topbar.settings")}
          </button>
        </p>
      )}
    </div>
  );
}
