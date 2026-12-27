import { LoaderCircle, ScrollText } from "lucide-react";
import { useState } from "react";
import { Markdown } from "@/components/Markdown";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { formatNumber, t } from "@/i18n";
import { KEYS, settings } from "@/lib/settings";
import { currentSummary, proposesSummary, readSummaryAt, sizeAfter } from "@/lib/summary";
import type { Message, Session, Summary } from "@/lib/ipc";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";
import { useContextUse } from "./ContextGauge";

/** Above the message box, once the conversation is long. */
export function SummaryProposal({ session }: { session: Session }) {
  const use = useContextUse(session);
  const destination = useProviders((s) => s.providers.find((p) => p.id === session.providerId)?.baseUrl);
  const summary = useSessions((s) => currentSummary(s.summaries[session.id], destination));
  const messages = useSessions((s) => s.messages[session.id]);
  const answered = useSessions((s) => s.summaryAnswered[session.id]);
  const at = readSummaryAt(settings.get<unknown>(KEYS.summaryAt, null));
  if (session.antigravity || !use || !proposesSummary(use, at, summary ? sizeAfter(messages ?? [], summary) : null, answered, summary?.id)) return null;
  const answer = () =>
    useSessions.setState((s) => ({ summaryAnswered: { ...s.summaryAnswered, [session.id]: { used: use.used, size: use.size, summary: summary?.id } } }));
  return (
    <div role="status" className="mb-2 flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-md border border-border px-2 py-1.5 text-xs">
      <ScrollText className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="min-w-40 flex-1">
        {t("summary.propose", { used: formatNumber(use.used) })} <span className="text-muted-foreground">{t("summary.proposeHint")}</span>
      </span>
      <span className="flex gap-1.5">
        <Button
          type="button"
          size="sm"
          variant="secondary"
          // Failed or stopped: proposed again. Done, then removed: not at once.
          onClick={() => void useSessions.getState().compact(session.id).then((done) => done && answer())}
        >
          {t("summary.accept")}
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={answer}>
          {t("summary.later")}
        </Button>
      </span>
    </div>
  );
}

/** At the end of the conversation: while `/compact` works, then until the next message, as the mark may be far above. */
export function Summarizing({ session }: { session: Session }) {
  const working = useSessions((s) => s.compacting.has(session.id));
  const done = useSessions((s) => {
    const last = s.summaries[session.id]?.at(-1);
    return last !== undefined && last.createdAt > (s.messages[session.id]?.at(-1)?.createdAt ?? "");
  });
  if (!working) return done && <p className="px-3 text-xs text-muted-foreground">{t("summary.done")}</p>;
  return (
    <div role="status" className="flex items-center gap-2 px-3 text-xs text-muted-foreground">
      <LoaderCircle className="size-3.5 animate-spin" /> {t("summary.working")}
    </div>
  );
}

/** After the last message that a summary covers. */
export function SummaryMark({ summary, all, messages, session }: { summary: Summary; all: Summary[]; messages: Message[]; session: Session }) {
  const removeSummary = useSessions((s) => s.removeSummary);
  const destination = useProviders((s) => s.providers.find((p) => p.id === session.providerId)?.baseUrl);
  const [asking, setAsking] = useState(false);
  const last = currentSummary(all, summary.destination)?.id === summary.id;
  const used = last && destination === summary.destination;
  const after = sizeAfter(messages, summary);
  const sizes =
    summary.promptTokens === null
      ? null
      : after === null
        ? t("summary.before", { before: formatNumber(summary.promptTokens) })
        : t("summary.sizes", { before: formatNumber(summary.promptTokens), after: formatNumber(after) });
  return (
    <details data-summary={summary.id} className="mt-3 rounded-md border border-dashed border-border px-3 py-1.5 text-xs text-muted-foreground">
      <summary className="flex cursor-default flex-wrap items-center gap-x-2 gap-y-1">
        <ScrollText className="size-3.5 shrink-0" />
        <span className="font-medium text-foreground">{t("summary.here")}</span>
        <span>{summary.model}</span>
        {sizes && <span className="tabular-nums">· {sizes}</span>}
      </summary>
      <div className="mt-1.5 flex flex-col gap-2 text-foreground">
        <p className="text-muted-foreground">
          {used ? t("summary.used") : last ? t("summary.elsewhere", { provider: summary.providerName }) : t("summary.replaced")}
        </p>
        <Markdown text={summary.text} />
        {last && (
          <button
            type="button"
            disabled={session.status === "running"}
            onClick={() => setAsking(true)}
            className="self-start text-muted-foreground underline hover:text-foreground disabled:opacity-50"
          >
            {t("summary.remove")}
          </button>
        )}
      </div>
      <AlertDialog open={asking} onOpenChange={setAsking}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("summary.removeTitle")}</AlertDialogTitle>
            <AlertDialogDescription>{t("summary.removeText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
            <AlertDialogAction onClick={() => void removeSummary(session.id, summary.id)}>{t("summary.remove")}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </details>
  );
}
