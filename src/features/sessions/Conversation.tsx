import { Brain, Download, FileText, Image as ImageIcon, Maximize2, Paperclip, Pencil, Send, Square, SquareTerminal, X } from "lucide-react";
import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { CopyButton } from "@/components/CopyButton";
import { Markdown } from "@/components/Markdown";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { agentName, AgentTile, answers } from "@/features/agents/identity";
import { useRequest } from "@/features/git/files";
import { answerCost, formatCost, priceOf, providerOf } from "@/lib/cost";
import { formatNumber, formatTime, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { formatBytes, sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type AttachmentMeta, type ExportFormat, type PickedAttachments, type Message, type Session, type PermissionLevel } from "@/lib/ipc";
import { mentioned, named } from "@/lib/mention";
import { pastedPaths, type PastedPaths } from "@/lib/pasted-paths";
import { expand, written, type SlashCommand } from "@/lib/slash";
import { summaryInstruction } from "@/lib/summary";
import { useChecks } from "@/stores/checks";
import { atWork, useLoops } from "@/stores/loops";
import { ASK_AGENT, hasSkills, isExternal } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useAgents } from "@/stores/agents";
import { useCosts } from "@/stores/costs";
import { useProviders } from "@/stores/providers";
import { useCurrentProject, useProjects } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";
import { AGENT_TAB, useTerminals } from "@/stores/terminals";
import { keepUnsent, saveUnsent, unsent } from "@/stores/unsent";
import { useCommands } from "./AgentTerminal";
import { AgyQuota } from "./AgyQuota";
import { ChatgptPlan } from "./ChatgptPlan";
import { ContextGauge, useContextLength } from "./ContextGauge";
import { GiveProject } from "./GiveProject";
import { ToolUpdates, UpdateTools } from "./UpdateTools";
import { McpOffers } from "./McpOffers";
import { Answerer, useMentions } from "./Mention";
import { useSlashCommands } from "./Slash";
import { ModelPicker } from "./ModelPicker";
import { PasswordOffer } from "./PasswordOffer";
import { PathOffer } from "./PathOffer";
import { RestartFrom } from "./RestartFrom";
import { CheckButton, CheckPanel, startCheck } from "./ProjectCheck";
import { LoopButton, LoopForm, LoopPanel, type LoopOffer } from "./UntilPasses";
import { pasted, useFileDrop } from "@/features/sessions/incoming";
import { useFound, useFoundPlace } from "@/features/sessions/found";
import { useShownMessages } from "@/features/sessions/shown";
import { SideButton, SideChat } from "./SideChat";
import { Summarizing, SummaryMark, SummaryProposal } from "./Summary";
import { ToolCallView } from "./ToolCallView";
import { useSupportsTools } from "./useChatModels";
import { retryLabel } from "./waits";

const SESSION_TONE: Record<Session["status"], StatusTone> = {
  idle: "idle",
  running: "ok",
  error: "error",
  cancelled: "paused",
  interrupted: "warn",
};

/** What to show for a session: waiting for the user wins over "running". */
export function useSessionStatus(s: Session): { tone: StatusTone; label: string; title?: string } {
  const queued = useSessions((x) => x.queued.has(s.id));
  const retry = useSessions((x) => x.retries[s.id]);
  if (s.awaiting) return { tone: "warn", label: t("sessions.awaiting") };
  if (retry) return { tone: "warn", label: retryLabel(retry.at), title: `${t("sessions.retryHint")}\n${retry.error}` };
  if (queued) return { tone: "idle", label: t("sessions.queued"), title: t("sessions.queuedHint") };
  return { tone: SESSION_TONE[s.status], label: t(`sessions.status.${s.status}`) };
}

export function formatMs(ms: number | null): string {
  if (ms === null) return "—";
  return ms < 1000 ? `${ms} ms` : `${formatNumber(ms / 1000, 1)} s`;
}

function MetricsLine({ m }: { m: Message }) {
  const costs = useCosts((s) => s.costs);
  const providers = useProviders((s) => s.providers);
  const x = m.metrics;
  if (!x) return null;
  const cost = costs.enabled ? answerCost(x, priceOf(costs.prices, m.model, providerOf(providers, m.providerName))) : null;
  const parts = [
    x.completionTokens !== null && `${x.completionTokens} tokens`,
    x.tokensPerSecond !== null &&
      `${formatNumber(x.tokensPerSecond, 1)} tok/s${x.throughputSource === "measured" ? ` ${t("chat.measured")}` : ""}`,
    formatMs(x.totalMs),
    cost !== null && `~${formatCost(cost, costs.currency, formatNumber)}`,
    x.finishReason === "length" && t("chat.cut"),
  ].filter(Boolean);
  return <span>{parts.join(" · ")}</span>;
}

/** At about 4 characters each. */
const tokens = (length: number) => Math.ceil(length / 4 / 100) * 100;
const tooLong = (a: AttachmentMeta, context: number | null) => context !== null && a.text !== undefined && tokens(a.text) > context;

/** Documents that wait for their password, by session: another one may be shown while a file is read. */
const waitingForPassword = new Map<number, string[]>();

/** `context`: of the model that will get them, in tokens. */
function AttachmentChips({ items, context = null, onRemove }: { items: AttachmentMeta[]; context?: number | null; onRemove?: (path: string) => void }) {
  if (items.length === 0) return null;
  return (
    <div className="flex flex-wrap gap-1.5">
      {items.map((a) => (
        <span
          key={a.path}
          title={tooLong(a, context) ? `${a.path}\n${t("chat.tooManyTokens")}` : a.path}
          className="inline-flex items-center gap-1 rounded-md border border-border bg-accent/50 px-1.5 py-0.5 text-[0.6875rem]"
        >
          {a.mime ? <ImageIcon className="size-3.5 text-muted-foreground" /> : <FileText className="size-3.5 text-muted-foreground" />}
          {a.name}
          <span className={tooLong(a, context) ? "text-warn" : "text-muted-foreground"}>
            {formatBytes(a.size)}
            {a.text !== undefined && ` · ${t("chat.aboutTokens", { n: formatNumber(tokens(a.text)) })}`}
          </span>
          {onRemove && (
            <button type="button" title={t("common.remove")} onClick={() => onRemove(a.path)} className="text-muted-foreground hover:text-foreground">
              <X className="size-3" />
            </button>
          )}
        </span>
      ))}
    </div>
  );
}

/** Drawn again only if it changes: a long conversation has hundreds, and each piece of an answer changes one. */
export const MessageView = memo(function MessageView({ m, session, onRestarted }: { m: Message; session: Session; onRestarted(m: Message): void }) {
  if (m.role === "user") {
    return (
      <div className="group flex flex-col gap-1.5 rounded-lg bg-accent/40 px-3 py-2">
        <div className="flex items-center gap-2 text-[0.6875rem] font-medium text-muted-foreground">
          <span>
            {t(session.rootId === null ? "chat.you" : "chat.task")} · {formatTime(m.createdAt)}
          </span>
          <RestartFrom m={m} session={session} onRestarted={onRestarted} />
        </div>
        <AttachmentChips items={m.attachments} />
        {m.content && <div className="whitespace-pre-wrap select-text">{m.content}</div>}
      </div>
    );
  }
  const live = m.status === "streaming";
  return (
    <div className="flex flex-col gap-1 px-3 py-1">
      <div className="text-[0.6875rem] font-medium text-muted-foreground">
        <span className="uppercase">{m.agent ? agentName(m.agent) : answers(session)}</span> · {formatTime(m.createdAt)}
        {m.model && <span className="font-normal"> · {m.model}</span>}
        {m.providerName && <span className="font-normal"> ({m.providerName})</span>}
      </div>
      {m.reasoning && (
        <details className="rounded-md border border-border px-2 py-1 text-xs text-muted-foreground" open={live && !m.content}>
          <summary className="flex cursor-default items-center gap-1.5">
            <Brain className="size-3.5" /> {t("chat.reasoning")}
          </summary>
          <div className="mt-1 whitespace-pre-wrap select-text">{m.reasoning}</div>
        </details>
      )}
      {m.content ? (
        <Markdown text={m.content} live={live} />
      ) : (
        // With a call under way or a question, the model is not what is waited for.
        live && !m.toolCalls.some((c) => c.status === "awaiting" || c.status === "running") && <div className="text-muted-foreground">{t("chat.waiting")}</div>
      )}
      {m.toolCalls.map((c) => (
        <ToolCallView key={c.id} call={c} session={session} />
      ))}
      {m.status === "done" && !m.content && m.toolCalls.length === 0 && (
        <div className="text-xs text-muted-foreground">{t("chat.emptyAnswer")}</div>
      )}
      {live && m.content && <span className="inline-block h-3.5 w-1.5 animate-pulse bg-primary" aria-label={t("chat.generating")} />}
      {m.status === "cancelled" && <div className="text-xs text-paused">{t("chat.cancelled")}</div>}
      {m.status === "interrupted" && (
        <div className="text-xs text-warn">{t("chat.interrupted")}</div>
      )}
      {m.status === "error" && (
        <div className="rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-xs text-destructive select-text">
          {translateMessage(m.error ?? "")}
        </div>
      )}
      {m.metrics?.finishReason === "repeated" && <div className="mt-1.5 text-xs text-warn">{t("chat.repeated")}</div>}
      <div className="mt-1.5 flex items-center gap-3 text-[0.6875rem] text-muted-foreground empty:hidden">
        {!live && m.content.trim() && <CopyButton text={m.content} />}
        <MetricsLine m={m} />
      </div>
    </div>
  );
});

function Composer({ session, compact }: { session: Session; compact: boolean }) {
  const project = useCurrentProject();
  const { send, cancel, setPermissionLevel } = useSessions.getState();
  const [text, setText] = useState(() => unsent(session.id).text);
  const [attachments, setAttachments] = useState(() => unsent(session.id).attachments);
  useEffect(() => keepUnsent(session.id, { text, attachments }), [session.id, text, attachments]);
  const [notice, setNotice] = useState<string | null>(null);
  const [editingCheck, setEditingCheck] = useState(false);
  /** Command of the form "until it passes", when it is open. */
  const [loopForm, setLoopForm] = useState<LoopOffer | null>(null);
  const ref = useRef<HTMLTextAreaElement>(null);
  const selected = useSessions((s) => s.selectedId === session.id);
  const running = session.status === "running";
  const sending = useSessions((s) => s.sending.has(session.id));
  // Without a project, only the skills of the user and the MCP tools they chose.
  const alone = session.projectId === null;
  const offered = useRequest(alone ? () => ipc.sessionsTools(session.id) : null, [session.id, session.permissionLevel, session.status, session.mcpTools.join()]).data;
  const supported = useSupportsTools(session.providerId, session.model);
  const tools = supported && (alone ? offered !== null && offered.length > 0 : session.agent?.tools.length !== 0);
  const catalogue = useAgents((s) => s.tools);
  // The level only matters for an agent that can do more than read, or ask one that can.
  // Between these three, the level may change while the agent works.
  const sameTools = ["confirm", "edits", "auto"].includes(session.permissionLevel);
  const external = session.agent ? session.agent.tools.some(isExternal) : session.permissionLevel === "readonly" || offered?.some((x) => isExternal(x.name));
  const canChange =
    !session.agent || catalogue.some((x) => (x.risk !== "read" || x.name === ASK_AGENT) && session.agent?.tools.includes(x.name));

  useEffect(() => {
    // Not if the user is already typing elsewhere in this conversation.
    const here = ref.current?.closest("[data-conversation]")?.contains(document.activeElement);
    if (selected && !here) ref.current?.focus();
  }, [selected]);

  const agy = session.antigravity;
  const plan = useProviders((s) => s.providers.some((p) => p.id === session.providerId && p.kind === "chatgpt"));
  const agyOn = useProviders((s) => s.providers.some((p) => p.id === session.providerId && p.enabled));
  const agents = useAgents((s) => s.agents);
  const own = session.agent?.id ?? null;
  // Attachments wait for the end of an answer: the agent at work only gets the path.
  const names = useMentions(ref, text, setText, session, (path) => {
    if (!running) void attach(() => ipc.attachmentsDropped([path]));
  });
  const context = useContextLength(session);
  const looping = useLoops((s) => atWork(s.bySession[session.id]));
  const checking = useChecks((s) => s.bySession[session.id]?.running ?? false) || looping;
  /** An action of Kryn chosen with `/`. */
  const act = (command: SlashCommand, args = "") => {
    if (command.name === "compact") {
      if (running || looping) {
        setNotice(t("slash.compactNotNow"));
        if (args) setText(`/compact${args}`);
      } else {
        setNotice(null);
        const { instruction, rest } = summaryInstruction(args);
        setText(rest);
        void useSessions.getState().compact(session.id, instruction);
      }
      return;
    }
    if (command.name !== "check") return;
    if (running || checking) setNotice(t("slash.checkNotNow"));
    else void startCheck(session, () => setEditingCheck(true));
  };
  const slash = useSlashCommands(ref, text, setText, session.projectId, hasSkills(session), session.antigravity, act);

  const waiting = useSessions((s) => s.waiting[session.id]);
  const tell = useSessions((s) => s.tell);
  const waitsForEnd = useSessions((s) => s.waitsForEnd);
  const takeGivenBack = useSessions((s) => s.takeGivenBack);
  const givenBack = useSessions((s) => s.givenBack[session.id]);
  // Not taken by the turn (stopped, failed): back in the box, before what is being written.
  useEffect(() => {
    if (givenBack === undefined) return;
    const back = takeGivenBack(session.id);
    if (!back) return;
    setText((cur) => (cur.trim() && back.text.trim() ? `${back.text}\n\n${cur}` : back.text || cur));
    setAttachments((cur) => [...back.attachments, ...cur.filter((a) => !back.attachments.some((b) => b.path === a.path))]);
  }, [givenBack, session.id, takeGivenBack]);

  /** Returns whether the message left. */
  const submit = async (): Promise<boolean> => {
    // `/name arguments` written in full: its text is sent, or its action done.
    const typed = written(text, slash.commands);
    if (typed?.command.text === null) {
      // Only `/compact` takes something: the rest stays in the box.
      setText(typed.command.name === "compact" ? "" : typed.args);
      // As written: an empty line right after the name counts.
      act(typed.command, text.trim().slice(typed.command.name.length + 1));
      return false;
    }
    const message = typed?.command.text != null ? expand(typed.command.text, typed.args).text : text;
    if (running) {
      // Read by the model after the current step; attachments wait for the end of the turn.
      // The box empties at once: Enter twice must not give it twice.
      const told = text;
      if (!told.trim()) return false;
      setText("");
      if (!(await tell(session.id, message))) setText((cur) => (cur.trim() ? `${told}\n\n${cur}` : told));
      return false;
    }
    if (reading > 0 || (!text.trim() && attachments.length === 0)) return false;
    if (await send(session.id, message, attachments)) {
      // How the last loop ended is not about this message.
      void useLoops.getState().dismiss(session.id);
      // What was written or attached meanwhile stays.
      const restText = (cur: string) => {
        if (cur.startsWith(text)) return cur.slice(text.length);
        // A text given back meanwhile is before it.
        return cur.endsWith(`\n\n${text}`) ? cur.slice(0, -text.length - 2) : cur;
      };
      const restFiles = (cur: AttachmentMeta[]) => cur.filter((a) => !attachments.includes(a));
      setText(restText);
      setAttachments(restFiles);
      // Another view may be shown by now. Written at once: a restart must not bring it back.
      const box = unsent(session.id);
      keepUnsent(session.id, { text: restText(box.text), attachments: restFiles(box.attachments) });
      void saveUnsent(session.id);
      setNotice(null);
      return true;
    }
    return false;
  };

  const add = (more: string) => {
    setText((cur) => (cur.trim() ? `${cur.trimEnd()}\n\n${more}` : more));
    ref.current?.focus();
  };
  const join = (files: AttachmentMeta[]) => setAttachments((cur) => [...cur, ...files.filter((f) => !cur.some((c) => c.path === f.path))]);

  const shown = useRef(true);
  useEffect(() => {
    shown.current = true;
    return () => void (shown.current = false);
  }, []);
  /** What was read, for the message of this session even if another one is shown by now. */
  const take = (files: AttachmentMeta[]) => (shown.current ? join(files) : files.length > 0 && useSessions.getState().giveBack(session.id, "", files));
  /** Reading under way: a scan takes minutes, and the message must not leave without it. */
  const [reading, setReading] = useState(0);

  /** Returns whether all were attached. `wanted`: still, once they are read. */
  const attach = async (pick: () => Promise<PickedAttachments>, wanted = () => true) => {
    setReading((n) => n + 1);
    try {
      const r = await pick();
      if (!wanted()) return false;
      take(r.files);
      waitingForPassword.set(session.id, [...new Set([...(waitingForPassword.get(session.id) ?? []), ...r.locked])]);
      setLocked(waitingForPassword.get(session.id) ?? []);
      setNotice(r.errors.length ? r.errors.map((e) => translateMessage(e)).join("\n") : null);
      return r.errors.length === 0;
    } catch (e) {
      setNotice(errorMessage(e));
      return false;
    } finally {
      setReading((n) => n - 1);
    }
  };
  /** Documents that wait for their password, asked one after the other. */
  const [locked, setLocked] = useState(() => waitingForPassword.get(session.id) ?? []);
  const unlocked = (path: string) => {
    waitingForPassword.set(session.id, (waitingForPassword.get(session.id) ?? []).filter((p) => p !== path));
    setLocked(waitingForPassword.get(session.id) ?? []);
  };
  /** The path pasted last, as it is in the box. */
  const [offer, setOffer] = useState<PastedPaths | null>(null);
  const latest = useRef(text);
  useEffect(() => void (latest.current = text));
  const attachPasted = async (o: PastedPaths) => {
    // A server may be slow: the message may have been sent meanwhile, or another path pasted.
    const wanted = () => latest.current.includes(o.written);
    // Alone, it was only there to be attached. In a sentence, it stays.
    if (await attach(() => ipc.attachmentsDropped(o.paths), wanted)) setText((cur) => (cur.trim() === o.written ? "" : cur));
    setOffer((cur) => (cur === o ? null : cur));
    ref.current?.focus();
  };
  const dropping = useFileDrop(ref, (paths) => void attach(() => ipc.attachmentsDropped(paths)));

  return (
    <div className={cn("border-t border-border", compact ? "p-2" : "p-3")}>
      {notice && <p className="mb-2 text-xs whitespace-pre-wrap text-warn select-text">{notice}</p>}
      <CheckPanel
        session={session}
        editing={editingCheck}
        onEditing={setEditingCheck}
        onGiveToAgent={add}
      />
      {/* Not for `/compact` or `/check`: there would be no answer to wait for. */}
      {loopForm !== null && !running && written(text, slash.commands)?.command.text !== null && (
        <LoopForm
          session={session}
          offer={loopForm}
          withMessage={text.trim() !== "" || attachments.length > 0}
          send={submit}
          onClose={() => setLoopForm(null)}
        />
      )}
      <LoopPanel session={session} />
      {!running && !looping && <SummaryProposal session={session} />}
      {waiting && waiting.length > 0 && (
        <div className="mb-2 flex flex-col gap-1" title={t("chat.queuedHint")}>
          {waiting.map((w, i) => (
            <div key={i} className="flex items-start gap-2 rounded-md border border-dashed border-border px-2 py-1 text-xs">
              <span className="shrink-0 text-muted-foreground">{t(waitsForEnd(session.id, w) ? "chat.queuedAfter" : "chat.queued")}</span>
              <span className="line-clamp-2 whitespace-pre-wrap select-text">{w}</span>
            </div>
          ))}
        </div>
      )}
      <div className={cn("relative rounded-lg border border-input bg-input/20 focus-within:border-ring", dropping && "border-dashed border-primary bg-primary/10")}>
        {dropping && <p className="px-3 pt-2 text-xs text-primary">{t("chat.drop")}</p>}
        {names.list}
        {slash.list}
        {/* While the agent works, attachments wait for the end, and so does the offer. */}
        {offer && !running && text.includes(offer.written) && (
          <PathOffer key={offer.written} paths={offer.paths} onAttach={() => attachPasted(offer)} onClose={() => setOffer(null)} />
        )}
        {reading > 0 && <p role="status" className="px-3 pt-2 text-xs text-muted-foreground">{t("chat.readingFiles")}</p>}
        {locked.length > 0 && !running && (
          <PasswordOffer
            key={locked[0]}
            path={locked[0]}
            focus={!text.trim() || offer !== null}
            onOpened={(file) => {
              take([file]);
              unlocked(file.path);
              ref.current?.focus();
            }}
            onClose={() => unlocked(locked[0])}
          />
        )}
        {attachments.length > 0 && (
          <div className="px-2 pt-2">
            <AttachmentChips items={attachments} context={context} onRemove={(p) => setAttachments((a) => a.filter((x) => x.path !== p))} />
          </div>
        )}
        <textarea
          ref={ref}
          data-composer
          value={text}
          rows={compact ? 1 : 3}
          placeholder={t(running ? "chat.placeholderRunning" : compact ? "chat.placeholderShort" : agy ? "antigravity.placeholder" : alone ? "chat.placeholderAlone" : "chat.placeholder")}
          title={compact ? t(agy ? "antigravity.placeholder" : alone ? "chat.placeholderAlone" : "chat.placeholder") : undefined}
          {...names.input}
          {...slash.aria}
          onBlur={() => {
            names.input.onBlur();
            slash.close();
          }}
          onClick={() => {
            names.input.onClick();
            slash.close();
          }}
          onChange={(e) => {
            setText(e.target.value);
            names.moved(e.target);
            slash.moved(e.target);
          }}
          onPaste={(e) => {
            const read = pasted(e.clipboardData);
            if (!read) return setOffer(pastedPaths(e.clipboardData.getData("text/plain")));
            e.preventDefault();
            void attach(read);
          }}
          onKeyDown={(e) => {
            if (slash.key(e) || names.key(e)) return;
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void submit();
            }
          }}
          className={cn("block max-h-[min(15rem,35cqh)] w-full resize-y bg-transparent px-3 py-2 outline-none select-text placeholder:text-muted-foreground", compact ? "min-h-9" : "min-h-16")}
        />
        <Answerer agent={agy ? null : !running ? mentioned(text, agents, own) : waitsForEnd(session.id, text) ? named(text, agents) : null} session={session} />
        <div className="flex flex-wrap items-center gap-2 px-2 pb-2">
          <Button type="button" size="sm" variant="ghost" onClick={() => void attach(() => ipc.attachmentsPick(session.worktree?.path ?? project?.path ?? null))} title={t("chat.attachHint")}>
            <Paperclip /> {t("chat.attach")}
          </Button>
          <McpOffers onText={add} onAttach={(f) => join([f])} onClosed={() => ref.current?.focus()} />
          {alone ? <GiveProject session={session} /> : <CheckButton session={session} onEdit={() => setEditingCheck(true)} />}
          {!alone && tools && !agy && <LoopButton session={session} onOpen={setLoopForm} onEdit={() => setEditingCheck(true)} onError={setNotice} />}
          {!agy && <SideButton session={session} />}
          {!agy && <UpdateTools session={session} />}
          <span
            className="flex items-center gap-1.5 text-[0.6875rem] text-muted-foreground"
            title={
              agy
                ? t("antigravity.rules")
                : session.agent?.tools.length === 0
                ? t("chat.agentWithoutTools")
                : !supported
                  ? t("chat.noToolsHint")
                  : alone
                    ? t("chat.noProjectHint")
                    : session.agent
                      ? t("chat.agentToolsHint", { tools: session.agent.tools.join(", ") })
                      : t("chat.toolsHint")
            }
          >
            <AgentTile role={session.agent?.role ?? null} look={session.agent} className="size-4 rounded-sm" />
            {t(tools ? "chat.agent" : "chat.agentNoTools", { name: answers(session) })}
          </span>
          {alone && supported && external && (
            <select
              value={session.permissionLevel === "readonly" ? "readonly" : "confirm"}
              disabled={running}
              onChange={(e) => setPermissionLevel(session.id, e.target.value as PermissionLevel)}
              aria-label={t("chat.permissionLevel")}
              title={t(session.permissionLevel === "readonly" ? "chat.mcpOffHint" : "chat.mcpConfirmHint")}
              className="h-6 rounded-md border border-input bg-popover px-1.5 text-[0.6875rem] text-foreground outline-none focus:border-ring disabled:opacity-50"
            >
              <option value="readonly">{t("chat.readonly")}</option>
              <option value="confirm">{t("chat.confirm")}</option>
            </select>
          )}
          {!alone && tools && canChange && (
            <select
              value={session.permissionLevel}
              // Given to Antigravity with each message.
              disabled={running && (agy || !sameTools)}
              onChange={(e) => setPermissionLevel(session.id, e.target.value as PermissionLevel)}
              aria-label={t("chat.permissionLevel")}
              title={t(agy ? (session.permissionLevel === "edits" ? "antigravity.editsHint" : "antigravity.askHint") : `chat.${session.permissionLevel}Hint`)}
              className="h-6 rounded-md border border-input bg-popover px-1.5 text-[0.6875rem] text-foreground outline-none focus:border-ring disabled:opacity-50"
            >
              {!agy && (
                <option value="readonly" disabled={running}>
                  {t("chat.readonly")}
                </option>
              )}
              <option value="confirm">{t(agy ? "antigravity.ask" : "chat.confirm")}</option>
              <option value="edits">{t("chat.edits")}</option>
              {!agy && <option value="auto">{t("chat.auto")}</option>}
              {session.worktree && !agy && (
                <option value="autonomous" disabled={running}>
                  {t("chat.autonomous")}
                </option>
              )}
            </select>
          )}
          <div className="ml-auto flex items-center gap-2">
            {plan && <ChatgptPlan />}
            {agy ? agyOn && <AgyQuota after={session.status} /> : <ContextGauge session={session} compact={compact} />}
            {running ? (
              <>
                {text.trim() && (
                  <Button type="button" size="sm" variant="secondary" onClick={submit} title={t("chat.tellHint")}>
                    <Send /> {t("chat.tell")}
                  </Button>
                )}
                <Button type="button" size="sm" variant="destructive" onClick={() => cancel(session.id)}>
                  <Square /> {t("chat.stop")}
                </Button>
              </>
            ) : (
              <Button type="button" size="sm" onClick={submit} disabled={sending || reading > 0 || (!text.trim() && attachments.length === 0)}>
                <Send /> {t("chat.send")}
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

function Title({ session }: { session: Session }) {
  const rename = useSessions((s) => s.rename);
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState(sessionTitle(session.title));
  if (editing) {
    return (
      <input
        autoFocus
        value={value}
        onChange={(e) => setValue(e.target.value)}
        onBlur={() => setEditing(false)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            if (value !== sessionTitle(session.title)) void rename(session.id, value);
            setEditing(false);
          }
          if (e.key === "Escape") setEditing(false);
        }}
        className="h-7 min-w-0 flex-1 rounded-md border border-input bg-input/30 px-2 font-medium outline-none select-text"
      />
    );
  }
  return (
    <button
      type="button"
      title={t("chat.rename")}
      onClick={() => {
        setValue(sessionTitle(session.title));
        setEditing(true);
      }}
      className="group flex min-w-0 items-center gap-1.5 truncate font-medium"
    >
      <span className="truncate">{sessionTitle(session.title)}</span>
      <Pencil className="size-3.5 shrink-0 text-muted-foreground opacity-0 group-hover:opacity-100" />
    </button>
  );
}

function ExportMenu({ session, onDone }: { session: Session; onDone(ok: boolean, text: string): void }) {
  const run = (format: ExportFormat) =>
    ipc.sessionsExport(session.id, format).then(
      (path) => path && onDone(true, t("chat.exported", { path })),
      (e) => onDone(false, errorMessage(e)),
    );
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button size="sm" variant="ghost" disabled={session.status === "running"} title={t("chat.exportHint")}>
          <Download /> {t("chat.export")}
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-auto">
        <DropdownMenuItem onSelect={() => void run("markdown")}>{t("chat.exportMarkdown")}</DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void run("json")}>
          {t("chat.exportJson")}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** `panel`: shown next to other sessions, with less around it. */
export function Conversation({ session, panel }: { session: Session; panel?: { onEnlarge(): void; onClose(): void; onDrag(e: PointerEvent): void } }) {
  const hasCommands = useCommands(session.id).length > 0;
  const terminals = useTerminals();
  const commandsShown = terminals.open && terminals.active === AGENT_TAB;
  const [notice, setNotice] = useState<{ ok: boolean; text: string } | null>(null);
  const messages = useSessions((s) => s.messages[session.id]);
  const summaries = useSessions((s) => s.summaries[session.id]);
  const updates = useSessions((s) => s.toolUpdates[session.id]);
  const lastAsked = messages?.filter((m) => m.role === "user").at(-1);
  const sending = useSessions((s) => s.sending.has(session.id));
  const selected = useSessions((s) => s.selectedId === session.id);
  const select = useSessions((s) => s.select);
  // An error without a session is shown once, in the selected one.
  const error = useSessions((s) => (s.error && (s.error.sessionId ?? s.selectedId) === session.id ? s.error.text : null));
  const clearError = useSessions((s) => s.clearError);
  const setModel = useSessions((s) => s.setModel);
  const localOnly = useProjects((s) => s.projects.find((p) => p.id === session.projectId)?.localOnly);
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const top = useRef(0);
  /** Height of the conversation on screen, before it changes. */
  const room = useRef(0);
  const status = useSessionStatus(session);
  // A new composer takes the message given back by "start again from here".
  const [composer, setComposer] = useState(0);
  const restarted = useCallback((m: Message) => {
    // What was being written stays, after the message given back.
    const box = unsent(session.id);
    keepUnsent(session.id, {
      text: box.text.trim() ? `${m.content}\n\n${box.text}` : m.content,
      attachments: [...m.attachments, ...box.attachments.filter((a) => !m.attachments.some((b) => b.path === a.path))],
    });
    setComposer((n) => n + 1);
    // What follows the message is gone: the end is the place to go on from.
    stick.current = true;
    scroller.current?.scrollTo({ top: scroller.current.scrollHeight });
  }, [session.id]);
  const sought = useFound((s) => (s.place?.sessionId === session.id ? s.place.messageId : null));
  const { shown, scrolled } = useShownMessages(messages, sought, scroller, stick);

  // Follow the answer while the user is at the bottom; leave them alone if they scrolled up.
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [messages, updates]);
  // Also when the room changes: the terminal opens under a conversation just shown.
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const observer = new ResizeObserver(() => {
      // Not if a result unfolded since is being read above the end.
      const atEnd = room.current === 0 || el.scrollHeight - el.scrollTop - room.current < 80;
      if (stick.current && atEnd) el.scrollTop = el.scrollHeight;
      room.current = el.clientHeight;
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  useFoundPlace(session.id, messages !== undefined, scroller, stick);

  return (
    <div
      data-conversation={session.id}
      // Not on mouse down: the layout may move with the selection, and the click would miss its button.
      onClick={() => !selected && void select(session.id)}
      onFocus={(e) => !selected && e.target.matches(":focus-visible") && void select(session.id)}
      className={cn("flex h-full min-h-0 min-w-0 flex-col", panel && "bg-background", panel && selected && "shadow-[inset_0_2px_0_var(--color-primary)]")}
    >
      <div
        title={panel && t("sessions.movePanel")}
        onPointerDown={panel?.onDrag}
        className={cn("flex min-h-11 shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b border-border px-3 py-1.5", panel && "cursor-grab touch-none")}
      >
        <Title session={session} />
        <span className="flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground" title={session.agent?.systemPrompt}>
          <AgentTile role={session.agent?.role ?? null} look={session.agent} className="size-5 rounded" />
          {!panel && answers(session)}
        </span>
        <StatusPill {...status} className="shrink-0" />
        {panel ? (
          <div className="ml-auto flex shrink-0 items-center">
            <Button size="icon-sm" variant="ghost" title={t("sessions.enlarge")} onClick={panel.onEnlarge}>
              <Maximize2 />
            </Button>
            <Button size="icon-sm" variant="ghost" title={t("sessions.closePanel")} onClick={(e) => (e.stopPropagation(), panel.onClose())}>
              <X />
            </Button>
          </div>
        ) : (
          <div className="ml-auto flex min-w-0 items-center gap-2">
            <span className="text-[0.6875rem] text-muted-foreground">{t("chat.model")}</span>
            <ModelPicker
              value={{ providerId: session.providerId, model: session.model }}
              disabled={session.status === "running"}
              onChange={(v) => setModel(session.id, v.providerId, v.model)}
              agy={session.antigravity ? "only" : "without"}
              localOnly={localOnly}
            />
            {hasCommands && (
              <Button
                variant="ghost"
                size="icon-sm"
                aria-pressed={commandsShown}
                title={commandsShown ? t("terminal.hide") : t("terminal.show")}
                className={cn(commandsShown && "text-primary")}
                onClick={() => {
                  terminals.select(AGENT_TAB);
                  terminals.setOpen(!commandsShown);
                }}
              >
                <SquareTerminal />
              </Button>
            )}
            <ExportMenu session={session} onDone={(ok, text) => setNotice({ ok, text })} />
          </div>
        )}
      </div>
      {notice && (
        <div
          className={cn(
            "flex items-center gap-2 border-b border-border px-3 py-1.5 text-xs",
            notice.ok ? "text-ok" : "text-destructive",
          )}
        >
          <span className="flex-1 break-all select-text">{notice.text}</span>
          <button type="button" onClick={() => setNotice(null)} title={t("common.close")}>
            <X className="size-3.5" />
          </button>
        </div>
      )}
      <div className="@container min-h-0 flex-1">
        <div className="flex h-full flex-col @3xl:flex-row">
          <div
            ref={scroller}
            data-messages
            onScroll={(e) => {
              const el = e.currentTarget;
              // Below the end only because the room has just changed: the observer goes back to it.
              const up = el.scrollTop < top.current;
              top.current = el.scrollTop;
              stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80 || (stick.current && !up && el.clientHeight !== room.current);
              scrolled();
            }}
            // `strict`: a letter typed below does not lay out the whole conversation again.
            className="min-h-0 min-w-0 flex-1 overflow-y-auto contain-strict"
          >
            <div className="mx-auto flex max-w-[56.25rem] flex-col gap-3 px-4 py-4 wrap-break-word">
              {messages === undefined && <p className="text-muted-foreground">{t("common.loading")}</p>}
              {messages?.length === 0 && (
                <p className="text-muted-foreground">
                  {t("chat.empty")}
                </p>
              )}
              {shown?.map((m) => (
                <div key={m.id} data-message={m.id}>
                  <ToolUpdates updates={updates} messages={messages} m={m} />
                  <MessageView m={m} session={session} onRestarted={restarted} />
                  {summaries?.map((s) => s.upTo === m.id && <SummaryMark key={s.id} summary={s} all={summaries} messages={messages ?? []} session={session} />)}
                </div>
              ))}
              <Summarizing session={session} />
              <ToolUpdates updates={updates} messages={messages} readonly={session.permissionLevel === "readonly"} />
              {lastAsked && !sending && (
                <div className="-mt-2 flex items-center gap-2 px-2">
                  <RestartFrom resend m={lastAsked} session={session} onRestarted={restarted} />
                </div>
              )}
            </div>
          </div>
          <SideChat session={session} />
        </div>
      </div>
      {error && (
        <div className={cn("mx-3 mt-2 flex items-start gap-2 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-destructive")}>
          <span className="min-w-0 flex-1 text-xs wrap-anywhere select-text">{error}</span>
          <button type="button" onClick={() => clearError(session.id)} title={t("common.close")}>
            <X className="size-4" />
          </button>
        </div>
      )}
      <Composer key={composer} session={session} compact={panel !== undefined} />
    </div>
  );
}
