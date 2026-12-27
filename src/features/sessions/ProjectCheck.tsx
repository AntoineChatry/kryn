import { CircleCheck, CircleX, ListChecks, Pencil, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { formatNumber, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type CheckRun, type Session } from "@/lib/ipc";
import { outputForAgent, useChecks } from "@/stores/checks";
import { atWork, useLoops } from "@/stores/loops";

/** Text proposed to the agent after a failed check: the user reads it before sending. */
export function failureMessage(r: CheckRun): string {
  const ending = r.ending === "timedOut" ? t("check.timedOut") : t("check.exitCode", { code: r.exitCode ?? "?" });
  const output = outputForAgent(r.output);
  // Longer than any run of backticks of the output, which would end the block.
  const fence = "`".repeat(Math.max(3, ...(output.match(/`+/g) ?? []).map((m) => m.length + 1)));
  return t("check.toAgent", { command: r.command, ending: ending.toLowerCase(), output, fence });
}

const ENV_NOTE = "Note: the environment of .kryn/project.toml was not applied: ";

/** The output, with the line Kryn adds when `.kryn/project.toml` was not applied in the language of the interface. */
export function shownOutput(output: string): string {
  if (!output.startsWith(ENV_NOTE)) return output;
  const end = output.indexOf("\n");
  const why = output.slice(ENV_NOTE.length, end < 0 ? undefined : end);
  return t("check.envNote", { why: translateMessage(why) }) + (end < 0 ? "" : output.slice(end));
}

function endingLabel(r: CheckRun): string {
  if (r.ending === "timedOut") return t("check.timedOut");
  if (r.ending === "stopped") return t("check.stopped");
  return r.passed ? t("check.passed") : t("check.failed", { code: r.exitCode ?? "?" });
}

/** Button of the composer: runs the command of the project, or asks for it the first time. */
/** Runs the check of the project in this session, or asks for its command if there is none. */
export async function startCheck(session: Session, onEdit: () => void) {
  if (session.projectId === null) return;
  try {
    const c = await ipc.checksGet(session.projectId);
    if (c.check) void useChecks.getState().run(session.id);
    else onEdit();
  } catch (e) {
    useChecks.setState((s) => ({
      bySession: { ...s.bySession, [session.id]: { running: false, output: "", result: null, error: errorMessage(e) } },
    }));
  }
}

export function CheckButton({ session, onEdit }: { session: Session; onEdit(): void }) {
  const state = useChecks((s) => s.bySession[session.id]);
  const looping = useLoops((s) => atWork(s.bySession[session.id]));
  const [busy, setBusy] = useState(false);
  const click = async () => {
    setBusy(true);
    await startCheck(session, onEdit);
    setBusy(false);
  };
  return (
    <Button type="button" size="sm" variant="ghost" onClick={click} disabled={busy || looping || state?.running || session.status === "running"} title={t("check.hint")}>
      <ListChecks /> {t("check.button")}
    </Button>
  );
}

/** Above the message being written: the command to set, the check running, or its result. */
export function CheckPanel({
  session,
  editing,
  onEditing,
  onGiveToAgent,
}: {
  session: Session;
  editing: boolean;
  onEditing(on: boolean): void;
  onGiveToAgent(text: string): void;
}) {
  const state = useChecks((s) => s.bySession[session.id]);
  const { run, stop, dismiss } = useChecks();
  if (editing && session.projectId !== null) {
    return (
      <CommandEditor
        project={session.projectId}
        onClose={() => onEditing(false)}
        onSaved={(runNow) => {
          onEditing(false);
          if (runNow) void run(session.id);
        }}
      />
    );
  }
  if (!state) return null;
  const r = state.result;
  return (
    <div className="mb-2 rounded-lg border border-border bg-card/60 text-xs">
      <div className="flex items-center gap-2 px-2.5 py-1.5">
        {state.running ? (
          <span className="size-2 animate-pulse rounded-full bg-primary" />
        ) : r?.passed ? (
          <CircleCheck className="size-4 text-ok" />
        ) : (
          <CircleX className="size-4 text-destructive" />
        )}
        <span className="min-w-0 flex-1 truncate">
          {state.running
            ? t("check.running")
            : r
              ? `${endingLabel(r)} · ${formatNumber(r.durationMs / 1000, 1)} s`
              : t("check.error")}
          {r && <code className="ml-2 text-muted-foreground">{r.command}</code>}
        </span>
        {state.running ? (
          <Button type="button" size="sm" variant="destructive" onClick={() => void stop(session.id)}>
            <Square /> {t("chat.stop")}
          </Button>
        ) : (
          <>
            {r && !r.passed && r.ending !== "stopped" && (
              <Button type="button" size="sm" onClick={() => onGiveToAgent(failureMessage(r))} title={t("check.toAgentHint")}>
                {t("check.giveToAgent")}
              </Button>
            )}
            <Button type="button" size="sm" variant="ghost" onClick={() => onEditing(true)} title={t("check.change")}>
              <Pencil />
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => dismiss(session.id)} aria-label={t("common.close")}>
              <X />
            </Button>
          </>
        )}
      </div>
      {state.error && <p className="border-t border-border px-2.5 py-1.5 whitespace-pre-wrap text-destructive select-text">{translateMessage(state.error)}</p>}
      {(state.running || (r && !r.passed)) && <Output text={shownOutput(state.output)} follow={state.running} />}
    </div>
  );
}

export function Output({ text, follow }: { text: string; follow: boolean }) {
  const ref = useRef<HTMLPreElement>(null);
  useEffect(() => {
    if (follow && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [text, follow]);
  return (
    <pre ref={ref} className="max-h-48 overflow-auto border-t border-border px-2.5 py-1.5 font-mono text-[0.6875rem] whitespace-pre-wrap text-muted-foreground select-text">
      {text || "…"}
    </pre>
  );
}

function CommandEditor({ project, onClose, onSaved }: { project: number; onClose(): void; onSaved(runNow: boolean): void }) {
  const [command, setCommand] = useState("");
  const [timeout, setTimeout_] = useState(600);
  const [had, setHad] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    ipc.checksGet(project).then(
      (c) => {
        setCommand(c.check?.command ?? c.suggestion ?? "");
        setTimeout_(c.check?.timeoutS ?? c.defaultTimeoutS);
        setHad(c.check !== null);
      },
      (e) => setError(errorMessage(e)),
    );
  }, [project]);
  const save = async (runNow: boolean) => {
    try {
      await ipc.checksSet(project, command.trim() ? { command, timeoutS: timeout } : null);
      onSaved(runNow && command.trim() !== "");
    } catch (e) {
      setError(errorMessage(e));
    }
  };
  return (
    <div className="mb-2 space-y-2 rounded-lg border border-border bg-card/60 p-2.5 text-xs">
      <label className="block font-medium" htmlFor="check-command">
        {t("check.commandLabel")}
      </label>
      <input
        id="check-command"
        autoFocus
        value={command}
        placeholder="npm test"
        onChange={(e) => setCommand(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && command.trim()) void save(true);
          if (e.key === "Escape") onClose();
        }}
        className="h-7 w-full rounded-md border border-input bg-input/30 px-2 font-mono outline-none select-text focus:border-ring"
      />
      <p className="text-muted-foreground">{t("check.commandHint")}</p>
      <label className="flex items-center gap-2 text-muted-foreground">
        {t("check.timeout")}
        <input
          type="number"
          min={1}
          max={1800}
          value={timeout}
          onChange={(e) => setTimeout_(Math.round(Number(e.target.value)))}
          className="h-6 w-20 rounded-md border border-input bg-input/30 px-1.5 text-foreground outline-none focus:border-ring"
        />
      </label>
      {error && <p className="whitespace-pre-wrap text-destructive select-text">{translateMessage(error)}</p>}
      <div className="flex flex-wrap gap-2">
        <Button type="button" size="sm" onClick={() => void save(true)} disabled={!command.trim()}>
          {t("check.saveAndRun")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={() => void save(false)} disabled={!command.trim() && !had}>
          {command.trim() ? t("common.save") : t("check.remove")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
      </div>
    </div>
  );
}
