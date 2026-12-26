import { CircleCheck, CircleX, Repeat, Square, TriangleAlert, X } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type CheckLoop, type Session } from "@/lib/ipc";
import { useChecks } from "@/stores/checks";
import { atWork, useLoops } from "@/stores/loops";
import { Output, shownOutput } from "./ProjectCheck";

const DEFAULT_FIXES = 5;
const MAX_FIXES = 20;

/** Button of the composer: opens the form, or asks for the command of the project if there is none. */
export function LoopButton({ session, onOpen, onEdit, onError }: { session: Session; onOpen(command: string): void; onEdit(): void; onError(text: string): void }) {
  const active = useLoops((s) => atWork(s.bySession[session.id]));
  const checking = useChecks((s) => s.bySession[session.id]?.running ?? false);
  const click = async () => {
    if (session.projectId === null) return;
    try {
      const c = await ipc.checksGet(session.projectId);
      if (c.check) onOpen(c.check.command);
      else onEdit();
    } catch (e) {
      onError(errorMessage(e));
    }
  };
  return (
    <Button type="button" size="sm" variant="ghost" onClick={click} disabled={active || checking || session.status === "running"} title={t("loop.hint")}>
      <Repeat /> {t("loop.button")}
    </Button>
  );
}

/** `withMessage`: something is written, sent first. `send`: whether it left. */
export function LoopForm({
  session,
  command,
  withMessage,
  send,
  onClose,
}: {
  session: Session;
  command: string;
  withMessage: boolean;
  send(): Promise<boolean>;
  onClose(): void;
}) {
  const [fixes, setFixes] = useState(DEFAULT_FIXES);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { start, stop, dismiss } = useLoops.getState();
  const go = async () => {
    setBusy(true);
    const why = await start(session.id, fixes, !withMessage);
    if (why !== null) {
      setError(why);
      setBusy(false);
      return;
    }
    useChecks.getState().dismiss(session.id);
    onClose();
    // Nothing left: there is no answer to wait for.
    if (withMessage && !(await send())) {
      await stop(session.id);
      await dismiss(session.id);
    }
  };
  return (
    <div data-loop-form className="mb-2 space-y-2 rounded-lg border border-border bg-card/60 p-2.5 text-xs">
      <p className="font-medium">
        {t("loop.title")} <code className="ml-1 font-normal text-muted-foreground">{command}</code>
      </p>
      <p className="text-muted-foreground">{t("loop.about")}</p>
      <label className="flex items-center gap-2 text-muted-foreground">
        {t("loop.max")}
        <input
          type="number"
          min={1}
          max={MAX_FIXES}
          value={fixes}
          onChange={(e) => setFixes(Math.round(Number(e.target.value)))}
          className="h-6 w-16 rounded-md border border-input bg-input/30 px-1.5 text-foreground outline-none focus:border-ring"
        />
      </label>
      {error && <p className="whitespace-pre-wrap text-destructive select-text">{error}</p>}
      <div className="flex flex-wrap gap-2">
        <Button type="button" size="sm" onClick={() => void go()} disabled={busy}>
          {t(withMessage ? "loop.send" : "loop.checkNow")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onClose}>
          {t("common.cancel")}
        </Button>
      </div>
    </div>
  );
}

function label(l: CheckLoop): string {
  switch (l.state) {
    case "answering":
      return l.fixes === 0 ? t("loop.answering") : t("loop.fixing", { fixes: l.fixes, max: l.maxFixes });
    case "checking":
      return t("check.running");
    case "passed":
      return l.fixes === 0 ? t("loop.passedAtOnce") : t("loop.passed", { count: l.fixes });
    case "limitReached":
      return t("loop.limitReached", { count: l.fixes });
    case "stuck":
      return t("loop.stuck");
    case "stopped":
      return t("loop.stopped");
    case "failed":
      return t("loop.failed");
  }
}

/** Above the message being written: where the loop is, then how it ended. */
export function LoopPanel({ session }: { session: Session }) {
  const loop = useLoops((s) => s.bySession[session.id]);
  const { stop, dismiss } = useLoops.getState();
  if (!loop) return null;
  const active = atWork(loop);
  return (
    <div data-loop={loop.state} className="mb-2 rounded-lg border border-border bg-card/60 text-xs">
      <div className="flex items-center gap-2 px-2.5 py-1.5" role="status">
        {active ? (
          <span className="size-2 animate-pulse rounded-full bg-primary" />
        ) : loop.state === "passed" ? (
          <CircleCheck className="size-4 text-ok" />
        ) : (
          <CircleX className="size-4 text-destructive" />
        )}
        <span className="min-w-0 flex-1 truncate">
          {label(loop)} <code className="ml-2 text-muted-foreground">{loop.check.command}</code>
        </span>
        {active ? (
          <Button type="button" size="sm" variant="destructive" onClick={() => void stop(session.id)}>
            <Square /> {t("chat.stop")}
          </Button>
        ) : (
          <Button type="button" size="sm" variant="ghost" onClick={() => void dismiss(session.id)} aria-label={t("common.close")}>
            <X />
          </Button>
        )}
      </div>
      {loop.testsChanged.length > 0 && (
        <p className="flex items-start gap-2 border-t border-border px-2.5 py-1.5 text-warn select-text">
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          <span>{t("loop.testsChanged", { files: loop.testsChanged.join(", ") })}</span>
        </p>
      )}
      {loop.error && <p className="border-t border-border px-2.5 py-1.5 whitespace-pre-wrap text-destructive select-text">{translateMessage(loop.error)}</p>}
      {!active && loop.result && !loop.result.passed && <Output text={shownOutput(loop.result.output)} follow={false} />}
    </div>
  );
}
