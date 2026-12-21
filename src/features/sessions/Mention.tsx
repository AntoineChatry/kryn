import { useEffect, useId, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { agentDescription, AgentTile } from "@/features/agents/identity";
import { t } from "@/i18n";
import { agentModel } from "@/lib/agent-model";
import type { Agent, Session } from "@/lib/ipc";
import { suggestions } from "@/lib/mention";
import { cn } from "@/lib/utils";
import { useAgents } from "@/stores/agents";
import { useProviders } from "@/stores/providers";

/** The agents proposed while `@name` is being written in a box. `own`: that of the session. */
export function useAgentNames(box: RefObject<HTMLTextAreaElement | null>, text: string, setText: (text: string) => void, own: number | null) {
  const agents = useAgents((s) => s.agents);
  const [caret, setCaret] = useState<number | null>(null);
  const [index, setIndex] = useState(0);
  const id = useId();
  const chosen = useRef<HTMLLIElement>(null);
  const found = caret === null ? null : suggestions(text, caret, agents, own);
  const current = found ? Math.min(index, found.agents.length - 1) : 0;
  // Not returned: WebView2 gives a Promise, which React would take for a clean-up.
  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const close = () => setCaret(null);
  const choose = (agent: Agent) => {
    const el = box.current;
    if (!found || !el || caret === null) return;
    const after = text.slice(caret);
    const start = `${text.slice(0, found.start)}@${agent.name}${/^\s/.test(after) ? "" : " "}`;
    setText(start + after);
    close();
    el.focus();
    // Once the new text is in the box.
    requestAnimationFrame(() => el.setSelectionRange(start.length, start.length));
  };

  return {
    /** The text or the caret changed. */
    moved: (el: HTMLTextAreaElement) => {
      setCaret(el.selectionStart);
      setIndex(0);
    },
    /** Whether the key was for the list. */
    key(e: KeyboardEvent<HTMLTextAreaElement>): boolean {
      if (!found || e.nativeEvent.isComposing) return false;
      const n = found.agents.length;
      if (e.key === "ArrowDown") setIndex((current + 1) % n);
      else if (e.key === "ArrowUp") setIndex((current + n - 1) % n);
      else if ((e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.shiftKey)) choose(found.agents[current]);
      else if (e.key === "Escape") close();
      else {
        if (e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "Home" || e.key === "End") close();
        return false;
      }
      e.preventDefault();
      e.stopPropagation();
      return true;
    },
    input: {
      onBlur: close,
      onClick: close,
      "aria-autocomplete": "list" as const,
      "aria-controls": found ? id : undefined,
      "aria-activedescendant": found ? `${id}-${found.agents[current].id}` : undefined,
    },
    list: found && (
      <ul
        id={id}
        role="listbox"
        aria-label={t("chat.agents")}
        className="absolute bottom-full left-0 z-20 mb-1 max-h-60 w-80 max-w-full overflow-auto rounded-md border border-border bg-popover p-1 text-xs shadow-md"
      >
        {found.agents.map((a, i) => (
          <li
            key={a.id}
            id={`${id}-${a.id}`}
            ref={i === current ? chosen : undefined}
            role="option"
            aria-selected={i === current}
            // The box keeps the focus.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => choose(a)}
            className={cn("flex cursor-default items-center gap-2 rounded px-2 py-1 hover:bg-accent", i === current && "bg-accent")}
          >
            <AgentTile role={a.role} look={a} className="size-5" />
            <span className="shrink-0 font-medium">{a.name}</span>
            <span className="min-w-0 truncate text-muted-foreground">{agentDescription(a)}</span>
          </li>
        ))}
      </ul>
    ),
  };
}

/** Who answers the message being written, when it names another agent, and with which model. */
export function Answerer({ agent, session }: { agent: Agent | null; session: Session }) {
  const routes = useAgents((s) => s.routes);
  const providers = useProviders((s) => s.providers);
  if (!agent) return null;
  const { providerId, model } = agentModel(agent, routes)?.model ?? session;
  const provider = providers.find((p) => p.id === providerId)?.name ?? session.providerName;
  return (
    <p className="flex flex-wrap items-center gap-x-1.5 px-3 pb-1.5 text-[11px] text-muted-foreground">
      <AgentTile role={agent.role} look={agent} className="size-4 rounded-sm" />
      {t(session.status === "running" ? "chat.answersAfter" : "chat.answers", { name: agent.name, model, provider })}
      {providerId !== session.providerId && <span className="text-warn">{t("chat.answersElsewhere", { provider })}</span>}
    </p>
  );
}
