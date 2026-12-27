import { FilePen, FileText } from "lucide-react";
import { useState } from "react";
import { StatusPill } from "@/components/ui/status-pill";
import { useRequest } from "@/features/git/files";
import { formatTime, t } from "@/i18n";
import { formatBytes } from "@/lib/format";
import { ipc, type Session, type ToolCall } from "@/lib/ipc";
import { changedPaths, commandLine, hasDiff, isChange, parseCommand, parseExternal, parsePage, sessionFiles, visibleLines, visibleText } from "@/lib/tool-calls";
import { DiffView } from "./DiffView";
import { Empty, Section } from "./inspector-parts";
import { TOOL_TONE } from "./ToolCallView";
import { UndoChange } from "./UndoChange";
import { useAllCalls, useAllMessages } from "./useAllMessages";
import { useSupportsTools } from "./useChatModels";

/** Files given by the user, read or changed by the agent. */
export function FilesTab({ session }: { session: Session }) {
  const messages = useAllMessages(session.id);
  const attachments = messages.flatMap((m) => m.attachments);
  const { read, changed } = sessionFiles(messages.flatMap((m) => m.toolCalls));
  const list = (paths: string[], none: string) =>
    paths.length === 0 ? (
      <Empty>{none}</Empty>
    ) : (
      <ul className="flex flex-col gap-1 text-xs">
        {paths.map((p) => (
          <li key={p} className="flex items-center gap-1.5" title={p}>
            <FileText className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="truncate font-mono select-text">{visibleText(p)}</span>
          </li>
        ))}
      </ul>
    );

  return (
    <>
      <Section title={t("inspector.attachments", { n: attachments.length })}>
        {attachments.length === 0 ? (
          <Empty>{t("inspector.noAttachment")}</Empty>
        ) : (
          <ul className="flex flex-col gap-1 text-xs">
            {attachments.map((a, i) => (
              <li key={`${a.path}-${i}`} className="flex items-center gap-1.5" title={a.path}>
                <FileText className="size-3.5 shrink-0 text-muted-foreground" />
                <span className="truncate">{a.name}</span>
                <span className="ml-auto shrink-0 text-muted-foreground">{formatBytes(a.size)}</span>
              </li>
            ))}
          </ul>
        )}
      </Section>
      <Section title={t("inspector.filesChanged", { n: changed.length })}>{list(changed, t("inspector.noFileChanged"))}</Section>
      <Section title={t("inspector.filesRead", { n: read.length })}>
        {list(read, t("inspector.noFileRead"))}
        <p className="mt-2 text-[0.6875rem] text-muted-foreground">{t("inspector.filesHint")}</p>
      </Section>
    </>
  );
}

function ChangeItem({ call, at, session }: { call: ToolCall; at: string; session: Session }) {
  const [open, setOpen] = useState(false);
  return (
    <details className="rounded-md border border-border text-xs" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="flex cursor-default flex-wrap items-center gap-x-2 gap-y-1 px-2 py-1.5">
        <FilePen className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="min-w-0 flex-1 basis-32 truncate font-mono" title={changedPaths(call).join(" → ")}>
          {visibleText(changedPaths(call).join(" → "))}
        </span>
        <span className="ml-auto flex shrink-0 items-center gap-2 text-[0.6875rem] text-muted-foreground">
          {formatTime(at)}
          {call.undoneAt ? (
            <StatusPill tone="paused" label={t("undo.undone")} />
          ) : (
            <StatusPill tone={TOOL_TONE[call.status]} label={t(`tools.status.${call.status}`)} />
          )}
        </span>
      </summary>
      {open && (
        <div className="flex flex-col gap-2 border-t border-border px-2 py-2">
          {hasDiff(call) && <DiffView callId={call.id} />}
          <UndoChange call={call} session={session} />
        </div>
      )}
    </details>
  );
}

/** Changes of files proposed by the agent, the last one first. */
export function ChangesTab({ session }: { session: Session }) {
  const changes = useAllMessages(session.id)
    .flatMap((m) => m.toolCalls.map((call) => ({ call, at: call.endedAt ?? call.startedAt ?? m.createdAt })))
    .filter(({ call }) => isChange(call) && call.target !== null)
    .reverse()
    .sort((a, b) => b.at.localeCompare(a.at));
  return (
    <Section title={t("inspector.changesTitle", { n: changes.length })}>
      {changes.length === 0 ? (
        <Empty>{t("inspector.noChange")}</Empty>
      ) : (
        <div className="flex flex-col gap-1.5">
          {changes.map(({ call, at }) => (
            <ChangeItem key={call.id} call={call} at={at} session={session} />
          ))}
        </div>
      )}
      <p className="mt-2 text-[0.6875rem] text-muted-foreground">{t("inspector.changesHint")}</p>
    </Section>
  );
}

/** What the agent may use in the session, and what it did with it. */
export function ToolsTab({ session }: { session: Session }) {
  const supported = useSupportsTools(session.providerId, session.model);
  const calls = useAllCalls(session.id);
  const { data, error } = useRequest(() => ipc.sessionsTools(session.id), [session.id, session.permissionLevel, session.status, session.mcpTools.join()]);
  const allowed = new Map(
    calls
      .filter((c) => c.scope === "session" && c.target !== null)
      // For the pages and the searches of the web, it is their site. A command allowed again after a change of its files is shown once.
      .map((c) => {
        const command = parseCommand(c);
        const about = command ? JSON.stringify([command.program, command.args, command.cwd, command.timeout]) : (parsePage(c)?.site ?? c.target);
        return [`${c.tool} ${about} ${c.destination}`, c];
      }),
  );

  return (
    <>
      <Section title={t("inspector.toolsOffered")}>
        {!supported ? (
          <Empty>{t(supported === false ? "inspector.toolsIncompatible" : "inspector.toolsUndeclared")}</Empty>
        ) : error ? (
          <p className="text-xs text-destructive">{error}</p>
        ) : session.projectId === null && data?.length === 0 ? (
          <Empty>{t("inspector.noProjectTools")}</Empty>
        ) : (
          <ul className="flex flex-col gap-2 text-xs">
            {data?.map((tool) => {
              const count = calls.filter((c) => c.tool === tool.name).length;
              return (
                <li key={tool.name}>
                  <div className="flex items-center gap-2">
                    <span className="truncate font-mono">{tool.name}</span>
                    <span className="text-[0.6875rem] text-muted-foreground">{t(`tools.risk.${tool.risk}`)}</span>
                    {count > 0 && <span className="ml-auto shrink-0 text-[0.6875rem] text-muted-foreground">{t("inspector.calls", { count })}</span>}
                  </div>
                  <p className="line-clamp-3 text-[0.6875rem] text-muted-foreground" title={tool.description === null ? undefined : visibleLines(tool.description)}>
                    {tool.description === null ? t(`inspector.toolInfo.${tool.name}`) : visibleText(tool.description.replace(/\s+/g, " "))}
                  </p>
                </li>
              );
            })}
          </ul>
        )}
      </Section>
      <Section title={t("inspector.allowed")}>
        {allowed.size === 0 ? (
          <Empty>{t("inspector.noneAllowed")}</Empty>
        ) : (
          <ul className="flex flex-col gap-1.5 text-xs">
            {[...allowed].map(([key, c]) => {
              const command = parseCommand(c);
              const external = parseExternal(c);
              return (
                <li key={key} className="min-w-0">
                  <div className="font-mono break-all select-text">{command ? commandLine(command) : visibleText(external ? `${external.server} · ${external.tool}` : (parsePage(c)?.site ?? c.target ?? ""))}</div>
                  <div className="text-[0.6875rem] break-all text-muted-foreground">{t("inspector.allowedFor", { tool: c.tool, destination: c.destination ?? "?" })}</div>
                </li>
              );
            })}
          </ul>
        )}
      </Section>
    </>
  );
}
