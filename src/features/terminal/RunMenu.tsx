import { Play } from "lucide-react";
import { useRef, useState } from "react";
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type Project, type RunCommands } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { useSessions } from "@/stores/sessions";
import { useTerminals } from "@/stores/terminals";
import { useUi } from "@/stores/ui";

/** Launches a command of the project in a terminal. `className`: of the button. */
export function RunMenu({ project, className }: { project: Project; className: string }) {
  const onScreen = useUi((s) => s.view === "sessions");
  // The session on screen, if it works in a copy of its own.
  const copy = useSessions((s) => {
    const x = onScreen ? s.sessions.find((x) => x.id === s.selectedId) : undefined;
    return x?.projectId === project.id && x.worktree?.path ? x.id : null;
  });
  // Session whose copy the user does not want: another session starts with its own.
  const [refused, setRefused] = useState<number | null>(null);
  const [list, setList] = useState<RunCommands | null>(null);
  const [error, setError] = useState<string | null>(null);
  const tabs = useTerminals((s) => s.tabs);
  const run = useTerminals((s) => s.run);
  const launched = useRef(false);
  const asked = useRef(0);
  const session = refused === copy ? null : copy;

  const load = (session: number | null) => {
    const mine = ++asked.current;
    setList(null);
    setError(null);
    ipc.runCommands(project.id, session).then(
      (l) => mine === asked.current && setList(l),
      (e) => mine === asked.current && setError(errorMessage(e)),
    );
  };
  const row = (command: string, script: string | null = null) => {
    const running = tabs.some((x) => x.command === command && x.projectId === project.id && x.session === session && !x.ended);
    return (
      <DropdownMenuItem
        key={command}
        title={running ? t("run.running") : undefined}
        onSelect={() => {
          launched.current = true;
          run(project, session, command);
        }}
      >
        <span className={running ? "size-1.5 shrink-0 rounded-full bg-ok" : "size-1.5 shrink-0"} />
        <span className="max-w-72 shrink-0 truncate font-mono text-xs">{visibleText(command)}</span>
        {script && (
          <span className="min-w-0 truncate font-mono text-[0.625rem] text-muted-foreground" title={visibleText(script)}>
            {visibleText(script)}
          </span>
        )}
      </DropdownMenuItem>
    );
  };

  return (
    <DropdownMenu onOpenChange={(open) => open && load(session)}>
      <DropdownMenuTrigger asChild>
        <button type="button" title={t("run.title")} aria-label={t("run.title")} className={className}>
          <Play className="size-4" strokeWidth={1.75} />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="end"
        className="max-h-[70vh] w-auto max-w-[34rem] min-w-56 overflow-y-auto"
        onCloseAutoFocus={(e) => {
          if (!launched.current) return;
          launched.current = false;
          // The keyboard goes to the terminal, not back to the button. The menu kept it until now.
          e.preventDefault();
          const { tabs, active } = useTerminals.getState();
          tabs.find((x) => x.key === active)?.terminal.focus();
        }}
      >
        {error && <p className="px-2 py-1.5 text-xs text-destructive">{translateMessage(error)}</p>}
        {!list && !error && <p className="px-2 py-1.5 text-xs text-muted-foreground">{t("common.loading")}</p>}
        {list?.own.map((c) => row(c))}
        {list && list.own.length > 0 && list.found.length > 0 && <DropdownMenuSeparator />}
        {list?.found.map((f) => row(f.command, f.script))}
        {list && list.own.length + list.found.length === 0 && <p className="px-2 py-1.5 text-xs text-muted-foreground">{t("run.none")}</p>}
        {list?.note && (
          <p className="max-w-80 px-2 py-1.5 text-xs text-warn" title={list.note}>
            {t("run.environment")}
          </p>
        )}
        <DropdownMenuSeparator />
        {copy !== null && (
          <DropdownMenuCheckboxItem
            checked={session !== null}
            onSelect={(e) => e.preventDefault()}
            onCheckedChange={(checked) => {
              setRefused(checked ? null : copy);
              load(checked ? copy : null);
            }}
          >
            {t("run.inCopy", { id: copy })}
          </DropdownMenuCheckboxItem>
        )}
        <DropdownMenuItem onSelect={() => useUi.getState().setView("projects")}>{t("run.edit")}</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
