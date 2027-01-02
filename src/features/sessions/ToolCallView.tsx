import { Blocks, FilePen, GitCommitHorizontal, Globe, ShieldAlert, SquareTerminal, Wrench } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { Rich } from "@/i18n/Rich";
import { formatElapsed } from "@/lib/format";
import { errorMessage, ipc, type Session, type ToolAnswer, type ToolCall } from "@/lib/ipc";
import { showIn } from "@/lib/show-in";
import { changedPaths, commandLine, exitCode, hasDiff, isAgy, isAsk, isChange, isCommand, isExternal, parseCommand, parseCommit, parseExternal, parseMove, pageText, parsePage, type PageTarget, summarizeArgs, visibleLines, visibleText } from "@/lib/tool-calls";
import { FileChanges, FileName } from "@/features/git/files";
import { useSessions } from "@/stores/sessions";
import { AgyCall } from "./AgyCall";
import { AskConfirmation, AskedAgent } from "./AskedAgent";
import { DiffView } from "./DiffView";
import { UndoChange } from "./UndoChange";

export const TOOL_TONE: Record<ToolCall["status"], StatusTone> = {
  awaiting: "warn",
  pending: "idle",
  running: "ok",
  done: "done",
  error: "error",
  denied: "warn",
  cancelled: "paused",
  interrupted: "warn",
};

/** The usual reasons, which the text of the question already says (`permissions.rs`). */
const WEB = ["The address is sent to its site, with all that it holds.", "The search is sent to an outside service.", "An action in a page can have real effects."];
/** Keys of the texts of the question. */
const PAGE_TEXTS = {
  page: { question: "tools.pageQuestion", consequence: "tools.pageConsequence", session: "tools.allowPageSession", hint: "tools.allowPageSessionHint" },
  web: { question: "tools.webQuestion", consequence: "tools.webConsequence", session: "tools.allowPageSession", hint: "tools.allowWebSessionHint" },
  act: { question: "tools.actQuestion", consequence: "tools.actConsequence", session: "tools.allowActSession", hint: "tools.allowActSessionHint" },
  search: { question: "tools.searchQuestion", consequence: "tools.searchConsequence", session: "tools.allowSearchSession", hint: "tools.allowSearchSessionHint" },
} as const;

export function useAnswer(call: ToolCall) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const answer = async (a: ToolAnswer, note: string | null = null) => {
    setBusy(true);
    setError(null);
    try {
      await ipc.toolCallsAnswer(call.id, a, note);
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  return { busy, error, answer };
}

const QUESTION = {
  write_file: "tools.writeQuestion",
  move_file: "tools.moveQuestion",
  delete_file: "tools.deleteQuestion",
  edit_file: "tools.editQuestion",
} as const;

/** The question asked before changing a file. */
function ChangeConfirmation({ call, session }: { call: ToolCall; session: Session }) {
  const { busy: answering, error, answer } = useAnswer(call);
  const [raising, setRaising] = useState(false);
  const busy = answering || raising;
  const setPermissionLevel = useSessions((s) => s.setPermissionLevel);
  const [note, setNote] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const move = parseMove(call);
  // The content of a file that moves does not change: there is nothing more to show.
  const [loaded, setLoaded] = useState(move !== null);
  // Nothing can be accepted before it is shown.
  const [shown, setShown] = useState(false);

  useEffect(() => {
    if (!loaded) return;
    showIn(box.current, "end");
    // The delay absorbs a double click on the previous question.
    const t = setTimeout(() => setShown(true), 400);
    return () => clearTimeout(t);
  }, [loaded]);
  // Asked at every level: accepting all edits would not change it.
  const sensitive = call.risk === "critical" || call.reason?.includes("secrets") || call.reason?.startsWith("File outside the project");

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        {sensitive ? <ShieldAlert className="size-4 shrink-0 text-warn" /> : <FilePen className="size-4 shrink-0 text-warn" />}
        <span className="min-w-0 break-all select-text">
          <Rich
            text={t(QUESTION[call.tool as keyof typeof QUESTION])}
            parts={{
              target: <span className="font-mono">{visibleText(changedPaths(call)[0] ?? "")}</span>,
              to: <span className="font-mono">{visibleText(move?.to ?? "")}</span>,
            }}
          />
        </span>
      </div>
      {sensitive && <p className="text-warn">{translateMessage(call.reason ?? "")}</p>}
      {!move && <DiffView callId={call.id} onLoaded={() => setLoaded(true)} />}
      <form
        className="flex flex-wrap items-center gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          void answer("deny", note);
        }}
      >
        <Button type="button" size="xs" disabled={busy || !shown} onClick={() => answer("once")}>
          {t("tools.accept")}
        </Button>
        {!sensitive && session.permissionLevel === "confirm" && (
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={busy || !shown}
            onClick={async () => {
              setRaising(true);
              if (await setPermissionLevel(session.rootId ?? session.id, "edits")) await answer("once");
              setRaising(false);
            }}
            title={t("tools.acceptAllHint")}
          >
            {t("tools.acceptAll")}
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

/** The question asked before running a command. */
function CommandConfirmation({ call, session }: { call: ToolCall; session: Session }) {
  const { busy, error, answer } = useAnswer(call);
  const [note, setNote] = useState("");
  const [ready, setReady] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const command = parseCommand(call);
  const critical = call.risk === "critical";

  useEffect(() => {
    showIn(box.current, "nearest");
    // The delay absorbs a double click on the previous question.
    const timer = setTimeout(() => setReady(true), 400);
    return () => clearTimeout(timer);
  }, []);
  if (!command) return null;

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        {critical ? <ShieldAlert className="size-4 shrink-0 text-warn" /> : <SquareTerminal className="size-4 shrink-0 text-warn" />}
        {t("tools.commandQuestion")}
      </div>
      {(critical || session.permissionLevel === "auto" || /^(Changed since|The agent wrote code)/.test(call.reason ?? "")) && <p className="wrap-anywhere text-warn">{visibleText(translateMessage(call.reason ?? ""))}</p>}
      {!critical && ["edits", "auto", "autonomous"].includes(session.permissionLevel) && (
        <p className="text-warn">{t("tools.commandAutonomous")}</p>
      )}
      <p className="text-muted-foreground">{t("tools.commandConsequence", { destination: call.destination ?? "?" })}</p>
      <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-[0.6875rem] text-muted-foreground">
        <dt>{t("tools.commandProgram")}</dt>
        <dd className="font-mono break-all select-text">{visibleText(command.program)}</dd>
        <dt>{t("tools.commandFolder")}</dt>
        <dd className="font-mono break-all select-text">{command.cwd === "." ? (session.worktree?.path ?? t("tools.projectRoot")) : visibleText(command.cwd)}</dd>
        <dt>{t("tools.commandTimeout")}</dt>
        <dd>{formatElapsed(command.timeout * 1000)}</dd>
      </dl>
      {/* Next to the buttons and never cut: in sight when answering. */}
      <pre className="rounded-md bg-accent/40 p-2 font-mono break-all whitespace-pre-wrap select-text">
        {commandLine(command)}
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
        {!critical && (
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={busy || !ready}
            onClick={() => answer("session")}
            title={t("tools.allowCommandSessionHint")}
          >
            {t("tools.allowCommandSession")}
          </Button>
        )}
        {!critical && command.cwd === "." && session.permissionLevel === "autonomous" && (
          <Button
            type="button"
            size="xs"
            variant="outline"
            disabled={busy || !ready}
            onClick={() => answer("project")}
            title={t("tools.allowCommandProjectHint")}
          >
            {t("tools.allowCommandProject")}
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

/** The question asked before a call to an MCP server. */
function ExternalConfirmation({ call, session }: { call: ToolCall; session: Session }) {
  const { busy, error, answer } = useAnswer(call);
  const [note, setNote] = useState("");
  const [ready, setReady] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const external = parseExternal(call);

  useEffect(() => {
    showIn(box.current, "nearest");
    // The delay absorbs a double click on the previous question.
    const timer = setTimeout(() => setReady(true), 400);
    return () => clearTimeout(timer);
  }, []);
  if (!external) return null;

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        <Blocks className="size-4 shrink-0 text-warn" />
        <span className="min-w-0 break-all select-text">
          <Rich
            text={t("tools.externalQuestion")}
            parts={{
              tool: <span className="font-mono">{visibleText(external.tool)}</span>,
              server: <span className="font-mono">{visibleText(external.server)}</span>,
            }}
          />
        </span>
      </div>
      <p className="text-muted-foreground">
        {t(external.at ? "tools.externalConsequenceRemote" : session.projectId === null ? "tools.externalConsequenceAlone" : "tools.externalConsequence", {
          address: external.at,
          destination: call.destination ?? "?",
        })}
      </p>
      {/* Never cut: all that the server will get. */}
      <pre className="rounded-md bg-accent/40 p-2 font-mono break-all whitespace-pre-wrap select-text">
        {visibleLines(call.argsText ?? JSON.stringify(call.args, null, 2))}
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
        <Button
          type="button"
          size="xs"
          variant="outline"
          disabled={busy || !ready}
          onClick={() => answer("session")}
          title={t("tools.allowExternalSessionHint")}
        >
          {t("tools.allowExternalSession")}
        </Button>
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

/** The question asked before an agent looks at the page of the web preview or acts in it, reads one of the web or searches it. */
function PageConfirmation({ call, page }: { call: ToolCall; page: PageTarget }) {
  const { site, address, query, action, element, value } = page;
  const { busy, error, answer } = useAnswer(call);
  const act = action && [t(`tools.act.${action}`), element, value === "" ? '""' : value].filter(Boolean).join("\n");
  const sent = address ?? query ?? act;
  const texts = PAGE_TEXTS[act ? "act" : query !== undefined ? "search" : address !== undefined ? "web" : "page"];
  // Only once at a time: what is sent may repeat a secret file.
  const eachTime = sent !== undefined && call.reason !== null && !WEB.includes(call.reason);
  const [ready, setReady] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    showIn(box.current, "nearest");
    // The delay absorbs a double click on the previous question.
    const timer = setTimeout(() => setReady(true), 400);
    return () => clearTimeout(timer);
  }, []);

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        <Globe className="size-4 shrink-0 text-warn" />
        <span className="min-w-0 break-all select-text">
          <Rich text={t(texts.question)} parts={{ site: <span className="font-mono">{visibleText(site)}</span> }} />
        </span>
      </div>
      {sent !== undefined && (
        <div className="max-h-40 overflow-auto rounded-md bg-accent/40 p-2 font-mono break-all whitespace-pre-wrap select-text">{act ? visibleLines(sent) : visibleText(sent)}</div>
      )}
      <p className="text-muted-foreground">
        <Rich text={t(texts.consequence, { destination: call.destination ?? "?" })} parts={{ site: <span className="font-mono">{visibleText(site)}</span> }} />
      </p>
      {eachTime && <p className="text-warn">{translateMessage(call.reason ?? "")}</p>}
      <div className="flex flex-wrap gap-1.5">
        <Button size="xs" disabled={busy || !ready} onClick={() => answer("once")}>
          {t("tools.allowOnce")}
        </Button>
        {!eachTime && (
          <Button
            size="xs"
            variant="outline"
            disabled={busy || !ready}
            onClick={() => answer("session")}
            title={t(texts.hint)}
          >
            {t(texts.session)}
          </Button>
        )}
        <Button size="xs" variant="destructive" disabled={busy} onClick={() => answer("deny")}>
          {t("tools.refuse")}
        </Button>
      </div>
      {error && <p className="text-destructive">{error}</p>}
    </div>
  );
}

/** The question asked before a commit. */
function CommitConfirmation({ call, session, project }: { call: ToolCall; session: Session; project: number }) {
  const { busy, error, answer } = useAnswer(call);
  const [note, setNote] = useState("");
  const [ready, setReady] = useState(false);
  const [shown, setShown] = useState<string | null>(null);
  const place = useMemo(
    () => ({ project, session: session.worktree ? session.id : null }),
    [project, session.id, session.worktree === null],
  );
  const box = useRef<HTMLDivElement>(null);
  const commit = parseCommit(call);

  useEffect(() => {
    showIn(box.current, "nearest");
    // The delay absorbs a double click on the previous question.
    const timer = setTimeout(() => setReady(true), 400);
    return () => clearTimeout(timer);
  }, []);
  if (!commit) return null;

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        <GitCommitHorizontal className="size-4 shrink-0 text-warn" />
        {t("git.confirmTitle", { count: commit.files.length, branch: visibleText(commit.branch ?? t("git.detached")) })}
      </div>
      <p className="text-muted-foreground">{t("git.confirmText")}</p>
      {commit.branch === null && <p className="text-warn">{t("git.confirmDetached")}</p>}
      {commit.files.some((f) => f.sensitive) && (
        <div className="text-warn">
          {t("git.confirmSensitive")}
          {commit.files.filter((f) => f.sensitive).map((f) => (
            <div key={f.path} className="font-mono break-all">{visibleText(f.path)}</div>
          ))}
        </div>
      )}
      <div className="overflow-hidden rounded-md border border-border">
        {commit.files.map((f) => (
          <div key={f.path}>
            <button
              type="button"
              aria-expanded={shown === f.path}
              title={t("tools.showChanges")}
              onClick={() => setShown(shown === f.path ? null : f.path)}
              className="flex w-full items-center gap-2 px-2 py-0.5 text-left hover:bg-accent/60"
            >
              <FileName file={f} />
            </button>
            {shown === f.path && (
              <div className="flex max-h-96 flex-col">
                <FileChanges place={place} file={f} commit={null} epoch={0} />
              </div>
            )}
          </div>
        ))}
      </div>
      <pre className="rounded-md bg-accent/40 p-2 font-mono break-words whitespace-pre-wrap select-text">
        {commit.message.split("\n").map(visibleText).join("\n")}
      </pre>
      <form
        className="flex flex-wrap items-center gap-1.5"
        onSubmit={(e) => {
          e.preventDefault();
          void answer("deny", note);
        }}
      >
        <Button type="button" size="xs" disabled={busy || !ready} onClick={() => answer("once")}>
          {t("git.confirm")}
        </Button>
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

/** The question asked before reading a file that holds secrets. */
function ReadConfirmation({ call }: { call: ToolCall }) {
  const { busy, error, answer } = useAnswer(call);

  return (
    <div className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        <ShieldAlert className="size-4 shrink-0 text-warn" />
        <span className="min-w-0 break-all select-text">
          <Rich
            text={t("tools.readQuestion")}
            parts={{ target: <span className="font-mono">{visibleText(call.target ?? "")}</span> }}
          />
        </span>
      </div>
      <p className="text-muted-foreground">
        {translateMessage(call.reason ?? "")} {t("tools.readConsequence", { destination: call.destination ?? "?" })}
      </p>
      <div className="flex flex-wrap gap-1.5">
        {call.maskable && (
          <Button size="xs" disabled={busy} onClick={() => answer("masked")} title={t("tools.namesOnlyHint")}>
            {t("tools.namesOnly")}
          </Button>
        )}
        <Button size="xs" variant="outline" disabled={busy} onClick={() => answer("once")}>
          {t("tools.allowOnce")}
        </Button>
        <Button size="xs" variant="outline" disabled={busy} onClick={() => answer("session")} title={t("tools.allowSessionHint")}>
          {t("tools.allowSession")}
        </Button>
        <Button size="xs" variant="destructive" disabled={busy} onClick={() => answer("deny")}>
          {t("tools.refuse")}
        </Button>
      </div>
      {error && <p className="text-destructive">{error}</p>}
    </div>
  );
}

export function ToolCallView({ call, session }: { call: ToolCall; session: Session }) {
  const [open, setOpen] = useState(false);
  const change = isChange(call);
  const removedHint = t(call.tool === "write_file" ? "tools.removedContentHint" : "tools.removedHint");
  const page = parsePage(call);
  const output = useSessions((s) => s.outputs[call.id]);
  if (isAgy(call)) return <AgyCall call={call} />;
  if (call.status === "awaiting") {
    if (isAsk(call)) return <AskConfirmation call={call} />;
    if (change) return <ChangeConfirmation call={call} session={session} />;
    if (isExternal(call.tool)) return <ExternalConfirmation call={call} session={session} />;
    if (page !== null) return <PageConfirmation call={call} page={page} />;
    if (parseCommit(call) && session.projectId !== null) return <CommitConfirmation call={call} session={session} project={session.projectId} />;
    return isCommand(call) ? <CommandConfirmation call={call} session={session} /> : <ReadConfirmation call={call} />;
  }
  if (isAsk(call)) return <AskedAgent call={call} session={session} />;
  const command = parseCommand(call);
  const code = exitCode(call);
  const summary = command ? commandLine(command) : change && call.target ? changedPaths(call).join(" → ") : page ? pageText(page) : summarizeArgs(call.args);
  return (
    <details className="rounded-md border border-border text-xs" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="flex cursor-default flex-wrap items-center gap-x-2 gap-y-1 px-2 py-1.5">
        {command ? (
          <SquareTerminal className="size-3.5 shrink-0 text-muted-foreground" />
        ) : isExternal(call.tool) ? (
          <Blocks className="size-3.5 shrink-0 text-muted-foreground" />
        ) : page !== null ? (
          <Globe className="size-3.5 shrink-0 text-muted-foreground" />
        ) : (
          <Wrench className="size-3.5 shrink-0 text-muted-foreground" />
        )}
        <span className="shrink-0 font-mono">{call.tool}</span>
        <span className="min-w-0 flex-1 basis-32 truncate font-mono text-muted-foreground" title={summary}>{summary}</span>
        <span className="ml-auto flex shrink-0 items-center gap-2">
          {call.scope && !change && <span className="text-[0.6875rem] text-warn">{t(`tools.scope.${call.scope}`)}</span>}
          {!change && call.files.length > 0 && <span className="text-[0.6875rem] text-warn">{t("tools.files", { count: call.files.length })}</span>}
          {call.removedAt && <span className="text-[0.6875rem] text-muted-foreground" title={removedHint}>{t("tools.removed")}</span>}
          {call.review && <span className="text-[0.6875rem] text-warn" title={visibleText(call.review.reason)}>{t("tools.reviewed")}</span>}
          {call.risk && <span className="text-[0.6875rem] text-muted-foreground">{t(`tools.risk.${call.risk}`)}</span>}
          {call.undoneAt ? (
            <StatusPill tone="paused" label={t("undo.undone")} />
          ) : code ? (
            <StatusPill tone="error" label={t("tools.exitCode", { code })} />
          ) : (
            <StatusPill tone={TOOL_TONE[call.status]} label={t(`tools.status.${call.status}`)} />
          )}
        </span>
      </summary>
      {/* Only once open: the results may be long, and a conversation has hundreds. */}
      {open && <div className="flex flex-col gap-2 border-t border-border px-2 py-2">
        {change && call.status === "interrupted" && call.startedAt && (
          <p className="text-warn">{t("tools.maybeWritten")}</p>
        )}
        {isExternal(call.tool) && call.status === "interrupted" && call.startedAt && (
          <p className="text-warn">{t("tools.externalInterrupted")}</p>
        )}
        {call.review && <p className="wrap-anywhere text-muted-foreground">{t("tools.reviewedBy", { model: call.review.model, reason: visibleText(call.review.reason) })}</p>}
        {command && call.status === "interrupted" && call.startedAt && (
          <p className="text-warn">{t("tools.commandInterrupted")}</p>
        )}
        {change && call.target ? (
          <>
            {hasDiff(call) && <DiffView callId={call.id} />}
            <UndoChange call={call} session={session} />
          </>
        ) : (
          <Block title={t("tools.arguments")} text={JSON.stringify(call.args, null, 2)} />
        )}
        {call.status === "running" && output && <Block title={t("tools.output")} text={output} />}
        {call.result !== null && (
          <Block title={call.status === "done" || (command && call.startedAt && call.status !== "denied") ? t("tools.result") : t("tools.reason")} text={call.result} />
        )}
        {call.removedAt && <p className="text-muted-foreground">{removedHint}</p>}
        {call.copied === false && <p className="text-muted-foreground">{t("tools.notCopied")}</p>}
        {!change && call.files.length > 0 && (
          <div className="flex flex-col gap-1">
            <div className="text-[0.6875rem] text-muted-foreground">{t("tools.filesTitle")}</div>
            <ul className="max-h-60 overflow-auto font-mono text-[0.6875rem]">
              {call.files.map((f) => (
                <li key={f.path} className="flex gap-2">
                  <span className="break-all select-text">{visibleText(f.path)}</span>
                  <span className="ml-auto shrink-0 font-sans text-muted-foreground">
                    {t(`tools.fileKind.${f.kind}`)}
                    {!f.kept && ` · ${t("tools.fileNotKept")}`}
                  </span>
                </li>
              ))}
            </ul>
            <UndoChange call={call} session={session} />
          </div>
        )}
      </div>}
    </details>
  );
}

export function Block({ title, text }: { title: string; text: string }) {
  return (
    <div>
      <div className="mb-1 text-[0.6875rem] text-muted-foreground">{title}</div>
      <pre className="max-h-60 overflow-auto rounded-md bg-accent/40 p-2 font-mono text-[0.6875rem] whitespace-pre-wrap select-text">
        {text}
      </pre>
    </div>
  );
}
