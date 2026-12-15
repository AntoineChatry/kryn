import { useLayoutEffect, useRef } from "react";
import { t } from "@/i18n";
import type { Message } from "@/lib/ipc";
import { commandLine, isCommand, parseCommand } from "@/lib/tool-calls";
import { useSessions } from "@/stores/sessions";

const NO_MESSAGES: Message[] = [];

/** Commands started in a session, the oldest first. */
export function useCommands(sessionId: number | null) {
  const messages = useSessions((s) => (sessionId === null ? undefined : s.messages[sessionId])) ?? NO_MESSAGES;
  return messages.flatMap((m) => m.toolCalls).filter((c) => isCommand(c) && c.startedAt !== null && c.status !== "denied");
}

/** What the agent ran and what it displayed. Read-only: nothing can be typed here. */
export function AgentTerminal({ sessionId }: { sessionId: number }) {
  const commands = useCommands(sessionId);
  const outputs = useSessions((s) => s.outputs);
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const running = commands.filter((c) => c.status === "running").length;

  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  });

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="truncate px-3 pt-1.5 text-[11px] text-muted-foreground">{running > 0 ? t("terminal.running") : t("terminal.readOnly")}</div>
      <div
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
        className="min-h-0 flex-1 overflow-auto px-3 py-2 font-mono text-[11px] leading-relaxed select-text"
      >
        {commands.map((c) => {
          const command = parseCommand(c);
          return (
            <div key={c.id} className="mb-3">
              <div className="break-all whitespace-pre-wrap">
                <span className="text-muted-foreground">{command && command.cwd !== "." ? command.cwd : ""}&gt; </span>
                <span className="text-primary">{command ? commandLine(command) : c.tool}</span>
              </div>
              <pre className="whitespace-pre-wrap">{c.status === "running" ? (outputs[c.id] ?? "") : c.result}</pre>
              {c.status === "interrupted" && <div className="text-warn">{t("tools.commandInterrupted")}</div>}
            </div>
          );
        })}
      </div>
    </div>
  );
}
