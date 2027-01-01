import { CornerDownLeft, Eraser, MessageCircleQuestion, Send, Square, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef } from "react";
import { Markdown } from "@/components/Markdown";
import { Button } from "@/components/ui/button";
import { formatNumber, t } from "@/i18n";
import type { Session } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { useSessions } from "@/stores/sessions";
import { retryLabel } from "./waits";
import { isAnswering, useSide, type SideQuestion } from "@/stores/side";

export function SideButton({ session }: { session: Session }) {
  const open = useSide((s) => s.bySession[session.id]?.open ?? false);
  const answering = useSide((s) => isAnswering(s.bySession[session.id] ?? { questions: [] }));
  const setOpen = useSide((s) => s.setOpen);
  return (
    <Button
      type="button"
      size="sm"
      variant="ghost"
      aria-pressed={open}
      className={cn(open && "text-primary")}
      onClick={() => setOpen(session.id, !open)}
      title={t(answering ? "side.answering" : "side.hint")}
    >
      <MessageCircleQuestion /> {t("side.button")}
      {answering && <span className="size-2 animate-pulse rounded-full bg-primary" role="img" aria-label={t("side.answering")} />}
    </Button>
  );
}

function Usage({ q }: { q: SideQuestion }) {
  const a = q.answer;
  if (!a || a.promptTokens === null) return null;
  const read = formatNumber(a.promptTokens);
  return (
    <div className="text-[0.6875rem] text-muted-foreground" title={t("side.usageHint")}>
      {a.cachedTokens === null ? t("side.read", { read }) : t("side.readCached", { read, cached: formatNumber(a.cachedTokens) })}
      {a.completionTokens !== null && ` · ${t("side.written", { written: formatNumber(a.completionTokens) })}`}
    </div>
  );
}

function Question({ q, onUse }: { q: SideQuestion; onUse(text: string): void }) {
  const live = q.state !== "ended";
  const a = q.answer;
  return (
    <div className="flex flex-col gap-1.5">
      <div className="rounded-lg bg-accent/40 px-2.5 py-1.5 whitespace-pre-wrap select-text">{q.question}</div>
      <div className="flex flex-col gap-1 px-1">
        {q.text.trim() ? (
          <Markdown text={q.text} live={live} />
        ) : (
          live && (
            <div className="text-xs text-muted-foreground">
              {q.retryAt ? retryLabel(q.retryAt) : t(q.state === "queued" ? "side.queued" : q.state === "thinking" ? "side.thinking" : "chat.waiting")}
            </div>
          )
        )}
        {a?.wantedTools && <div className="text-xs text-warn">{t("side.wantedTools")}</div>}
        {a?.stopped && <div className="text-xs text-paused">{t("side.stopped")}</div>}
        {a?.cut && <div className="text-xs text-warn">{t("chat.cut")}</div>}
        {a?.repeated && <div className="text-xs text-warn">{t("chat.repeated")}</div>}
        {a && !a.stopped && !a.wantedTools && !a.text.trim() && <div className="text-xs text-muted-foreground">{t("chat.emptyAnswer")}</div>}
        {q.error && (
          <div className="rounded-md border border-destructive/40 bg-destructive/10 px-2 py-1.5 text-xs text-destructive select-text">{q.error}</div>
        )}
        <Usage q={q} />
        {!live && q.text.trim() && (
          <Button type="button" size="sm" variant="ghost" className="self-start" onClick={() => onUse(q.text.trim())} title={t("side.useHint")}>
            <CornerDownLeft /> {t("side.use")}
          </Button>
        )}
      </div>
    </div>
  );
}

/** Beside the messages of a session, or under them when there is no room. */
export function SideChat({ session }: { session: Session }) {
  const side = useSide((s) => s.bySession[session.id]);
  const { setOpen, setDraft, ask, stop, clear } = useSide();
  const giveBack = useSessions((s) => s.giveBack);
  const box = useRef<HTMLTextAreaElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const open = side?.open ?? false;
  const questions = side?.questions;
  // When the user opens it, not when the session is shown again: what they type is for the agent.
  const wasOpen = useRef(open);
  useEffect(() => {
    if (open && !wasOpen.current) box.current?.focus();
    wasOpen.current = open;
  }, [open]);
  useLayoutEffect(() => {
    if (list.current && stick.current) list.current.scrollTop = list.current.scrollHeight;
  }, [questions, open]);
  if (!side || !open) return null;
  const answering = isAnswering(side);
  const close = (from: HTMLElement) => {
    from.closest("[data-conversation]")?.querySelector<HTMLElement>("[data-composer]")?.focus();
    setOpen(session.id, false);
  };

  return (
    <aside
      aria-label={t("side.title")}
      onKeyDown={(e) => e.key === "Escape" && !e.nativeEvent.isComposing && close(e.currentTarget)}
      className="flex h-3/5 min-h-0 shrink-0 flex-col border-t border-border bg-background @3xl:h-auto @3xl:w-96 @3xl:border-t-0 @3xl:border-l"
    >
      <div className="flex items-center gap-2 border-b border-border px-3 py-1.5">
        <MessageCircleQuestion className="size-4 text-muted-foreground" />
        <span className="flex-1 truncate text-xs font-medium">{t("side.title")}</span>
        {side.questions.length > 0 && (
          <Button type="button" size="icon-sm" variant="ghost" disabled={answering} onClick={() => clear(session.id)} title={t("side.clear")}>
            <Eraser />
          </Button>
        )}
        <Button type="button" size="icon-sm" variant="ghost" onClick={(e) => close(e.currentTarget)} title={t("common.close")}>
          <X />
        </Button>
      </div>
      <div
        ref={list}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
        }}
        className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3 wrap-break-word"
      >
        {side.questions.length === 0 && <p className="text-xs text-muted-foreground">{t("side.empty")}</p>}
        {side.questions.map((q) => (
          <Question key={q.id} q={q} onUse={(text) => giveBack(session.id, text)} />
        ))}
      </div>
      <div className="m-2 flex items-end gap-1 rounded-lg border border-input bg-input/20 p-1 focus-within:border-ring">
        <textarea
          ref={box}
          rows={2}
          value={side.draft}
          placeholder={t("side.placeholder")}
          aria-label={t("side.placeholder")}
          onChange={(e) => setDraft(session.id, e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void ask(session.id);
            }
          }}
          className="block max-h-40 min-h-9 flex-1 resize-none bg-transparent px-2 py-1 outline-none select-text placeholder:text-muted-foreground"
        />
        {answering ? (
          <Button type="button" size="icon-sm" variant="destructive" onClick={() => void stop(session.id)} title={t("chat.stop")}>
            <Square />
          </Button>
        ) : (
          <Button type="button" size="icon-sm" disabled={!side.draft.trim()} onClick={() => void ask(session.id)} title={t("side.ask")}>
            <Send />
          </Button>
        )}
      </div>
    </aside>
  );
}
