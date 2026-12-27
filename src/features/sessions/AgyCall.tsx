import { Orbit, ShieldAlert } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { StatusPill } from "@/components/ui/status-pill";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type ToolCall } from "@/lib/ipc";
import { showIn } from "@/lib/show-in";
import { parseAgy, visibleLines, visibleText } from "@/lib/tool-calls";
import { FileDiffView } from "./DiffView";
import { Block, TOOL_TONE, useAnswer } from "./ToolCallView";

/** The changes and the arguments of a call of Antigravity, whole. */
function Details({ call, onLoaded }: { call: ToolCall; onLoaded?: () => void }) {
  const { input, changes, cut } = parseAgy(call);
  const [diffs, setDiffs] = useState<Awaited<ReturnType<typeof ipc.toolCallsChanges>> | null>(changes.length === 0 ? [] : null);
  const [error, setError] = useState<string | null>(null);
  const loaded = useRef(onLoaded);
  loaded.current = onLoaded;
  const files = changes.join("\n");

  useEffect(() => {
    if (!files) return;
    let stale = false;
    ipc.toolCallsChanges(call.id).then(
      (d) => !stale && setDiffs(d),
      (e) => !stale && setError(errorMessage(e)),
    );
    return () => {
      stale = true;
    };
    // Once done, it tells more than with the question.
  }, [call.id, files, call.status]);
  useEffect(() => {
    if (diffs) loaded.current?.();
  }, [diffs]);

  return (
    <>
      {cut && <p className="text-warn">{t("antigravity.cut")}</p>}
      {error && <p className="text-destructive">{error}</p>}
      {files && !diffs && !error && <p className="text-muted-foreground">{t("diff.loading")}</p>}
      {/* Without its text: too long, or a file of secrets. */}
      {diffs && changes.filter((path) => !diffs.some((d) => d.path === path)).map((path) => (
        <p key={path} className="font-mono break-all select-text">{visibleText(path)}</p>
      ))}
      {diffs?.map((d, i) => (
        <div key={i} className="flex flex-col gap-1">
          {d.blind && <p className="text-warn">{t("antigravity.blind")}</p>}
          <FileDiffView diff={d} className="max-h-96" />
        </div>
      ))}
      {input != null && (
        <pre className="rounded-md bg-accent/40 p-2 font-mono text-[0.6875rem] break-all whitespace-pre-wrap select-text">
          {visibleLines(typeof input === "string" ? input : JSON.stringify(input, null, 2))}
        </pre>
      )}
    </>
  );
}

/** The question that Antigravity asks before it does something. */
function AgyConfirmation({ call }: { call: ToolCall }) {
  const { busy, error, answer } = useAnswer(call);
  const { title, special, lasting } = parseAgy(call);
  // Nothing can be allowed before what was kept of it is shown.
  const [loaded, setLoaded] = useState(false);
  const [ready, setReady] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!loaded) return;
    showIn(box.current, "nearest");
    // The delay absorbs a double click on the previous question.
    const timer = setTimeout(() => setReady(true), 400);
    return () => clearTimeout(timer);
  }, [loaded]);

  return (
    <div ref={box} className="flex flex-col gap-2 rounded-md border border-warn/40 bg-warn/8 px-3 py-2 text-xs">
      <div className="flex items-center gap-2 font-medium">
        {call.risk === "critical" ? <ShieldAlert className="size-4 shrink-0 text-warn" /> : <Orbit className="size-4 shrink-0 text-warn" />}
        {t("antigravity.question")}
      </div>
      {title && <p className="font-mono break-all whitespace-pre-wrap select-text">{visibleLines(title)}</p>}
      {special && <p className="text-warn">{t("antigravity.special")}</p>}
      {!special && call.risk === "critical" && <p className="text-warn">{t("antigravity.deletes")}</p>}
      <Details call={call} onLoaded={() => setLoaded(true)} />
      <p className="text-muted-foreground">{t(lasting ? "antigravity.lasting" : "antigravity.consequence")}</p>
      <div className="flex flex-wrap gap-1.5">
        {!lasting && (
          <Button size="xs" disabled={busy || !ready} onClick={() => answer("once")}>
            {t("tools.allowOnce")}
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

/** Something that Antigravity did, or wants to do. */
export function AgyCall({ call }: { call: ToolCall }) {
  const [open, setOpen] = useState(false);
  if (call.status === "awaiting") return <AgyConfirmation call={call} />;
  const { name, title, changes, asked } = parseAgy(call);
  const summary = visibleText(changes.length > 0 ? changes.join(", ") : (title ?? ""));
  return (
    <details className="rounded-md border border-border text-xs" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="flex cursor-default flex-wrap items-center gap-x-2 gap-y-1 px-2 py-1.5">
        <Orbit className="size-3.5 shrink-0 text-muted-foreground" />
        <span className="shrink-0 font-mono">{visibleText(name)}</span>
        <span className="min-w-0 flex-1 basis-32 truncate font-mono text-muted-foreground" title={summary}>{summary}</span>
        <span className="ml-auto flex shrink-0 items-center gap-2">
          {/* It decided alone, from its own rules. */}
          {!asked && call.decision === null && call.risk !== "read" && ["running", "done", "error"].includes(call.status) && <span className="text-[0.6875rem] text-warn" title={t("antigravity.notAskedHint")}>{t("antigravity.notAsked")}</span>}
          {call.decision === "deny" && call.status === "done" && <span className="text-[0.6875rem] text-destructive">{t("antigravity.despite")}</span>}
          {call.scope && <span className="text-[0.6875rem] text-warn">{t(`tools.scope.${call.scope}`)}</span>}
          {call.risk && <span className="text-[0.6875rem] text-muted-foreground">{t(`tools.risk.${call.risk}`)}</span>}
          <StatusPill tone={TOOL_TONE[call.status]} label={t(`tools.status.${call.status}`)} />
        </span>
      </summary>
      {open && (
        <div className="flex flex-col gap-2 border-t border-border px-2 py-2">
          {title && changes.length > 0 && <p className="font-mono break-all select-text">{visibleLines(title)}</p>}
          <Details call={call} />
          {call.result !== null && <Block title={t(call.status === "done" ? "tools.result" : "tools.reason")} text={translateMessage(call.result)} />}
        </div>
      )}
    </details>
  );
}
