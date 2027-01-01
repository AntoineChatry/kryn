import { ListTodo, Plus, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Markdown } from "@/components/Markdown";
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
import { Input } from "@/components/ui/input";
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { AgentTile } from "@/features/agents/identity";
import { ModelOrigin, ModelPicker } from "@/features/sessions/ModelPicker";
import { forAlone, preferredAlone, usualModel, useSupportsTools } from "@/features/sessions/useChatModels";
import { useWaits } from "@/features/sessions/waits";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { agentModel } from "@/lib/agent-model";
import { relativeTime } from "@/lib/format";
import { ipc, type Plan, type PlanTask, type TaskInput } from "@/lib/ipc";
import { blockers, content, hasFailed, needs, planState, removeTask, toInput, type PlanState } from "@/lib/plans";
import { cn } from "@/lib/utils";
import { useAgents } from "@/stores/agents";
import { useDuels } from "@/stores/duels";
import { usePlans } from "@/stores/plans";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { type LastModel, useSessions } from "@/stores/sessions";
import { useUi } from "@/stores/ui";
import { Results } from "./Results";

const PLAN_TONE: Record<PlanState, StatusTone> = {
  planning: "ok",
  empty: "warn",
  draft: "warn",
  running: "ok",
  blocked: "error",
  stopped: "paused",
  refused: "idle",
  done: "done",
};

const textarea =
  "w-full resize-y rounded-md border border-input bg-input/30 px-2.5 py-2 leading-relaxed outline-none select-text focus-visible:border-ring";

const doneCount = (p: Plan) => p.tasks.filter((x) => x.status === "done").length;

async function openSession(projectId: number, id: number) {
  await useSessions.getState().loadProject(projectId);
  await useSessions.getState().select(id);
  useDuels.getState().show(null);
  useUi.getState().setView("sessions");
}

async function openChanges(projectId: number, id: number) {
  await useSessions.getState().loadProject(projectId);
  useUi.getState().setGitSession(id);
  useUi.getState().setView("git");
}

function PlanPill({ plan }: { plan: Plan }) {
  const state = planState(plan);
  return <StatusPill tone={PLAN_TONE[state]} label={t(`plans.state.${state}`)} />;
}

/** Files of the project that the copies of the tasks will not have. */
function NotCommitted() {
  const project = useCurrentProject();
  const git = useProjects((s) => (project ? s.git[project.id] : undefined));
  if (!git || git.loading || !("status" in git) || git.status.state !== "repo") return null;
  const count = git.status.changed + git.status.conflicted + git.status.untracked;
  return count > 0 ? <p className="text-xs text-warn">{t("plans.notCommitted", { count })}</p> : null;
}

function NewPlan() {
  const { agents, routes } = useAgents();
  const { request, setRequest, create } = usePlans();
  const [agentId, setAgentId] = useState(() => (agents.find((a) => a.role === "planner") ?? agents[0])?.id ?? null);
  const [picked, setPicked] = useState<LastModel | null>(null);
  const [busy, setBusy] = useState(false);
  const agent = agents.find((a) => a.id === agentId);
  const project = preferredAlone(useCurrentProject());
  const [usual] = useState(() => usualModel(project));
  const proposed = forAlone(agentModel(agent ?? null, routes, project), project) ?? forAlone(usual, project);
  const choice = picked ?? proposed?.model ?? null;
  const known = useProviders((s) => "data" in (s.models[choice?.providerId ?? 0] ?? {}));
  // Its steps only come here through a tool. The list may be out of date or say nothing: only a sure answer stops
  // the user, and the session refuses a model without tools.
  const tools = useSupportsTools(choice?.providerId ?? 0, choice?.model ?? "");
  const submit = async () => {
    if (!choice || agentId === null) return;
    setBusy(true);
    await create(agentId, choice.providerId, choice.model);
    setBusy(false);
  };
  return (
    <SectionCard icon={ListTodo} title={t("plans.new")}>
      <form
        className="flex flex-col gap-3 p-3"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <p className="text-muted-foreground">{t("plans.intro")}</p>
        <label htmlFor="pl-request" className="font-medium">{t("plans.request")}</label>
        <textarea
          id="pl-request"
          value={request}
          rows={6}
          maxLength={20_000}
          placeholder={t("plans.requestHint")}
          onChange={(e) => setRequest(e.target.value)}
          className={textarea}
        />
        <div className="flex flex-wrap items-center gap-2">
          <AgentSelect value={agentId} onChange={(id) => {
            setAgentId(id);
            setPicked(null);
          }} />
          <ModelPicker value={choice} onChange={setPicked} agy="alone" localOnly={project?.localOnly} />
          <Button type="submit" size="sm" disabled={busy || !choice || tools === false || agentId === null || !request.trim()}>
            {t("plans.ask")}
          </Button>
        </div>
        {choice && <ModelOrigin source={picked ? null : (proposed?.source ?? null)} role={agent?.role} />}
        {choice && known && tools !== true && <p className="text-xs text-warn">{t("plans.noTools")}</p>}
        <p className="text-xs text-muted-foreground">{t("plans.modelHint")}</p>
        <NotCommitted />
      </form>
    </SectionCard>
  );
}

function AgentSelect({ value, name, onChange }: { value: number | null; name?: string; onChange(id: number): void }) {
  const agents = useAgents((s) => s.agents);
  return (
    <select
      aria-label={t("inspector.agent")}
      value={value ?? ""}
      onChange={(e) => onChange(Number(e.target.value))}
      className="h-7 min-w-0 truncate rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
    >
      {!agents.some((a) => a.id === value) && <option value={value ?? ""}>{name ?? "—"}</option>}
      {agents.map((a) => (
        <option key={a.id} value={a.id}>
          {a.name}
        </option>
      ))}
    </select>
  );
}

function TaskNumber({ n }: { n: number }) {
  return <span className="w-5 shrink-0 text-right font-mono text-xs text-muted-foreground">{n}</span>;
}

function TaskEditor({
  number,
  task,
  all,
  name,
  onChange,
  onRemove,
}: {
  number: number;
  task: TaskInput;
  all: TaskInput[];
  name?: string;
  onChange(c: Partial<TaskInput>): void;
  onRemove(): void;
}) {
  const { agents, routes } = useAgents();
  const project = preferredAlone(useCurrentProject());
  const agent = agents.find((a) => a.id === task.agentId);
  return (
    <li className="flex gap-2.5 px-3 py-2.5">
      <TaskNumber n={number} />
      <AgentTile role={agent?.role ?? "custom"} look={agent} className="size-7" />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex items-center gap-2">
          <Input
            aria-label={t("plans.taskTitle")}
            placeholder={t("plans.taskTitle")}
            value={task.title}
            maxLength={120}
            onChange={(e) => onChange({ title: e.target.value })}
            className="select-text"
          />
          <Button type="button" size="icon-sm" variant="ghost" title={t("plans.removeTask")} onClick={onRemove}>
            <X />
          </Button>
        </div>
        <textarea
          aria-label={t("plans.instructions")}
          placeholder={t("plans.instructions")}
          value={task.instructions}
          rows={3}
          maxLength={20_000}
          onChange={(e) => onChange({ instructions: e.target.value })}
          className={textarea}
        />
        <div className="flex flex-wrap items-center gap-2">
          <AgentSelect value={task.agentId} name={name} onChange={(agentId) =>
              // With the model of this agent, if it has one, shown next to it.
              onChange({ agentId, ...forAlone(agentModel(agents.find((a) => a.id === agentId) ?? null, routes, project), project)?.model })
            }
          />
          <ModelPicker value={task} onChange={(v) => onChange(v)} agy="alone" localOnly={project?.localOnly} />
        </div>
        {all.length > 1 && (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
            <span className="text-muted-foreground">{t("plans.after")}</span>
            {all.map((other, i) => {
              const n = i + 1;
              if (n === number) return null;
              const loop = needs(all, n, number);
              return (
                <label key={n} title={loop ? t("plans.loop", { n }) : other.title} className={cn("flex items-center gap-1", loop && "opacity-50")}>
                  <input
                    type="checkbox"
                    disabled={loop}
                    checked={task.dependsOn.includes(n)}
                    onChange={(e) =>
                      onChange({
                        dependsOn: e.target.checked
                          ? [...task.dependsOn, n].sort((a, b) => a - b)
                          : task.dependsOn.filter((x) => x !== n),
                      })
                    }
                    className="accent-primary"
                  />
                  {n}
                </label>
              );
            })}
          </div>
        )}
      </div>
    </li>
  );
}

function TaskPill({ plan, task }: { plan: Plan; task: PlanTask }) {
  const session = task.sessionId;
  if (task.awaiting && session !== null)
    return (
      <button type="button" title={t("plans.openSession")} onClick={() => void openSession(plan.projectId, session)} className="shrink-0 hover:underline">
        <StatusPill tone="warn" label={t("sessions.awaiting")} />
      </button>
    );
  const blocked = task.status === "waiting" ? blockers(plan, task) : [];
  if (blocked.length > 0) return <StatusPill tone="warn" label={t("plans.blockedBy", { tasks: blocked.join(", ") })} />;
  const tone: Record<PlanTask["status"], StatusTone> = {
    waiting: "idle",
    running: "ok",
    done: "done",
    error: "error",
    cancelled: "paused",
    interrupted: "warn",
  };
  return (
    <StatusPill
      tone={tone[task.status]}
      label={t(`plans.taskState.${task.status}`)}
      title={task.status === "done" ? t("plans.doneHint") : undefined}
    />
  );
}

function TaskRow({ plan, task }: { plan: Plan; task: PlanTask }) {
  const agent = useAgents((s) => s.agents.find((a) => a.id === task.agentId));
  const role = agent?.role ?? "custom";
  const waits = useWaits()(task.sessionId);
  const act = usePlans((s) => s.act);
  const session = task.sessionId;
  // The work of a task done went away with its session, and others need it.
  const lost = task.status === "done" && session === null && planState(plan) !== "done";
  const canRetry = plan.status === "approved" && (hasFailed(task) || lost);
  const canMark = hasFailed(task) && session !== null && plan.status !== "draft";
  return (
    <li className="flex gap-2.5 px-3 py-2.5">
      <TaskNumber n={task.number} />
      <AgentTile role={role} look={agent} className="size-7" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <div className="flex items-start gap-2">
          <span className="min-w-0 flex-1 font-medium break-words select-text">{task.title}</span>
          {plan.status !== "draft" && plan.status !== "refused" && <TaskPill plan={plan} task={task} />}
        </div>
        <span className="text-xs text-muted-foreground">
          {[
            task.agentName,
            `${task.model} (${task.providerName})`,
            task.dependsOn.length > 0 && t("plans.afterTasks", { tasks: task.dependsOn.join(", ") }),
            waits,
          ]
            .filter(Boolean)
            .join(" · ")}
        </span>
        {task.error && <p className="text-xs break-words text-destructive select-text">{translateMessage(task.error)}</p>}
        <details className="text-xs">
          <summary className="cursor-pointer text-muted-foreground hover:text-foreground">{t("plans.instructions")}</summary>
          <p className="mt-1 whitespace-pre-wrap break-words select-text">{task.instructions}</p>
        </details>
        {task.answer && (
          <details className="text-xs">
            <summary className="cursor-pointer text-muted-foreground hover:text-foreground">{t("plans.answer")}</summary>
            <div className="mt-1 select-text">
              <Markdown text={task.answer} live={false} />
            </div>
          </details>
        )}
        {(session !== null || canRetry) && (
          <div className="mt-1 flex flex-wrap gap-1.5">
            {session !== null && (
              <>
                <Button size="xs" variant="outline" onClick={() => void openSession(plan.projectId, session)}>
                  {t("plans.openSession")}
                </Button>
                <Button size="xs" variant="outline" onClick={() => void openChanges(plan.projectId, session)}>
                  {t("inspector.copySee")}
                </Button>
              </>
            )}
            {canRetry && (
              <Button
                size="xs"
                variant="outline"
                title={session !== null ? t("plans.retryHint") : undefined}
                onClick={() => void act(() => ipc.plansRetry(plan.id, task.number))}
              >
                {t("plans.retry")}
              </Button>
            )}
            {canMark && (
              <Button
                size="xs"
                variant="outline"
                title={t("plans.markDoneHint")}
                onClick={() => void act(() => ipc.plansMarkDone(plan.id, task.number))}
              >
                {t("plans.markDone")}
              </Button>
            )}
          </div>
        )}
      </div>
    </li>
  );
}

function PlanDetail({ plan }: { plan: Plan }) {
  const { agents, routes } = useAgents();
  const project = preferredAlone(useCurrentProject());
  const { edits, edit, save, act, select } = usePlans();
  const [autonomous, setAutonomous] = useState(false);
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const state = planState(plan);
  // Without any task too: the user may add them.
  const open = state === "draft" || state === "empty";
  const draft = edits[plan.id];
  const shown = draft ?? { title: plan.title, tasks: plan.tasks.map(toInput), base: content(plan) };
  const running = state === "planning" || plan.tasks.some((x) => x.status === "running");
  const change = (c: Partial<typeof shown>) => edit(plan.id, { ...shown, ...c });
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    await f();
    setBusy(false);
  };
  const addTask = () => {
    const agent = agents.find((a) => a.role === "coder") ?? agents[0];
    if (!agent) return;
    const model = forAlone(agentModel(agent, routes, project), project)?.model ?? shown.tasks.at(-1) ?? forAlone(usualModel(project), project)?.model;
    change({
      tasks: [
        ...shown.tasks,
        { title: "", instructions: "", agentId: agent.id, providerId: model?.providerId ?? 0, model: model?.model ?? "", dependsOn: [] },
      ],
    });
  };

  return (
    <SectionCard
      icon={ListTodo}
      title={plan.title}
      actions={
        <>
          <PlanPill plan={plan} />
          <Button size="icon-sm" variant="ghost" disabled={running} title={t("plans.delete")} onClick={() => setConfirm(true)}>
            <Trash2 />
          </Button>
        </>
      }
    >
      <details className="border-b border-border px-3 py-2 text-xs">
        <summary className="cursor-pointer text-muted-foreground hover:text-foreground">{t("plans.request")}</summary>
        <p className="mt-1 whitespace-pre-wrap break-words select-text">{plan.request}</p>
      </details>

      {state === "planning" && <p className="px-3 py-3 text-muted-foreground">{t("plans.planningHint")}</p>}
      {state === "empty" && !draft && <p className="px-3 py-3 text-warn">{t("plans.noTask")}</p>}

      {open ? (
        <>
          <div className="flex items-center gap-2 border-b border-border px-3 py-2">
            <label htmlFor="pl-title" className="shrink-0 text-xs text-muted-foreground">{t("plans.title")}</label>
            <Input id="pl-title" value={shown.title} maxLength={120} onChange={(e) => change({ title: e.target.value })} className="select-text" />
          </div>
          <ul className="divide-y divide-border">
            {shown.tasks.map((x, i) => (
              <TaskEditor
                key={i}
                number={i + 1}
                task={x}
                all={shown.tasks}
                name={plan.tasks.find((o) => o.agentId === x.agentId)?.agentName}
                onChange={(c) => change({ tasks: shown.tasks.map((o, j) => (j === i ? { ...o, ...c } : o)) })}
                onRemove={() => change({ tasks: removeTask(shown.tasks, i) })}
              />
            ))}
          </ul>
        </>
      ) : (
        <ul className="divide-y divide-border">
          {plan.tasks.map((x) => (
            <TaskRow key={x.number} plan={plan} task={x} />
          ))}
        </ul>
      )}

      {(plan.status === "approved" || plan.status === "stopped") && <Results plan={plan} />}

      <div className="flex flex-col gap-2 border-t border-border p-3">
        {open && (
          <>
            <div>
              <Button size="xs" variant="ghost" onClick={addTask}>
                <Plus /> {t("plans.addTask")}
              </Button>
            </div>
            <label className="flex items-start gap-2">
              <input type="checkbox" checked={autonomous} onChange={(e) => setAutonomous(e.target.checked)} className="mt-0.5 accent-primary" />
              <span>
                {t("plans.autonomous")}
                <span className="block text-xs text-muted-foreground">{t("plans.autonomousHint")}</span>
              </span>
            </label>
            <p className="text-xs text-muted-foreground">{t("plans.copiesHint")}</p>
            <NotCommitted />
          </>
        )}
        {state === "blocked" && <p className="text-xs text-warn">{t("plans.blockedHint")}</p>}
        <div className="flex flex-wrap items-center gap-2">
          {open && (
            <>
              <Button
                size="sm"
                disabled={busy || shown.tasks.length === 0}
                onClick={() => void run(async () => (await save(plan.id)) && act(() => ipc.plansApprove(plan.id, autonomous)))}
              >
                {t(busy ? "plans.starting" : "plans.approve")}
              </Button>
              {draft && (
                <>
                  <Button size="sm" variant="outline" disabled={busy} onClick={() => void run(() => save(plan.id))}>
                    {t("common.save")}
                  </Button>
                  <Button size="sm" variant="ghost" disabled={busy} onClick={() => edit(plan.id, null)}>
                    {t("agents.discard")}
                  </Button>
                </>
              )}
              <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run(() => act(() => ipc.plansRefuse(plan.id)))}>
                {t("plans.refuse")}
              </Button>
            </>
          )}
          {(state === "running" || state === "blocked") && (
            <Button size="sm" variant="outline" onClick={() => void act(() => ipc.plansStop(plan.id))}>
              {t("plans.stop")}
            </Button>
          )}
          {state === "stopped" && (
            <Button size="sm" disabled={busy || running} onClick={() => void run(() => act(() => ipc.plansResume(plan.id)))}>
              {t("plans.resume")}
            </Button>
          )}
          {plan.sessionId !== null && (
            <Button
              size="sm"
              variant="ghost"
              title={open ? t("plans.plannerHint") : undefined}
              onClick={() => plan.sessionId !== null && void openSession(plan.projectId, plan.sessionId)}
            >
              {t(open ? "plans.askChanges" : "plans.planner")}
            </Button>
          )}
        </div>
      </div>

      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("plans.deleteTitle", { title: plan.title })}</AlertDialogTitle>
            <AlertDialogDescription>{t("plans.deleteText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() =>
                void act(async () => {
                  await ipc.plansDelete(plan.id);
                  select(usePlans.getState().plans?.find((p) => p.id !== plan.id)?.id ?? null);
                })
              }
            >
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SectionCard>
  );
}

export function PlansPage() {
  const project = useCurrentProject();
  const setView = useUi((s) => s.setView);
  const { plans, projectId, selectedId, error, loadProject, select } = usePlans();

  useEffect(() => {
    if (project) void loadProject(project.id);
  }, [project?.id, loadProject]);

  if (!project) {
    return (
      <div className="flex flex-col items-start gap-3 p-6">
        <p className="text-muted-foreground">{t("plans.needProject")}</p>
        <Button onClick={() => setView("projects")}>{t("sessions.goToProjects")}</Button>
      </div>
    );
  }
  // Those of the former project, until the effect above has run.
  const list = projectId === project.id ? plans : null;
  const plan = list?.find((p) => p.id === selectedId) ?? null;

  return (
    <div className="grid grid-cols-[17.5rem_minmax(0,1fr)] items-start gap-4 p-4">
      <div className="flex flex-col gap-2">
        <div className="flex h-8 items-center">
          <h2 className="text-[0.9375rem] font-semibold">{t("nav.plans")}</h2>
          <Button size="sm" variant="ghost" className="ml-auto" onClick={() => select(null)}>
            <Plus /> {t("plans.new")}
          </Button>
        </div>
        {list?.length === 0 && <p className="text-muted-foreground">{t("plans.none")}</p>}
        {list?.map((p) => (
          <button
            key={p.id}
            type="button"
            aria-pressed={p.id === plan?.id}
            onClick={() => select(p.id)}
            className={cn(
              "flex flex-col gap-1.5 rounded-lg border border-border p-2.5 text-left hover:bg-accent/60",
              p.id === plan?.id && "border-primary bg-accent",
            )}
          >
            <span className="line-clamp-2 font-medium">{p.title}</span>
            <span className="flex items-center gap-2 text-xs text-muted-foreground">
              <PlanPill plan={p} />
              {p.tasks.length > 0 && (p.status === "approved" || p.status === "stopped") && `${doneCount(p)}/${p.tasks.length}`}
              <span className="ml-auto">{relativeTime(p.createdAt)}</span>
            </span>
          </button>
        ))}
      </div>
      {list && (
        <div className="flex min-w-0 flex-col gap-3">
          {error && <p className="text-destructive select-text">{error}</p>}
          {plan ? <PlanDetail key={plan.id} plan={plan} /> : <NewPlan key={project.id} />}
        </div>
      )}
    </div>
  );
}
