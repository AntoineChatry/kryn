import { Bot } from "lucide-react";
import { useMemo, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { StatusPill } from "@/components/ui/status-pill";
import { AgentTile } from "@/features/agents/identity";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { Rich } from "@/i18n/Rich";
import type { Session, SessionAgent, ToolCall } from "@/lib/ipc";
import { showIn } from "@/lib/show-in";
import { askedTask, parseAsk, visibleLines, visibleText } from "@/lib/tool-calls";
import { useAgents } from "@/stores/agents";
import { useSessions } from "@/stores/sessions";
import { MessageView } from "./Conversation";
import { TOOL_TONE, useAnswer } from "./ToolCallView";
import { useAllMessages } from "./useAllMessages";

/** The usual reason, which the text of the question already says (`permissions.rs`). */
const ELSEWHERE = "This agent works with another model server.";

/** The question asked before giving a task to an agent that works with another model server. */
export function AskConfirmation({ call }: { call: ToolCall }) {
  const { busy, error, answer } = useAnswer(call);
  const [note, setNote] = useState("");
  const [ready, setReady] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const asked = parseAsk(call);
  // Only once at a time: the task may repeat what this server did not get.
  const eachTime = call.reason !== null && call.reason !== ELSEWHERE;

  useEffect(() => {
    showIn(box.current, "nearest");
    // The delay absorbs a double click on the previous question.
    const timer = setTimeout(() => setReady(true), 400);
    return () => clearTimeout(timer);
  }, []);
  if (!asked) return null;

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        <Bot className="size-4 shrink-0 text-warn" />
        <span className="min-w-0 break-all select-text">
          <Rich text={t("tools.askQuestion")} parts={{ agent: <span>{visibleText(asked.agent)}</span> }} />
        </span>
      </div>
      <p className="text-muted-foreground">
        {t("tools.askConsequence", { model: asked.model, address: asked.address, destination: call.destination ?? "?" })}
      </p>
      {eachTime && <p className="text-warn">{translateMessage(call.reason ?? "")}</p>}
      <pre className="max-h-60 overflow-auto rounded-md bg-accent/40 p-2 font-mono break-words whitespace-pre-wrap select-text">
        {visibleLines(askedTask(call))}
      </pre>
      <form
        className="flex flex-wrap items-center gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          void answer("deny", note);
        }}
      >
        <Button type="button" size="xs" disabled={busy || !ready} onClick={() => answer("once")}>
          {t("tools.allowOnce")}
        </Button>
        {!eachTime && (
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={busy || !ready}
            onClick={() => answer("session")}
            title={t("tools.allowAskSessionHint")}
          >
            {t("tools.allowAskSession")}
          </Button>
        )}
        <Button type="submit" size="xs" variant="destructive" disabled={busy}>
          {t("tools.refuse")}
        </Button>
        <input
          value={note}
          maxLength={500}
          disabled={busy}
          onChange={(e) => setNote(e.target.value)}
          placeholder={t("tools.refusalNote")}
          className="h-6 min-w-40 flex-1 rounded-md border border-input bg-input/20 px-2 outline-none select-text placeholder:text-muted-foreground focus:border-ring"
        />
      </form>
      {error && <p className="text-destructive">{error}</p>}
    </div>
  );
}

const nothing = () => undefined;

/** An agent asked by the one of the session: its whole conversation, questions included. */
export function AskedAgent({ call, session }: { call: ToolCall; session: Session }) {
  const id = call.askedSession;
  const asked = parseAsk(call);
  const messages = useSessions((s) => (id === null ? undefined : s.messages[id]));
  const queued = useSessions((s) => id !== null && s.queued.has(id));
  const load = useSessions((s) => s.load);
  const known = useAgents((s) => s.agents.find((a) => a.name === asked?.agent));
  const [open, setOpen] = useState(false);
  const running = call.status === "running";
  const loaded = messages !== undefined;
  // Also the question of an agent that this one asked.
  const waits = useAllMessages(loaded ? id : null).some((m) => m.toolCalls.some((c) => c.status === "awaiting"));

  useEffect(() => {
    if (id !== null && (running || open) && !loaded) void load(id);
  }, [id, running, open, loaded, load]);
  // A question must be seen.
  useEffect(() => {
    if (waits) setOpen(true);
  }, [waits]);

  const name = asked?.agent ?? call.tool;
  const agent = useMemo<SessionAgent>(() => known ?? { id: 0, name, role: "custom", systemPrompt: "", tools: [] }, [known, name]);
  const task = askedTask(call);
  // The same one while nothing changes, or all its messages would be drawn again.
  const own = useMemo(
    () => (id === null ? null : { ...session, id, rootId: session.rootId ?? session.id, agent, status: running ? ("running" as const) : ("idle" as const) }),
    [session, id, agent, running],
  );
  return (
    <details
      open={open}
      className="rounded-md border border-border text-xs"
      onToggle={(e) => e.target === e.currentTarget && setOpen(e.currentTarget.open)}
    >
      <summary className="flex cursor-default flex-wrap items-center gap-x-2 gap-y-1 px-2 py-1.5">
        <AgentTile role={agent.role} look={agent} className="size-5" />
        <span className="shrink-0 font-medium">{visibleText(name)}</span>
        <span className="min-w-0 flex-1 basis-32 truncate text-muted-foreground" title={task}>{task}</span>
        <span className="ml-auto flex shrink-0 items-center gap-2">
          {call.scope && <span className="text-[11px] text-warn">{t(`tools.scope.${call.scope}`)}</span>}
          {asked && <span className="text-[11px] text-muted-foreground">{asked.model}</span>}
          {waits ? (
            <StatusPill tone="warn" label={t("tools.status.awaiting")} />
          ) : queued && running ? (
            <StatusPill tone="idle" label={t("sessions.queued")} />
          ) : (
            <StatusPill tone={TOOL_TONE[call.status]} label={t(`tools.status.${call.status}`)} />
          )}
        </span>
      </summary>
      {open && (
        <div className="flex flex-col gap-2 border-t border-border px-2 py-2 text-sm">
          {own && messages?.map((m) => <MessageView key={m.id} m={m} session={own} onRestarted={nothing} />)}
          {id === null && <p className="whitespace-pre-wrap select-text">{visibleLines(task)}</p>}
          {call.status !== "done" && call.result !== null && (
            <p className="text-xs whitespace-pre-wrap text-warn select-text">{translateMessage(call.result)}</p>
          )}
        </div>
      )}
    </details>
  );
}
