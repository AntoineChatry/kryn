import { memo, useLayoutEffect, useMemo, useRef } from "react";
import { t } from "@/i18n";
import type { ToolCall } from "@/lib/ipc";
import { commandLine, isCommand, parseCommand } from "@/lib/tool-calls";
import { useSessions } from "@/stores/sessions";
import { useAllCalls } from "./useAllMessages";

/** Commands started in a session, the oldest first. */
export function useCommands(sessionId: number | null) {
  const calls = useAllCalls(sessionId);
  return useMemo(
    () =>
      calls
        .filter((c) => isCommand(c) && c.startedAt !== null && c.status !== "denied")
        .sort((a, b) => a.startedAt!.localeCompare(b.startedAt!)),
    [calls],
  );
}

const Command = memo(function Command({ c, output }: { c: ToolCall; output: string }) {
  const command = parseCommand(c);
  return (
    <div className="mb-3">
      <div className="break-all whitespace-pre-wrap">
        <span className="text-muted-foreground">{command && command.cwd !== "." ? command.cwd : ""}&gt; </span>
        <span className="text-primary">{command ? commandLine(command) : c.tool}</span>
      </div>
      <pre className="whitespace-pre-wrap">{c.status === "running" ? output : c.result}</pre>
      {c.status === "interrupted" && <div className="text-warn">{t("tools.commandInterrupted")}</div>}
    </div>
  );
});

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
  }, [commands, outputs]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="truncate px-3 pt-1.5 text-[0.6875rem] text-muted-foreground">{running > 0 ? t("terminal.running") : t("terminal.readOnly")}</div>
      <div
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
        className="min-h-0 flex-1 overflow-auto px-3 py-2 contain-strict font-mono text-[0.6875rem] leading-relaxed select-text"
      >
        {commands.map((c) => (
          <Command key={c.id} c={c} output={outputs[c.id] ?? ""} />
        ))}
      </div>
    </div>
  );
}
