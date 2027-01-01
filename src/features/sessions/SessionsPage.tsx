import { AlarmClock, AlarmClockOff, Archive, ArchiveRestore, ChevronRight, Columns2, GitBranch, MessageSquarePlus, Pin, PinOff, Square, Swords, Trash2 } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Group, Panel, Separator, usePanelRef, type Layout } from "react-resizable-panels";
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
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { agentColor, agentDescription, agentName, AgentTile, answers } from "@/features/agents/identity";
import { AgyQuota } from "./AgyQuota";
import { formatDateTime, t } from "@/i18n";
import { agentModel } from "@/lib/agent-model";
import { relativeTime, sessionTitle } from "@/lib/format";
import { UnsavedTexts } from "@/features/files/UnsavedTexts";
import { DuelView } from "@/features/duels/DuelView";
import { NewDuel } from "@/features/duels/NewDuel";
import { useRequest } from "@/features/git/files";
import { ipc, type Agent, type Duel, type Session, type Worktree, type WorktreeState } from "@/lib/ipc";
import { useArrangement } from "@/lib/arrangement";
import { endedCount, isOver, withDuels } from "@/lib/duels";
import { KEYS, settings } from "@/lib/settings";
import { SNOOZE_CHOICES, snoozeTime } from "@/lib/snooze";
import { useProviders } from "@/stores/providers";
import { cn } from "@/lib/utils";
import { useCrowded } from "@/stores/preview";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { evenGrid, keepPanels, panelIds } from "@/stores/session-panels";
import { type LastModel, useSessions } from "@/stores/sessions";
import { useAgents } from "@/stores/agents";
import { useDuels } from "@/stores/duels";
import { useTerminals } from "@/stores/terminals";
import { useUi } from "@/stores/ui";
import { Inspector } from "./Inspector";
import { SessionGrid } from "./SessionGrid";
import { ModelOrigin, ModelPicker } from "./ModelPicker";
import { allowed, preferredAllowed, usualModel } from "./useChatModels";
import { useWaits } from "./waits";

const STATUS_DOT: Record<Session["status"], string> = {
  idle: "bg-muted-foreground/40",
  running: "bg-ok animate-pulse",
  error: "bg-destructive",
  cancelled: "bg-paused",
  interrupted: "bg-warn",
};

/** Will run, does not yet. */
const QUEUED_DOT = "bg-ok/40";

function NewSession({ onCancel, onStarted }: { onCancel?: () => void; onStarted(): void }) {
  const create = useSessions((s) => s.create);
  const { agents, routes } = useAgents();
  const project = useCurrentProject();
  const [agent, setAgent] = useState<Agent | null>(() => agents.find((a) => a.id === project?.preferredAgentId) ?? null);
  /** Model picked here, for the agent shown. */
  const [picked, setPicked] = useState<LastModel | null>(null);
  const [usual] = useState(() => usualModel(project));
  const proposed = allowed(agentModel(agent, routes, preferredAllowed(project)), project) ?? usual;
  const choice = picked ?? proposed?.model ?? null;
  const held = useProviders((s) => s.providers.some((p) => p.id === choice?.providerId && p.kind === "antigravity"));
  const git = useProjects((s) => (s.currentId === null ? undefined : s.git[s.currentId]));
  const repo = git && !git.loading && "status" in git && git.status.state === "repo" && git.status.head !== null ? git.status : null;
  const [ownCopy, setOwnCopy] = useState(false);
  const [duel, setDuel] = useState(false);
  const setView = useUi((s) => s.setView);
  const [busy, setBusy] = useState(false);
  const error = useSessions((s) => (s.error?.sessionId === null ? s.error.text : null));
  const notCommitted = repo ? repo.changed + repo.conflicted + repo.untracked : 0;
  const submit = async () => {
    if (!choice) return;
    setBusy(true);
    const made = await create(choice.providerId, choice.model, agent?.id ?? null, ownCopy && repo !== null);
    setBusy(false);
    // Prepared in a terminal of the user, who sees it and can stop it.
    if (made?.worktree && project?.id === made.projectId && project.setupCommand)
      useTerminals.getState().prepare(project, made.id, project.setupCommand);
  };
  const title = (
    <div className="flex items-center gap-3">
      <h2 className="text-[0.9375rem] font-semibold">{t(duel ? "duels.new" : "sessions.new")}</h2>
      {repo && (
        <div className="flex rounded-md border border-border p-0.5">
          {[false, true].map((on) => (
            <button
              key={String(on)}
              type="button"
              aria-pressed={duel === on}
              title={on ? t("duels.intro") : undefined}
              onClick={() => setDuel(on)}
              className={cn("flex items-center gap-1.5 rounded px-2.5 py-0.5 text-xs text-muted-foreground hover:text-foreground", duel === on && "bg-accent text-foreground")}
            >
              {on && <Swords className="size-3.5" />} {t(on ? "duels.duel" : "duels.oneSession")}
            </button>
          ))}
        </div>
      )}
    </div>
  );
  if (duel && repo)
    return (
      <div className="flex h-full flex-col gap-3 p-6">
        {title}
        <NewDuel onCancel={onCancel} onStarted={onStarted} />
      </div>
    );
  return (
    <div className="flex h-full flex-col gap-3 p-6">
      {title}
      {!project && (
        <p className="rounded-lg border border-border bg-card/60 px-3 py-2">
          {t("sessions.withoutProject")}{" "}
          <button type="button" className="text-primary hover:underline" onClick={() => setView("projects")}>
            {t("sessions.goToProjects")}
          </button>
        </p>
      )}
      <p className="text-muted-foreground">{t("sessions.chooseAgent")}</p>
      <div className="grid min-h-0 grid-cols-[repeat(auto-fill,minmax(14.375rem,1fr))] gap-2 overflow-y-auto">
        {[null, ...agents].map((a) => {
          const on = agent?.id === a?.id;
          return (
            <button
              key={a?.id ?? 0}
              type="button"
              aria-pressed={on}
              onClick={() => {
                setAgent(a);
                setPicked(null);
              }}
              style={on ? { borderColor: agentColor(a?.role ?? null, a) } : undefined}
              className={cn("flex items-start gap-2.5 rounded-lg border p-2.5 text-left hover:bg-accent/60", on && "bg-accent")}
            >
              <AgentTile role={a?.role ?? null} look={a} className="size-7" />
              <span className="flex min-w-0 flex-col">
                <span className="truncate font-medium">{agentName(a)}</span>
                <span className="line-clamp-2 text-xs text-muted-foreground">
                  {a ? agentDescription(a) : t("agents.assistantDescription")}
                </span>
              </span>
            </button>
          );
        })}
      </div>
      {repo && (
        <label className="flex items-start gap-2">
          <input type="checkbox" checked={ownCopy} onChange={(e) => setOwnCopy(e.target.checked)} className="mt-0.5 accent-primary" />
          <span>
            {t("sessions.ownCopy")}
            <span className="block text-xs text-muted-foreground">{t("sessions.ownCopyHint")}</span>
            {ownCopy && project?.setupCommand && (
              <span className="block text-xs text-muted-foreground">
                {t("sessions.setupWillRun")} <code className="font-mono">{project.setupCommand}</code>
              </span>
            )}
            {ownCopy && notCommitted > 0 && (
              <span className="block text-xs text-warn">{t("sessions.notInCopy", { count: notCommitted })}</span>
            )}
          </span>
        </label>
      )}
      <p className="text-muted-foreground">{t("sessions.chooseModel")}</p>
      <div className="flex items-center gap-2">
        {/* An agent itself, which works in a folder. */}
        <ModelPicker value={choice} onChange={setPicked} className="h-8 max-w-[26.25rem] text-[0.8125rem]" agy={project && !agent ? "with" : "without"} localOnly={project?.localOnly} />
        <Button disabled={!choice || busy} onClick={() => void submit()}>
          {t(busy && ownCopy ? "sessions.copying" : "common.create")}
        </Button>
        {onCancel && (
          <Button variant="ghost" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
        )}
      </div>
      {held && (
        <div className="flex max-w-[45rem] flex-col gap-1.5 rounded-lg border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
          <p>{t("antigravity.rules")}</p>
          <p>{t("antigravity.privacy")}</p>
          <AgyQuota />
        </div>
      )}
      {choice && !held && <ModelOrigin source={picked ? null : (proposed?.source ?? null)} role={agent?.role} />}
      {error && <p className="text-xs text-destructive select-text">{error}</p>}
    </div>
  );
}

export const losesFiles = (s: WorktreeState) => s.changes > 0 || s.ignored.length > 0 || s.submodules;

/** What deleting the session does to its copy of the project. */
export function CopyWarning({ state, copy }: { state: WorktreeState; copy: Worktree }) {
  const { branch } = copy;
  if (state.unreachable) return <p className="text-xs break-words text-warn">{t("sessions.deleteUnreachable", { path: copy.top })}</p>;
  const shown = state.ignored.slice(0, 5).join(", ") + (state.ignored.length > 5 ? "…" : "");
  return (
    <div className="flex flex-col gap-1 text-xs">
      {state.changes > 0 && <p className="text-warn">{t("sessions.deleteLoses", { count: state.changes })}</p>}
      {state.ignored.length > 0 && <p className="break-words text-warn">{t("sessions.deleteIgnored", { files: shown })}</p>}
      {state.submodules && <p className="text-warn">{t("sessions.deleteSubmodules")}</p>}
      {state.commits > 0 && <p className="text-muted-foreground">{t("sessions.deleteKeeps", { count: state.commits, branch })}</p>}
      {!losesFiles(state) && state.commits === 0 && <p className="text-muted-foreground">{t("sessions.deleteCopy")}</p>}
    </div>
  );
}

type View = "focus" | "grid";

/** Shows a session where it is: its panel may have been scrolled away, or its end, where it asks its questions. */
function reveal(id: number, toEnd: boolean) {
  const { selectedId, select } = useSessions.getState();
  useDuels.getState().show(null);
  const shown = document.querySelector(`[data-conversation="${id}"]`);
  if (toEnd) shown?.querySelector("[data-messages]")?.scrollTo({ top: Number.MAX_SAFE_INTEGER });
  if (toEnd || id === selectedId) shown?.scrollIntoView({ block: "nearest", inline: "nearest" });
  void select(id);
}

/** What runs, only the states that exist now. A click shows the sessions of a state one after the other. */
function Counts({ onShow }: { onShow(): void }) {
  const { sessions, queued, retries } = useSessions(useShallow((s) => ({ sessions: s.sessions, queued: s.queued, retries: s.retries })));
  const running = sessions.filter((s) => s.status === "running");
  const awaiting = running.filter((s) => s.awaiting);
  const waits = running.filter((s) => !s.awaiting && queued.has(s.id));
  const busy = running.filter((s) => !s.awaiting && s.id in retries);
  const shown = [
    { of: running.filter((s) => !awaiting.includes(s) && !waits.includes(s)), label: t("sessions.status.running"), dot: STATUS_DOT.running },
    { of: awaiting, label: t("sessions.awaiting"), dot: "bg-warn animate-pulse" },
    { of: waits, label: t("sessions.queued"), dot: QUEUED_DOT },
    { of: busy, label: t("sessions.busy"), dot: QUEUED_DOT },
  ].filter((x) => x.of.length > 0);
  if (shown.length === 0) return null;
  return (
    <div className="flex shrink-0 flex-col gap-0.5 border-b border-border px-3 py-1.5 text-[0.6875rem] text-muted-foreground">
      {shown.map((x) => (
        <button
          key={x.label}
          type="button"
          title={t("sessions.showNext")}
          onClick={() => {
            const at = x.of.findIndex((s) => s.id === useSessions.getState().selectedId);
            reveal(x.of[(at + 1) % x.of.length].id, true);
            onShow();
          }}
          className="flex items-center gap-2 text-left hover:text-foreground"
        >
          <span className={cn("size-1.5 shrink-0 rounded-full", x.dot)} /> {x.of.length} · {x.label}
        </button>
      ))}
    </div>
  );
}

/** `onShow`: a session was chosen, maybe the one already selected. */
function SessionList({ view, onView, onNew, onShow }: { view: View; onView(v: View): void; onNew(): void; onShow(): void }) {
  const { sessions, selectedId, grid } = useSessions(useShallow((s) => ({ sessions: s.sessions, selectedId: s.selectedId, grid: s.grid })));
  const panels = panelIds(grid);
  const waits = useWaits();
  const { remove, setPinned, setArchived, setSnoozed } = useSessions.getState();
  const { duels, shownId } = useDuels(useShallow((s) => ({ duels: s.duels, shownId: s.shownId })));
  const [foldedDuels, setFoldedDuels] = useState<ReadonlySet<number>>(new Set());
  const [confirm, setConfirm] = useState<Session | null>(null);
  const [showArchived, setShowArchived] = useState(false);
  const [showSnoozed, setShowSnoozed] = useState(false);
  /** Session whose menu of times is open: its buttons stay shown. */
  const [snoozing, setSnoozing] = useState<number | null>(null);
  const archived = sessions.filter((s) => s.archived);
  const snoozed = sessions.filter((s) => !s.archived && s.snoozedUntil !== null);
  const folded = (label: string, open: boolean, toggle: () => void) => (
    <li>
      <button
        type="button"
        aria-expanded={open}
        onClick={toggle}
        className="flex w-full items-center gap-1 px-3 pt-2 pb-1 text-[0.6875rem] font-medium text-muted-foreground hover:text-foreground"
      >
        <ChevronRight className={cn("size-3.5 transition-transform", open && "rotate-90")} />
        {label}
      </button>
    </li>
  );
  const action = "rounded p-0.5 text-muted-foreground hover:text-foreground disabled:opacity-40";

  const duelRow = (d: Duel, own: Session[]) => {
    const open = !foldedDuels.has(d.id);
    const winner = d.contestants.find((c) => c.number === d.winner);
    const asks = own.some((s) => s.awaiting);
    return (
      <li key={`duel ${d.id}`}>
        <div className={cn("flex items-start hover:bg-accent/60", shownId === d.id && "bg-primary/10")}>
          <button
            type="button"
            aria-expanded={open}
            aria-label={t("duels.fold")}
            onClick={() => setFoldedDuels((all) => new Set(open ? [...all, d.id] : [...all].filter((id) => id !== d.id)))}
            className="mt-1.5 ml-1 rounded text-muted-foreground hover:text-foreground"
          >
            <ChevronRight className={cn("size-3.5 transition-transform", open && "rotate-90")} />
          </button>
          <button type="button" title={d.title} onClick={() => useDuels.getState().show(d.id)} className="flex min-w-0 flex-1 flex-col gap-0.5 py-1.5 pr-3 pl-1 text-left">
            <span className="flex w-full items-center gap-1.5">
              <Swords className={cn("size-3.5 shrink-0", isOver(d) ? "text-muted-foreground" : asks ? "animate-pulse text-warn" : "animate-pulse text-ok")} />
              <span className="truncate">{d.title}</span>
            </span>
            <span className="w-full truncate text-[0.6875rem] text-muted-foreground">
              {t("duels.duel")} · {winner ? t("duels.won", { model: winner.model }) : t("duels.progress", { done: endedCount(d), total: d.contestants.length })}
            </span>
          </button>
        </div>
        {open && own.length > 0 && <ul className="ml-3 border-l border-border">{own.map(row)}</ul>}
      </li>
    );
  };
  const row = (s: Session) => (
    <li key={s.id} className="group relative">
      <button
        type="button"
        onClick={() => {
          reveal(s.id, false);
          onShow();
        }}
        title={[
          sessionTitle(s.title),
          `${answers(s)} · ${s.model} · ${waits(s.id) ?? t(`sessions.status.${s.status}`)}`,
          s.worktree && t("sessions.inCopy", { branch: s.worktree.branch }),
        ]
          .filter(Boolean)
          .join("\n")}
        className={cn(
          "flex w-full flex-col gap-0.5 px-3 py-1.5 text-left hover:bg-accent/60",
          s.id === selectedId && shownId === null ? "bg-primary/10" : view === "grid" && panels.includes(s.id) && "bg-accent/40",
        )}
      >
        <span className="flex items-center gap-2">
          <span className={cn("size-1.5 shrink-0 rounded-full", s.awaiting ? "bg-warn animate-pulse" : waits(s.id) ? QUEUED_DOT : STATUS_DOT[s.status])} />
          {s.pinned && <Pin className="-ml-1 size-3 shrink-0 text-muted-foreground" aria-label={t("sessions.pin")} />}
          {/* Before the title: at the end, the buttons of the row cover it. */}
          {s.worktree && <GitBranch className="-ml-0.5 size-3.5 shrink-0 text-muted-foreground" aria-label={t("sessions.inCopy", { branch: s.worktree.branch })} />}
          <span className="truncate pr-5">{sessionTitle(s.title)}</span>
        </span>
        <span className="truncate pl-3.5 text-[0.6875rem] text-muted-foreground">
          {s.awaiting ? (
            <span className="text-warn">{t("sessions.awaiting")}</span>
          ) : waits(s.id) ? (
            waits(s.id)
          ) : s.snoozedUntil ? (
            t("sessions.snoozedUntil", { time: formatDateTime(s.snoozedUntil) })
          ) : (
            [s.antigravity ? "Antigravity" : s.agent?.name, s.model].filter(Boolean).join(" · ")
          )}{" "}
          ·{" "}
          {relativeTime(s.updatedAt)}
        </span>
      </button>
      <div
        className={cn(
          "absolute top-1 right-1.5 hidden items-center gap-0.5 rounded-md bg-popover px-0.5 shadow-sm group-hover:flex",
          snoozing === s.id && "flex",
        )}
      >
        {!s.archived &&
          (s.snoozedUntil ? (
            <button type="button" title={t("sessions.wake")} onClick={() => void setSnoozed(s.id, null)} className={action}>
              <AlarmClockOff className="size-3.5" />
            </button>
          ) : (
            <DropdownMenu open={snoozing === s.id} onOpenChange={(o) => setSnoozing(o ? s.id : null)}>
              <DropdownMenuTrigger asChild>
                <button
                  type="button"
                  title={t(s.status === "running" ? "sessions.snoozeRunning" : "sessions.snooze")}
                  disabled={s.status === "running"}
                  className={action}
                >
                  <AlarmClock className="size-3.5" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="w-auto">
                {SNOOZE_CHOICES.map((c) => {
                  const at = snoozeTime(c, new Date());
                  return (
                    <DropdownMenuItem key={c} onSelect={() => void setSnoozed(s.id, at.toISOString())}>
                      <span className="flex-1">{t(`sessions.snoozeChoices.${c}`)}</span>
                      <span className="ml-4 text-xs text-muted-foreground">{at.toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" })}</span>
                    </DropdownMenuItem>
                  );
                })}
              </DropdownMenuContent>
            </DropdownMenu>
          ))}
        {!s.archived && !s.snoozedUntil && (
          <button type="button" title={t(s.pinned ? "sessions.unpin" : "sessions.pin")} onClick={() => void setPinned(s.id, !s.pinned)} className={action}>
            {s.pinned ? <PinOff className="size-3.5" /> : <Pin className="size-3.5" />}
          </button>
        )}
        <button
          type="button"
          title={t(s.archived ? "sessions.unarchive" : s.status === "running" ? "sessions.archiveRunning" : "sessions.archive")}
          disabled={!s.archived && s.status === "running"}
          onClick={() => void setArchived(s.id, !s.archived)}
          className={action}
        >
          {s.archived ? <ArchiveRestore className="size-3.5" /> : <Archive className="size-3.5" />}
        </button>
        <button type="button" title={t("sessions.delete")} onClick={() => setConfirm(s)} className={cn(action, "hover:text-destructive")}>
          <Trash2 className="size-3.5" />
        </button>
      </div>
    </li>
  );
  const copy = useRequest(confirm?.worktree ? () => ipc.sessionsWorktree(confirm.id) : null, [confirm?.id]);
  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border pr-1 pl-3">
        <span className="min-w-0 flex-1 truncate font-medium">{t("sessions.title")}</span>
        <div className="flex shrink-0">
          {(["focus", "grid"] as const).map((v) => (
            <Button
              key={v}
              size="icon-sm"
              variant="ghost"
              aria-pressed={view === v}
              title={v === "grid" ? `${t("sessions.grid")}\n${t("sessions.gridHint")}` : t("sessions.focus")}
              className={cn(view === v && "text-primary")}
              onClick={() => onView(v)}
            >
              {v === "grid" ? <Columns2 /> : <Square />}
            </Button>
          ))}
        </div>
        <Button size="sm" variant="ghost" onClick={onNew} title={t("sessions.new")}>
          <MessageSquarePlus /> {t("sessions.newShort")}
        </Button>
      </div>
      <Counts onShow={onShow} />
      <ul className="min-h-0 flex-1 overflow-y-auto py-1">
        {withDuels(
          sessions.filter((s) => !s.archived && s.snoozedUntil === null),
          duels,
        ).map((x) => ("duel" in x ? duelRow(x.duel, x.sessions) : row(x.session)))}
        {snoozed.length > 0 && folded(t("sessions.snoozed", { count: snoozed.length }), showSnoozed, () => setShowSnoozed((x) => !x))}
        {showSnoozed && snoozed.map(row)}
        {archived.length > 0 && folded(t("sessions.archived", { count: archived.length }), showArchived, () => setShowArchived((x) => !x))}
        {showArchived && archived.map(row)}
      </ul>
      <AlertDialog open={confirm !== null} onOpenChange={(o) => !o && setConfirm(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("sessions.deleteTitle", { title: sessionTitle(confirm?.title ?? "") })}</AlertDialogTitle>
            <AlertDialogDescription>
              {t("sessions.deleteText")}
              {confirm?.status === "running" && ` ${t("sessions.deleteRunning")}`}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <UnsavedTexts of={(place) => place.session !== null && place.session === confirm?.id} />
          {confirm?.worktree && copy.data && <CopyWarning state={copy.data} copy={confirm.worktree} />}
          {confirm?.worktree && copy.error && <p className="text-xs text-destructive">{copy.error}</p>}
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={Boolean(confirm?.worktree) && !copy.data}
              onClick={() => {
                if (confirm) void remove(confirm.id, copy.data ? losesFiles(copy.data) : false);
                setConfirm(null);
              }}
            >
              {t("common.delete")}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}

export function SessionsPage() {
  const project = useCurrentProject();
  const { sessions, selectedId, grid } = useSessions(useShallow((s) => ({ sessions: s.sessions, selectedId: s.selectedId, grid: s.grid })));
  const { loadProject, select } = useSessions.getState();
  const [view, setView_] = useState<View>(() => settings.get<View>(KEYS.sessionsView, "focus"));
  const setView = (v: View) => {
    settings.set(KEYS.sessionsView, v);
    setView_(v);
  };
  const changeView = (v: View) => {
    setView(v);
    if (v === "grid") useSessions.getState().showPanels();
  };
  const [creating, setCreating] = useState(false);
  const { listSide, inspectorSide, inspector: wanted } = useArrangement();
  const noInspector = useCrowded() || !wanted;
  const listRef = usePanelRef();
  const inspectorRef = usePanelRef();
  const [oldLayout] = useState(() =>
    settings.get<number | null>(KEYS.sessionsWidth, null) === null ? settings.get<Layout | undefined>(KEYS.workspaceLayout, undefined) : undefined,
  );
  // With other columns or in another order, the library goes back to older sizes.
  useLayoutEffect(() => {
    const list = settings.get<number | null>(KEYS.sessionsWidth, null);
    const details = settings.get<number | null>(KEYS.inspectorWidth, null);
    // Once the library has laid the panels out again, before the screen is drawn.
    queueMicrotask(() => {
      if (list !== null) listRef.current?.resize(list);
      if (details !== null) inspectorRef.current?.resize(details);
    });
  }, [noInspector, listSide, inspectorSide, listRef, inspectorRef]);
  const selected = sessions.find((s) => s.id === selectedId) ?? null;
  const shown = view === "grid" ? keepPanels(grid, (id) => sessions.some((s) => s.id === id)) : evenGrid(selected ? [selected.id] : []);

  useEffect(() => {
    void loadProject(project?.id ?? null);
    void useDuels.getState().loadProject(project?.id ?? null);
  }, [project?.id, loadProject]);
  const duel = useDuels((s) => s.duels.find((d) => d.id === s.shownId));
  useEffect(() => setCreating(false), [selectedId, duel?.id]);
  // Another session chosen elsewhere (dashboard, search…) takes the place of the duel.
  const before = useRef(selectedId);
  useEffect(() => {
    if (before.current !== null && selectedId !== null && before.current !== selectedId) useDuels.getState().show(null);
    before.current = selectedId;
  }, [selectedId]);

  const separator = <Separator className="w-px bg-border transition-colors data-[separator]:hover:bg-primary/60" />;
  const list = (
    <>
      {listSide === "right" && separator}
      <Panel id="sessions" panelRef={listRef} defaultSize={settings.get<number | string>(KEYS.sessionsWidth, "14.375rem")} minSize={170} maxSize={380} groupResizeBehavior="preserve-pixel-size">
        <SessionList view={view} onView={changeView} onNew={() => setCreating(true)} onShow={() => setCreating(false)} />
      </Panel>
      {listSide === "left" && separator}
    </>
  );
  const inspector = !noInspector && (
    <>
      {inspectorSide === "right" && separator}
      <Panel id="inspector" panelRef={inspectorRef} defaultSize={settings.get<number | string>(KEYS.inspectorWidth, "18.75rem")} minSize={220} maxSize={560} groupResizeBehavior="preserve-pixel-size">
        <Inspector session={creating || duel ? null : selected} />
      </Panel>
      {inspectorSide === "left" && separator}
    </>
  );

  return (
    <Group
      id="workspace"
      className="h-full"
      defaultLayout={oldLayout}
      onLayoutChanged={(_, meta) => {
        if (!meta.isUserInteraction) return;
        // The sizes on screen are still the old ones here.
        requestAnimationFrame(() => {
          if (listRef.current) settings.set(KEYS.sessionsWidth, Math.round(listRef.current.getSize().inPixels));
          if (inspectorRef.current) settings.set(KEYS.inspectorWidth, Math.round(inspectorRef.current.getSize().inPixels));
        });
      }}
    >
      {listSide === "left" && list}
      {inspectorSide === "left" && inspector}
      <Panel id="conversation" minSize={380}>
        {duel && !creating ? (
          <DuelView
            key={duel.id}
            duel={duel}
            onOpen={(id) => {
              useDuels.getState().show(null);
              void select(id);
            }}
            onTogether={(ids) => {
              useDuels.getState().show(null);
              useSessions.getState().showTogether(ids);
              setView("grid");
            }}
          />
        ) : creating || !selected ? (
          <NewSession key={project?.id ?? 0} onCancel={selected || duel ? () => setCreating(false) : undefined} onStarted={() => setCreating(false)} />
        ) : (
          <SessionGrid
            grid={shown}
            sessions={sessions}
            onEnlarge={(id) => {
              void select(id);
              changeView("focus");
            }}
          />
        )}
      </Panel>
      {inspectorSide === "right" && inspector}
      {listSide === "right" && list}
    </Group>
  );
}
