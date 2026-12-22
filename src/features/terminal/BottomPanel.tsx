import { Plus, SquareChevronRight, SquareTerminal, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import { AgentTerminal, useCommands } from "@/features/sessions/AgentTerminal";
import { t } from "@/i18n";
import { cn } from "@/lib/utils";
import { useSessions } from "@/stores/sessions";
import { AGENT_TAB, type TerminalTab, useTerminals } from "@/stores/terminals";
import { useUi } from "@/stores/ui";

/** Session whose commands can be shown: the one on screen, if its agent ran something. */
export function useAgentSession(): number | null {
  const onScreen = useUi((s) => s.view === "sessions");
  const selectedId = useSessions((s) => (onScreen ? s.selectedId : null));
  return useCommands(selectedId).length > 0 ? selectedId : null;
}

/** Whether the panel is on screen. */
export function usePanelShown(): boolean {
  const agent = useAgentSession();
  const { open, tabs } = useTerminals();
  return open && (tabs.length > 0 || agent !== null);
}

function UserTerminal({ tab }: { tab: TerminalTab }) {
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    const { terminal } = tab;
    void terminal.attach(el);
    terminal.focus();
    const observer = new ResizeObserver(() => terminal.resize());
    observer.observe(el);
    return () => {
      observer.disconnect();
      terminal.detach();
    };
  }, [tab.terminal]);
  return <div ref={host} className="h-full min-h-0 overflow-hidden px-2 py-1" />;
}

function Tab({ active, onSelect, onClose, title, children }: {
  active: boolean;
  onSelect(): void;
  onClose?(): void;
  title?: string;
  children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "flex h-full shrink-0 items-center border-b-2",
        active ? "border-primary text-foreground" : "border-transparent text-muted-foreground hover:text-foreground",
      )}
    >
      <button
        type="button"
        role="tab"
        aria-selected={active}
        title={title}
        onClick={onSelect}
        onAuxClick={(e) => e.button === 1 && onClose?.()}
        className="flex h-full items-center gap-1.5 px-2"
      >
        {children}
      </button>
      {onClose && (
        <button type="button" title={t("terminals.close")} onClick={onClose} className="mr-1 rounded p-0.5 hover:bg-accent">
          <X className="size-3" />
        </button>
      )}
    </div>
  );
}

/** Commands of the agent (read-only) and terminals of the user, on every screen. */
export function BottomPanel() {
  const { tabs, active, select, add, close, setOpen } = useTerminals();
  const agent = useAgentSession();
  // The tab of the agent depends on the session on screen: another one takes its place.
  const shown = active === AGENT_TAB && agent !== null ? null : (tabs.find((x) => x.key === active) ?? (agent === null ? tabs.at(-1) : null));
  const replacement = active === AGENT_TAB ? shown?.key : undefined;
  // Otherwise the first command of the agent would take the keyboard from this terminal.
  useEffect(() => {
    if (replacement !== undefined) select(replacement);
  }, [replacement, select]);

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex h-8 shrink-0 items-center border-b border-border px-1 text-xs">
        <div role="tablist" className="flex h-full min-w-0 overflow-x-auto overflow-y-hidden">
          {agent !== null && (
            <Tab active={!shown} onSelect={() => select(AGENT_TAB)}>
              <SquareTerminal className="size-4" /> {t("terminal.title")}
            </Tab>
          )}
          {tabs.map((x) => (
            <Tab
              key={x.key}
              active={x === shown}
              title={x.project ?? t("terminals.home")}
              onSelect={() => select(x.key)}
              onClose={() => close(x.key)}
            >
              <SquareChevronRight className="size-4" />
              <span className={cn("max-w-40 truncate", x.ended && "line-through")}>
                {t("terminals.name", { number: x.key })}
                {x.project && <span className="text-muted-foreground"> · {x.project}</span>}
                {x.session !== null && (
                  <span className="text-muted-foreground"> · {t("terminals.copy", { id: x.session })}</span>
                )}
              </span>
            </Tab>
          ))}
        </div>
        <button type="button" title={t("terminals.new")} onClick={add} className="mx-1 rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground">
          <Plus className="size-4" />
        </button>
        <button type="button" title={t("terminals.hide")} onClick={() => setOpen(false)} className="mr-1 ml-auto rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground">
          <X className="size-4" />
        </button>
      </div>
      <div className="min-h-0 flex-1">
        {shown ? <UserTerminal key={shown.key} tab={shown} /> : agent !== null && <AgentTerminal sessionId={agent} />}
      </div>
    </div>
  );
}
