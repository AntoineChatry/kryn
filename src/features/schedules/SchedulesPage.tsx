import { CalendarClock, Pencil, Play, Plus, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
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
import { StatusPill } from "@/components/ui/status-pill";
import { Switch } from "@/components/ui/switch";
import { openSession } from "@/features/sessions/ActiveSessions";
import { useSessionStatus } from "@/features/sessions/Conversation";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { forAlone, preferredAlone, usualModel } from "@/features/sessions/useChatModels";
import { formatDateTime, formatNumber, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { agentModel } from "@/lib/agent-model";
import { formatCost, totalCost } from "@/lib/cost";
import { ipc, type Schedule, type ScheduleRun } from "@/lib/ipc";
import { dateValue, dayName, EVERY_DAY, WEEK, whenText } from "@/lib/schedules";
import { cn } from "@/lib/utils";
import { useAgents } from "@/stores/agents";
import { useCosts } from "@/stores/costs";
import { useProjects } from "@/stores/projects";
import { useProviders } from "@/stores/providers";
import { useSchedules } from "@/stores/schedules";
import { type LastModel, useSessions } from "@/stores/sessions";

const field = "h-8 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring";

export function SchedulesPage() {
  const { schedules, error, refresh } = useSchedules();
  const projects = useProjects((s) => s.projects);
  const tick = useSessions((s) => s.statusTick);
  /** Being written: a task, or a new one. */
  const [editing, setEditing] = useState<Schedule | "new" | null>(null);
  useEffect(() => void refresh(), [refresh, tick]);

  return (
    <div className="mx-auto flex max-w-[62.5rem] flex-col gap-3 p-4">
      <div className="flex items-start gap-3">
        <p className="flex-1 text-muted-foreground">{t("schedules.intro")}</p>
        <Button size="sm" disabled={editing !== null || projects.length === 0} onClick={() => setEditing("new")}>
          <Plus /> {t("schedules.new")}
        </Button>
      </div>
      {error && <p className="text-xs text-destructive select-text">{error}</p>}
      {editing && <Editor key={editing === "new" ? 0 : editing.id} edited={editing === "new" ? null : editing} onClose={() => setEditing(null)} />}
      {schedules?.length === 0 && !editing && (
        <p className="text-muted-foreground">{t(projects.length === 0 ? "schedules.noProject" : "schedules.none")}</p>
      )}
      {schedules?.map((s) => editing !== null && editing !== "new" && editing.id === s.id ? null : (
        <Card key={s.id} s={s} onEdit={() => setEditing(s)} canEdit={editing === null} />
      ))}
    </div>
  );
}

function Card({ s, canEdit, onEdit }: { s: Schedule; canEdit: boolean; onEdit(): void }) {
  const act = useSchedules((x) => x.act);
  const project = useProjects((x) => x.projects.find((p) => p.id === s.projectId));
  const agent = useAgents((x) => x.agents.find((a) => a.id === s.agentId));
  const [busy, setBusy] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const run = async () => {
    setBusy(true);
    await act(() => ipc.schedulesRun(s.id));
    setBusy(false);
  };
  const over = s.days === 0 && s.nextAt === null && !s.paused;
  return (
    <SectionCard
      icon={CalendarClock}
      title={s.name}
      actions={
        <>
          <Button size="xs" variant="ghost" disabled={busy} onClick={() => void run()}>
            <Play /> {t("schedules.runNow")}
          </Button>
          <Button size="xs" variant="ghost" disabled={!canEdit} onClick={onEdit} title={t("schedules.edit")} aria-label={t("schedules.edit")}>
            <Pencil />
          </Button>
          <Button size="xs" variant="ghost" onClick={() => setConfirm(true)} title={t("common.delete")} aria-label={t("common.delete")}>
            <Trash2 />
          </Button>
          {!over && (
            <Switch checked={!s.paused} label={t(s.paused ? "schedules.resume" : "schedules.pause")} onChange={(on) => void act(() => ipc.schedulesSetPaused(s.id, !on))} />
          )}
        </>
      }
    >
      <div className="flex flex-col gap-2 px-3 py-2.5 text-xs">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <span className="text-[0.8125rem] font-medium">{whenText(s)}</span>
          <span className="text-muted-foreground">
            {s.paused ? t("schedules.paused") : s.nextAt ? t("schedules.next", { at: formatDateTime(s.nextAt) }) : t("schedules.over")}
          </span>
          <span className="ml-auto text-muted-foreground">
            {project?.name} · {s.agentId === null ? "Assistant" : (agent?.name ?? t("schedules.agentGone"))} · {s.model}
          </span>
        </div>
        <p className="line-clamp-2 break-words whitespace-pre-wrap text-muted-foreground select-text">{s.prompt}</p>
        {s.missedAt && (
          <div className="flex flex-wrap items-center gap-2 rounded-md border border-warn/40 bg-warn/10 px-2 py-1.5">
            <span className="flex-1">{t("schedules.missed", { at: formatDateTime(s.missedAt) })}</span>
            <Button size="xs" disabled={busy} onClick={() => void run()}>
              {t("schedules.launch")}
            </Button>
            <Button size="xs" variant="ghost" onClick={() => void act(() => ipc.schedulesDismiss(s.id))}>
              {t("schedules.dismiss")}
            </Button>
          </div>
        )}
        {s.lastError && <p className="text-destructive select-text">{translateMessage(s.lastError)}</p>}
        {s.runs.length > 0 && (
          <ul className="flex flex-col">
            {s.runs.map((r) => (
              <RunLine key={r.session.id} run={r} />
            ))}
          </ul>
        )}
      </div>
      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("schedules.deleteTitle", { name: s.name })}</AlertDialogTitle>
            <AlertDialogDescription>{t("schedules.deleteText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => void act(() => ipc.schedulesDelete(s.id))}>
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </SectionCard>
  );
}

function RunLine({ run: { session, uses } }: { run: ScheduleRun }) {
  const status = useSessionStatus(session);
  const costs = useCosts((s) => s.costs);
  const providers = useProviders((s) => s.providers);
  const tokens = uses.reduce((n, u) => n + (u.metrics?.promptTokens ?? 0) + (u.metrics?.completionTokens ?? 0), 0);
  const spent = costs.enabled ? totalCost(uses, costs.prices, providers) : null;
  return (
    <li>
      <button type="button" onClick={() => void openSession(session)} className="flex w-full items-center gap-3 rounded px-1 py-1 text-left hover:bg-accent">
        <span className="w-[9.375rem] shrink-0">{formatDateTime(session.createdAt)}</span>
        <StatusPill tone={session.status === "idle" ? "done" : status.tone} label={session.status === "idle" ? t("schedules.finished") : status.label} />
        <span className="ml-auto text-muted-foreground">
          {tokens > 0 && t("schedules.tokens", { n: formatNumber(tokens) })}
          {spent && spent.total > 0 && ` · ~${formatCost(spent.total, costs.currency, formatNumber)}`}
        </span>
      </button>
    </li>
  );
}

function Editor({ edited, onClose }: { edited: Schedule | null; onClose(): void }) {
  const act = useSchedules((s) => s.act);
  const { agents, routes } = useAgents();
  const { projects, currentId } = useProjects();
  const [projectId, setProjectId] = useState(edited?.projectId ?? currentId ?? projects[0]?.id ?? 0);
  const [name, setName] = useState(edited?.name ?? "");
  const [prompt, setPrompt] = useState(edited?.prompt ?? "");
  const [agentId, setAgentId] = useState(edited?.agentId ?? null);
  const [picked, setPicked] = useState<LastModel | null>(edited && { providerId: edited.providerId, model: edited.model });
  const project = preferredAlone(projects.find((p) => p.id === projectId));
  const usual = usualModel(project);
  const [days, setDays] = useState(edited?.days ?? EVERY_DAY);
  const [time, setTime] = useState(edited?.time ?? "09:00");
  const [tomorrow] = useState(() => new Date(Date.now() + 86_400_000));
  const [date, setDate] = useState(edited?.date ?? dateValue(tomorrow));
  /** Kept apart from `days`: no day chosen is not "once". */
  const [once, setOnce] = useState(edited?.days === 0);
  const [busy, setBusy] = useState(false);
  const agent = agents.find((a) => a.id === agentId) ?? null;
  const choice = picked ?? forAlone(agentModel(agent, routes, project), project)?.model ?? forAlone(usual, project)?.model ?? null;
  const level = agent?.permissionLevel ?? "confirm";
  const ready = choice !== null && name.trim() !== "" && prompt.trim() !== "" && time !== "" && (once ? date !== "" : days !== 0);
  const submit = async () => {
    if (!ready) return;
    setBusy(true);
    const input = { id: edited?.id ?? null, projectId, name, prompt, agentId, ...choice, days: once ? 0 : days, time, date: once ? date : null };
    const saved = await act(() => ipc.schedulesSave(input));
    setBusy(false);
    if (saved) onClose();
  };
  return (
    <SectionCard icon={CalendarClock} title={t(edited ? "schedules.edit" : "schedules.new")}>
      <form
        className="flex flex-col gap-3 p-3"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <div className="flex gap-2">
          <Input autoFocus value={name} maxLength={80} aria-label={t("schedules.name")} placeholder={t("schedules.name")} onChange={(e) => setName(e.target.value)} className="select-text" />
          <select aria-label={t("schedules.project")} value={projectId} onChange={(e) => setProjectId(Number(e.target.value))} className={cn(field, "max-w-[15rem]")}>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </div>
        <textarea
          value={prompt}
          rows={5}
          maxLength={20_000}
          aria-label={t("schedules.prompt")}
          placeholder={t("schedules.promptHint")}
          onChange={(e) => setPrompt(e.target.value)}
          className="w-full resize-y rounded-md border border-input bg-input/30 px-2.5 py-2 leading-relaxed outline-none select-text focus-visible:border-ring"
        />
        <div className="flex flex-wrap items-center gap-2">
          <select aria-label={t("schedules.repeat")} value={once ? "once" : "days"} onChange={(e) => {
            setOnce(e.target.value === "once");
            if (days === 0) setDays(EVERY_DAY);
          }} className={field}>
            <option value="days">{t("schedules.repeated")}</option>
            <option value="once">{t("schedules.once")}</option>
          </select>
          {once ? (
            <input type="date" aria-label={t("schedules.date")} value={date} min={dateValue(new Date())} onChange={(e) => setDate(e.target.value)} className={field} />
          ) : (
            <span className="flex gap-1">
              {WEEK.map((d) => (
                <button
                  key={d}
                  type="button"
                  aria-pressed={(days & (1 << d)) !== 0}
                  aria-label={dayName(d, "long")}
                  onClick={() => setDays(days ^ (1 << d))}
                  className={cn("h-8 min-w-10 rounded-md border border-input px-1.5 text-xs text-muted-foreground", days & (1 << d) && "border-primary bg-primary/15 text-foreground")}
                >
                  {dayName(d, "short")}
                </button>
              ))}
            </span>
          )}
          <input type="time" aria-label={t("schedules.time")} value={time} onChange={(e) => setTime(e.target.value)} className={field} />
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <select aria-label={t("inspector.agent")} value={agentId ?? ""} onChange={(e) => {
            setAgentId(e.target.value ? Number(e.target.value) : null);
            setPicked(null);
          }} className={field}>
            <option value="">Assistant</option>
            {agentId !== null && !agent && <option value={agentId}>{t("schedules.agentGone")}</option>}
            {agents.map((a) => (
              <option key={a.id} value={a.id}>
                {a.name}
              </option>
            ))}
          </select>
          <ModelPicker value={choice} onChange={setPicked} className="h-8" agy="alone" localOnly={project?.localOnly} />
        </div>
        <p className={cn("text-xs", level === "autonomous" ? "text-warn" : "text-muted-foreground")}>
          {t("chat.permissionLevel")}: {t(`chat.${level}`)}. {t(`schedules.level.${level}`)}
        </p>
        <p className="text-xs text-muted-foreground">{t("schedules.hint")}</p>
        <div className="flex gap-2">
          <Button type="submit" size="sm" disabled={busy || !ready}>
            {t("common.save")}
          </Button>
          <Button type="button" size="sm" variant="ghost" onClick={onClose}>
            {t("common.cancel")}
          </Button>
        </div>
      </form>
    </SectionCard>
  );
}
