import { ChevronDown, Globe, Play, Plus, Search, SquareChevronRight, SquareTerminal, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { AgentTerminal, useCommands } from "@/features/sessions/AgentTerminal";
import { t } from "@/i18n";
import { bindingLabel, TERMINAL_SEARCH } from "@/lib/shortcuts";
import { visibleText } from "@/lib/tool-calls";
import { withoutToken } from "./address";
import { cn } from "@/lib/utils";
import { usePreview } from "@/stores/preview";
import { useProjects } from "@/stores/projects";
import { useSessions } from "@/stores/sessions";
import { AGENT_TAB, SHELL_NAMES, type TerminalTab, useTerminals } from "@/stores/terminals";
import { useUi } from "@/stores/ui";
import { PasteDialog } from "./PasteDialog";
import { SearchBar } from "./SearchBar";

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

/** Terminal taken off the screen in this very update, and whether it had the keyboard: the panel may only be moving. */
let leaving: { terminal: TerminalTab["terminal"]; focused: boolean } | null = null;

function UserTerminal({ tab }: { tab: TerminalTab }) {
  const host = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = host.current;
    if (!el) return;
    const { terminal } = tab;
    void terminal.attach(el);
    // A panel that moves must not take the keyboard from what the user is typing in.
    if (leaving?.terminal !== terminal || leaving.focused) terminal.focus();
    const observer = new ResizeObserver(() => terminal.resize());
    observer.observe(el);
    return () => {
      observer.disconnect();
      leaving = { terminal, focused: el.contains(document.activeElement) };
      queueMicrotask(() => (leaving = null));
      terminal.detach();
    };
  }, [tab.terminal]);
  return (
    <div className="relative h-full">
      {/* Isolated: otherwise the layers of xterm.js would cover the search. */}
      <div ref={host} className="isolate h-full min-h-0 overflow-hidden px-2 py-1" />
      <SearchBar terminal={tab.terminal} />
      <PasteDialog terminal={tab.terminal} />
    </div>
  );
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

const tabName = ({ key, shell, command }: TerminalTab) =>
  command !== null ? visibleText(command) : shell === "cmd" || shell === "bash" ? `${SHELL_NAMES[shell]} ${key}` : t("terminals.name", { number: key });

/** Commands of the agent (read-only) and terminals of the user, on every screen. */
export function BottomPanel() {
  const { tabs, active, shells, shell, select, add, addWith, close, setOpen } = useTerminals();
  const agent = useAgentSession();
  const currentId = useProjects((s) => s.currentId);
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
              title={x.command !== null ? `${visibleText(x.command)}\n${x.project}` : (x.project ?? t("terminals.home"))}
              onSelect={() => select(x.key)}
              onClose={() => close(x.key)}
            >
              {x.command !== null ? <Play className={cn("size-3.5", !x.ended && "text-ok")} /> : <SquareChevronRight className="size-4" />}
              <span className={cn("max-w-40 truncate", x.ended && "line-through")}>
                {tabName(x)}
                {x.project && <span className="text-muted-foreground"> · {x.project}</span>}
                {x.session !== null && (
                  <span className="text-muted-foreground"> · {t("terminals.copy", { id: x.session })}</span>
                )}
              </span>
            </Tab>
          ))}
        </div>
        <button type="button" title={t("terminals.new")} onClick={add} className="ml-1 rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground">
          <Plus className="size-4" />
        </button>
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <button type="button" title={t("terminals.choose")} disabled={shells.length === 0} className="mr-1 rounded px-0.5 py-1 text-muted-foreground hover:bg-accent hover:text-foreground">
              <ChevronDown className="size-3" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuContent
            className="w-auto"
            onCloseAutoFocus={(e) => {
              // Otherwise the button would take the keyboard from the new terminal.
              if (!shown) return;
              e.preventDefault();
              shown.terminal.focus();
            }}
          >
            <DropdownMenuRadioGroup value={shell ?? ""}>
              {shells.map((x) => (
                <DropdownMenuRadioItem key={x} value={x} onSelect={() => addWith(x)}>
                  {SHELL_NAMES[x]}
                </DropdownMenuRadioItem>
              ))}
            </DropdownMenuRadioGroup>
          </DropdownMenuContent>
        </DropdownMenu>
        <div className="mr-1 ml-auto flex shrink-0 items-center">
          {/* The preview is that of the current project. */}
          {shown?.address && shown.projectId !== null && shown.projectId === currentId && (
            <button
              type="button"
              title={t("run.openHint", { address: withoutToken(shown.address) })}
              onClick={() => usePreview.getState().visit(shown.projectId!, shown.address!, withoutToken(shown.address!))}
              className="mr-1 flex max-w-72 items-center gap-1 rounded bg-primary/15 px-2 py-0.5 text-foreground hover:bg-primary/25"
            >
              <Globe className="size-3.5 shrink-0" />
              <span className="truncate">{t("run.open", { address: withoutToken(shown.address).replace(/^https?:\/\//, "").replace(/\/$/, "") })}</span>
            </button>
          )}
          {shown && (
            <button type="button" title={`${t("terminals.search")} (${bindingLabel(TERMINAL_SEARCH)})`} onClick={() => shown.terminal.search.open()} className="rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground">
              <Search className="size-4" />
            </button>
          )}
          <button type="button" title={t("terminals.hide")} onClick={() => setOpen(false)} className="rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground">
            <X className="size-4" />
          </button>
        </div>
      </div>
      <div className="min-h-0 flex-1">
        {shown ? <UserTerminal key={shown.key} tab={shown} /> : agent !== null && <AgentTerminal sessionId={agent} />}
      </div>
    </div>
  );
}
