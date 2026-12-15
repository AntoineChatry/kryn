import { FilePen, ShieldAlert, Wrench } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { StatusPill, type StatusTone } from "@/components/ui/status-pill";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { Rich } from "@/i18n/Rich";
import { errorMessage, ipc, type ToolAnswer, type ToolCall } from "@/lib/ipc";
import { summarizeArgs, visibleText } from "@/lib/tool-calls";
import { DiffView } from "./DiffView";

const TONE: Record<ToolCall["status"], StatusTone> = {
  awaiting: "warn",
  pending: "idle",
  running: "ok",
  done: "done",
  error: "error",
  denied: "warn",
  cancelled: "paused",
  interrupted: "warn",
};

const isChange = (call: ToolCall) => call.tool === "edit_file" || call.tool === "write_file";

function useAnswer(call: ToolCall) {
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

/** The question asked before changing a file. */
function ChangeConfirmation({ call }: { call: ToolCall }) {
  const { busy, error, answer } = useAnswer(call);
  const [note, setNote] = useState("");
  const box = useRef<HTMLDivElement>(null);
  const [loaded, setLoaded] = useState(false);
  // Nothing can be accepted before it is shown.
  const [shown, setShown] = useState(false);

  useEffect(() => {
    if (!loaded) return;
    box.current?.scrollIntoView({ block: "end" });
    // The delay absorbs a double click on the previous question.
    const t = setTimeout(() => setShown(true), 400);
    return () => clearTimeout(t);
  }, [loaded]);
  const sensitive = call.risk === "critical" || call.reason?.includes("secrets");

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        {sensitive ? <ShieldAlert className="size-4 shrink-0 text-warn" /> : <FilePen className="size-4 shrink-0 text-warn" />}
        <span className="min-w-0 break-all select-text">
          <Rich
            text={call.tool === "write_file" ? t("tools.writeQuestion") : t("tools.editQuestion")}
            parts={{ target: <span className="font-mono">{visibleText(call.target ?? "")}</span> }}
          />
        </span>
      </div>
      {sensitive && <p className="text-warn">{translateMessage(call.reason ?? "")}</p>}
      <DiffView callId={call.id} onLoaded={() => setLoaded(true)} />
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

export function ToolCallView({ call }: { call: ToolCall }) {
  const [open, setOpen] = useState(false);
  const change = isChange(call);
  if (call.status === "awaiting") return change ? <ChangeConfirmation call={call} /> : <ReadConfirmation call={call} />;
  return (
    <details className="rounded-md border border-border text-xs" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="flex cursor-default items-center gap-2 px-2 py-1.5">
        <Wrench className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="shrink-0 font-mono">{call.tool}</span>
        <span className="truncate font-mono text-muted-foreground">{change && call.target ? call.target : summarizeArgs(call.args)}</span>
        <span className="ml-auto flex shrink-0 items-center gap-2">
          {call.scope && !change && <span className="text-[11px] text-warn">{t(`tools.scope.${call.scope}`)}</span>}
          {call.risk && <span className="text-[11px] text-muted-foreground">{t(`tools.risk.${call.risk}`)}</span>}
          <StatusPill tone={TONE[call.status]} label={t(`tools.status.${call.status}`)} />
        </span>
      </summary>
      <div className="flex flex-col gap-2 border-t border-border px-2 py-2">
        {change && call.status === "interrupted" && call.startedAt && (
          <p className="text-warn">{t("tools.maybeWritten")}</p>
        )}
        {change && call.target ? (
          open && <DiffView callId={call.id} />
        ) : (
          <Block title={t("tools.arguments")} text={JSON.stringify(call.args, null, 2)} />
        )}
        {call.result !== null && (
          <Block title={call.status === "done" ? t("tools.result") : t("tools.reason")} text={call.result} />
        )}
      </div>
    </details>
  );
}

function Block({ title, text }: { title: string; text: string }) {
  return (
    <div>
      <div className="mb-1 text-[11px] text-muted-foreground">{title}</div>
      <pre className="max-h-60 overflow-auto rounded-md bg-accent/40 p-2 font-mono text-[11px] whitespace-pre-wrap select-text">
        {text}
      </pre>
    </div>
  );
}
