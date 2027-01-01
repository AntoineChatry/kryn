import { FileText, Folder } from "lucide-react";
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { agentDescription, AgentTile } from "@/features/agents/identity";
import { t } from "@/i18n";
import { agentModel } from "@/lib/agent-model";
import { ipc, type Agent, type ProjectFiles, type Session } from "@/lib/ipc";
import { filesNamed, foldersOf, suggestions, typedFile } from "@/lib/mention";
import { cn } from "@/lib/utils";
import { useAgents } from "@/stores/agents";
import { useProviders } from "@/stores/providers";

const NO_AGENT: Agent[] = [];

/**
 * The agents, files and folders proposed while `@name` is being written in a box. `onFile`: a
 * file was chosen. Its path from the root of the project is written in the message; that of a
 * folder too, which the agent then explores. They are read again each time the list opens.
 */
export function useMentions(
  box: RefObject<HTMLTextAreaElement | null>,
  text: string,
  setText: (text: string) => void,
  session: Session,
  onFile: (path: string) => void,
) {
  const own = session.agent?.id ?? null;
  // Antigravity does not take the agents of Kryn.
  const agents = useAgents((s) => (session.antigravity ? NO_AGENT : s.agents));
  const [caret, setCaret] = useState<number | null>(null);
  const [index, setIndex] = useState(0);
  const id = useId();
  const chosen = useRef<HTMLLIElement>(null);
  const [files, setFiles] = useState<ProjectFiles | null>(null);
  const reading = useRef(false);
  const named = caret === null ? null : suggestions(text, caret, agents, own);
  const part = caret === null || session.projectId === null ? null : typedFile(text, caret, agents);
  const looking = part !== null;
  const written = part?.name;
  const paths = useMemo(() => (files ? [...foldersOf(files.files), ...files.files] : []), [files]);
  const matching = useMemo(() => (written === undefined ? [] : filesNamed(paths, written)), [paths, written]);
  const items = [...(named?.agents ?? []), ...matching];
  const start = named?.start ?? part?.start ?? 0;
  const current = Math.min(index, Math.max(items.length - 1, 0));
  useEffect(() => {
    // One at a time: the first one of a large project may take several seconds.
    if (!looking || session.projectId === null || reading.current) return;
    reading.current = true;
    void ipc
      .filesList({ project: session.projectId, session: session.id })
      .then(setFiles, () => {})
      .finally(() => (reading.current = false));
  }, [looking, session.projectId, session.id]);
  // Not returned: WebView2 gives a Promise, which React would take for a clean-up.
  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const close = () => setCaret(null);
  const choose = (item: Agent | string) => {
    const el = box.current;
    if (!el || caret === null) return;
    const after = text.slice(caret);
    // A file without `@`: it is then the path that the tools of the agent take.
    const before = `${text.slice(0, start)}${typeof item === "string" ? item : `@${item.name}`}${/^\s/.test(after) ? "" : " "}`;
    setText(before + after);
    close();
    el.focus();
    // Once the new text is in the box.
    requestAnimationFrame(() => el.setSelectionRange(before.length, before.length));
    if (typeof item === "string" && files && !item.endsWith("/")) onFile(`${files.folder}\\${item.replaceAll("/", "\\")}`);
  };

  return {
    /** The text or the caret changed. */
    moved: (el: HTMLTextAreaElement) => {
      setCaret(el.selectionStart);
      setIndex(0);
    },
    /** Whether the key was for the list. */
    key(e: KeyboardEvent<HTMLTextAreaElement>): boolean {
      const n = items.length;
      if (n === 0 || e.nativeEvent.isComposing) return false;
      if (e.key === "ArrowDown") setIndex((current + 1) % n);
      else if (e.key === "ArrowUp") setIndex((current + n - 1) % n);
      else if ((e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.shiftKey)) choose(items[current]);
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
      "aria-controls": items.length > 0 ? id : undefined,
      "aria-activedescendant": items.length > 0 ? `${id}-${current}` : undefined,
    },
    list: (items.length > 0 || (looking && !files)) && (
      <div className="absolute bottom-full left-0 z-20 mb-1 w-96 max-w-full rounded-md border border-border bg-popover p-1 text-xs shadow-md">
        <ul id={id} role="listbox" aria-label={t(session.projectId === null ? "chat.agents" : "chat.agentsAndFiles")} className="max-h-[clamp(3.5rem,65cqh-10.5rem,15rem)] overflow-auto">
          {items.map((item, i) => (
            <li
              key={typeof item === "string" ? item : item.id}
              id={`${id}-${i}`}
              ref={i === current ? chosen : undefined}
              role="option"
              aria-selected={i === current}
              title={typeof item === "string" ? item : undefined}
              // The box keeps the focus.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => choose(item)}
              className={cn("flex cursor-default items-center gap-2 rounded px-2 py-1 hover:bg-accent", i === current && "bg-accent")}
            >
              {typeof item === "string" ? <FileRow path={item} /> : <AgentRow agent={item} />}
            </li>
          ))}
        </ul>
        {looking && (
          <p className={cn("px-2 pt-1 pb-0.5 text-[0.625rem] text-muted-foreground", items.length > 0 && "border-t border-border")}>
            {t(!files ? "chat.filesReading" : isFolder(items[current]) ? "chat.foldersHint" : session.status === "running" ? "chat.filesRunning" : "chat.filesHint")}
            {files?.cut && <span className="text-warn"> {t("chat.filesCut", { n: files.files.length })}</span>}
          </p>
        )}
      </div>
    ),
  };
}

function AgentRow({ agent }: { agent: Agent }) {
  return (
    <>
      <AgentTile role={agent.role} look={agent} className="size-5" />
      <span className="shrink-0 font-medium">{agent.name}</span>
      <span className="min-w-0 truncate text-muted-foreground">{agentDescription(agent)}</span>
    </>
  );
}

const isFolder = (item: Agent | string | undefined) => typeof item === "string" && item.endsWith("/");

function FileRow({ path }: { path: string }) {
  const name = path.slice(path.lastIndexOf("/", path.length - 2) + 1);
  const Icon = isFolder(path) ? Folder : FileText;
  return (
    <>
      <Icon className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="max-w-[70%] shrink-0 truncate font-mono font-medium">{name}</span>
      <span className="min-w-0 truncate font-mono text-[0.625rem] text-muted-foreground">{path.slice(0, -name.length - 1)}</span>
    </>
  );
}

/** Who answers the message being written, when it names another agent, and with which model. */
export function Answerer({ agent, session }: { agent: Agent | null; session: Session }) {
  const routes = useAgents((s) => s.routes);
  const providers = useProviders((s) => s.providers);
  if (!agent) return null;
  const { providerId, model } = agentModel(agent, routes)?.model ?? session;
  const provider = providers.find((p) => p.id === providerId)?.name ?? session.providerName;
  return (
    <p className="flex flex-wrap items-center gap-x-1.5 px-3 pb-1.5 text-[0.6875rem] text-muted-foreground">
      <AgentTile role={agent.role} look={agent} className="size-4 rounded-sm" />
      {t(session.status === "running" ? "chat.answersAfter" : "chat.answers", { name: agent.name, model, provider })}
      {providerId !== session.providerId && <span className="text-warn">{t("chat.answersElsewhere", { provider })}</span>}
    </p>
  );
}
