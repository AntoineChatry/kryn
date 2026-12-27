import { CircleCheck, CircleX, Plus, Repeat, Square, TriangleAlert, X } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Result } from "@/features/preview/PageTests";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type CheckLoop, type PageTest, type RelayStep, type Session } from "@/lib/ipc";
import { useChecks } from "@/stores/checks";
import { atWork, useLoops } from "@/stores/loops";
import { usePreview } from "@/stores/preview";
import { useProjects } from "@/stores/projects";
import { ModelPicker } from "./ModelPicker";
import { Output, shownOutput } from "./ProjectCheck";

const DEFAULT_FIXES = 5;
const MAX_FIXES = 20;
const MAX_RELAY = 3;
const OPEN_WAIT_MS = 15_000;

/** What can be chosen in the form. `command`: that of the project. */
export interface LoopOffer {
  command: string | null;
  tests: PageTest[];
}

/** Opens the preview if no page is there. Returns whether there is one. */
async function pageOpen(project: number, address: string): Promise<boolean> {
  if (await ipc.previewState()) return true;
  usePreview.getState().visit(project, address, null);
  for (const end = Date.now() + OPEN_WAIT_MS; Date.now() < end; ) {
    await new Promise((r) => window.setTimeout(r, 200));
    if (await ipc.previewState()) return true;
  }
  return false;
}

/** Button of the composer: opens the form, or asks for the command of the project if there is none. */
export function LoopButton({ session, onOpen, onEdit, onError }: { session: Session; onOpen(offer: LoopOffer): void; onEdit(): void; onError(text: string): void }) {
  const active = useLoops((s) => atWork(s.bySession[session.id]));
  const checking = useChecks((s) => s.bySession[session.id]?.running ?? false);
  const click = async () => {
    if (session.projectId === null) return;
    try {
      const [c, tests] = await Promise.all([ipc.checksGet(session.projectId), ipc.pageTestsList(session.projectId)]);
      if (c.check || tests.length > 0) onOpen({ command: c.check?.command ?? null, tests });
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
  offer,
  withMessage,
  send,
  onClose,
}: {
  session: Session;
  offer: LoopOffer;
  withMessage: boolean;
  send(): Promise<boolean>;
  onClose(): void;
}) {
  const [fixes, setFixes] = useState(DEFAULT_FIXES);
  const [relay, setRelay] = useState<{ key: number; step: RelayStep | null }[]>([]);
  const [command, setCommand] = useState(offer.command !== null);
  const [tests, setTests] = useState<number[]>(offer.command === null ? offer.tests.map((x) => x.id) : []);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const localOnly = useProjects((s) => s.projects.find((p) => p.id === session.projectId)?.localOnly);
  const { start, stop, dismiss } = useLoops.getState();
  const go = async () => {
    setBusy(true);
    const refuse = (why: string) => {
      setError(why);
      setBusy(false);
    };
    const first = offer.tests.find((x) => tests.includes(x.id));
    try {
      if (first && !(await pageOpen(first.projectId, first.address))) return refuse(t("preview.tests.why.notLoaded"));
    } catch (e) {
      return refuse(errorMessage(e));
    }
    const why = await start(session.id, fixes, !withMessage, { command, pageTests: tests }, relay.flatMap((r) => r.step ?? []));
    if (why !== null) return refuse(why);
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
      <fieldset className="flex flex-col items-start gap-1">
        <legend className="mb-1 font-medium">{t("loop.title")}</legend>
        {offer.command !== null && (
          <label className="flex max-w-full items-center gap-1.5">
            <input type="checkbox" checked={command} onChange={(e) => setCommand(e.target.checked)} className="accent-primary" />
            <code className="min-w-0 truncate text-muted-foreground">{offer.command}</code>
          </label>
        )}
        {offer.tests.map((x) => (
          <label key={x.id} className="flex max-w-full items-center gap-1.5">
            <input
              type="checkbox"
              checked={tests.includes(x.id)}
              // In their order, whatever that of the clicks.
              onChange={(e) => setTests(offer.tests.map((o) => o.id).filter((id) => (id === x.id ? e.target.checked : tests.includes(id))))}
              className="accent-primary"
            />
            <span className="min-w-0 truncate">{t("loop.pageTest", { name: x.name })}</span>
          </label>
        ))}
      </fieldset>
      <p className="text-muted-foreground">{t("loop.about")}</p>
      {tests.length > 0 && <p className="text-muted-foreground">{t("loop.aboutPage")}</p>}
      {tests.length > 0 && session.worktree && <p className="text-warn">{t("loop.pageCopy")}</p>}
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
      <div className="flex flex-col items-start gap-1.5">
        {relay.map((r, i) => (
          <div key={r.key} className="flex max-w-full items-center gap-2 text-muted-foreground">
            <span className="shrink-0">{t(i === 0 ? "loop.ifStuck" : "loop.thenModel")}</span>
            <ModelPicker value={r.step} onChange={(step) => setRelay((all) => all.map((x) => (x.key === r.key ? { ...x, step } : x)))} className="h-6" agy="alone" localOnly={localOnly} />
            <Button type="button" size="icon-sm" variant="ghost" aria-label={t("loop.removeModel")} title={t("loop.removeModel")} onClick={() => setRelay((all) => all.filter((x) => x.key !== r.key))}>
              <X />
            </Button>
          </div>
        ))}
        {relay.length < MAX_RELAY && (
          <Button type="button" size="sm" variant="ghost" onClick={() => setRelay((all) => [...all, { key: (all.at(-1)?.key ?? 0) + 1, step: null }])}>
            <Plus /> {t("loop.addModel")}
          </Button>
        )}
        {relay.length > 0 && <p className="text-muted-foreground">{t("loop.relayHint")}</p>}
      </div>
      {error && <p className="whitespace-pre-wrap text-destructive select-text">{error}</p>}
      <div className="flex flex-wrap gap-2">
        <Button type="button" size="sm" onClick={() => void go()} disabled={busy || (!command && tests.length === 0) || relay.some((r) => r.step === null)}>
          {t(withMessage ? "loop.send" : "loop.checkNow")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={onClose} disabled={busy}>
          {t("common.cancel")}
        </Button>
      </div>
    </div>
  );
}

function label(l: CheckLoop): string {
  const fixes = l.earlierFixes + l.fixes;
  switch (l.state) {
    case "answering":
      return l.fixes === 0 ? t("loop.answering") : t("loop.fixing", { fixes: l.fixes, max: l.maxFixes });
    case "checking":
      return t("check.running");
    case "passed":
      return fixes === 0 ? t("loop.passedAtOnce") : t("loop.passed", { count: fixes });
    case "limitReached":
      return t("loop.limitReached", { count: fixes });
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
          {label(loop)}
          {loop.check && <code className="ml-2 text-muted-foreground">{loop.check.command}</code>}
          {loop.pageTests.length > 0 && <span className="ml-2 text-muted-foreground">{loop.pageTests.map((x) => x.name).join(", ")}</span>}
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
      {loop.taken > 0 && (
        <p className="border-t border-border px-2.5 py-1.5 text-muted-foreground select-text">
          {t("loop.relayed", { model: loop.relay[loop.taken - 1].model, taken: loop.taken, total: loop.relay.length })}
        </p>
      )}
      {loop.testsChanged.length > 0 && (
        <p className="flex items-start gap-2 border-t border-border px-2.5 py-1.5 text-warn select-text">
          <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
          <span>{t("loop.testsChanged", { files: loop.testsChanged.join(", ") })}</span>
        </p>
      )}
      {loop.error && <p className="border-t border-border px-2.5 py-1.5 whitespace-pre-wrap text-destructive select-text">{translateMessage(loop.error)}</p>}
      {!active && loop.result && !loop.result.passed && <Output text={shownOutput(loop.result.output)} follow={false} />}
      {!active && !loop.error && loop.page && !loop.page.result.passed && (
        <div className="max-h-48 overflow-auto border-t border-border px-2.5 py-1.5">
          <Result {...loop.page} />
        </div>
      )}
    </div>
  );
}
