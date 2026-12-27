import { Archive, Search } from "lucide-react";
import { Dialog } from "radix-ui";
import { useEffect, useRef, useState } from "react";
import { create } from "zustand";
import { t } from "@/i18n";
import { relativeTime, sessionTitle } from "@/lib/format";
import { errorMessage, ipc, type FoundSession, type SearchPart, type SearchResults } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { openSession } from "./ActiveSessions";
import { useFound } from "./found";

const TYPING_MS = 200;

export const useSearch = create<{ open: boolean; setOpen(open: boolean): void }>((set) => ({ open: false, setOpen: (open) => set({ open }) }));

export function SearchDialog() {
  const { open, setOpen } = useSearch();
  /** Going to a result: the focus is not given back to what had it. */
  const left = useRef(false);
  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/30" />
        <Dialog.Content
          aria-describedby={undefined}
          onOpenAutoFocus={() => (left.current = false)}
          onCloseAutoFocus={(e) => left.current && e.preventDefault()}
          className="fixed top-[12vh] left-1/2 z-50 flex max-h-[70vh] w-[42.5rem] max-w-[90vw] -translate-x-1/2 flex-col rounded-xl bg-popover text-popover-foreground ring-1 ring-foreground/10 outline-none"
        >
          <Dialog.Title className="sr-only">{t("search.title")}</Dialog.Title>
          <Choice
            onDone={() => {
              left.current = true;
              setOpen(false);
            }}
          />
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const Parts = ({ parts }: { parts: SearchPart[] }) =>
  parts.map((p, i) => (p.found ? <mark key={i} className="rounded-xs bg-warn/30 text-foreground">{visibleText(p.text)}</mark> : <span key={i}>{visibleText(p.text)}</span>));

/** A line that can be chosen: the session, or one of its excerpts. */
type Line = { session: FoundSession; excerpt: number | null };

function Choice({ onDone }: { onDone(): void }) {
  const [text, setText] = useState("");
  const [results, setResults] = useState<SearchResults | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [chosen, setChosen] = useState(0);
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let left = false;
    const timer = window.setTimeout(() => {
      if (!text.trim()) return setResults(null);
      ipc.sessionsSearch(text).then(
        (r) => {
          if (left) return;
          setResults(r);
          setError(null);
          setChosen(0);
        },
        (e) => !left && setError(errorMessage(e)),
      );
    }, TYPING_MS);
    return () => {
      left = true;
      window.clearTimeout(timer);
    };
  }, [text]);

  const lines: Line[] = (results?.sessions ?? []).flatMap((session) => [{ session, excerpt: null }, ...session.excerpts.map((_, excerpt) => ({ session, excerpt }))]);
  useEffect(() => {
    list.current?.querySelector("[aria-selected=true]")?.scrollIntoView({ block: "nearest" });
  }, [chosen, results]);

  const go = ({ session, excerpt }: Line) => {
    const { sessionId, projectId, excerpts } = session;
    // From its title too, the last message found is what was looked for.
    const at = excerpts[excerpt ?? 0];
    useFound.setState({ place: at ? { sessionId, messageId: at.messageId, terms: results!.terms } : null });
    onDone();
    void openSession({ id: sessionId, projectId });
  };
  const line = (l: Line, className: string, children: React.ReactNode) => {
    const n = lines.findIndex((x) => x.session === l.session && x.excerpt === l.excerpt);
    return (
      <div
        key={l.excerpt ?? "title"}
        id={`search-${n}`}
        role="option"
        aria-selected={n === chosen}
        onMouseMove={() => n !== chosen && setChosen(n)}
        onClick={() => go(l)}
        className={cn("cursor-default rounded-md px-2 py-1", n === chosen && "bg-accent", className)}
      >
        {children}
      </div>
    );
  };

  return (
    <>
      <div className="flex shrink-0 items-center gap-2 border-b border-border px-3">
        <Search className="size-4 shrink-0 text-muted-foreground" />
        <input
          autoFocus
          value={text}
          maxLength={200}
          spellCheck={false}
          role="combobox"
          aria-expanded={lines.length > 0}
          aria-controls="search-results"
          aria-activedescendant={lines.length > 0 ? `search-${chosen}` : undefined}
          aria-label={t("search.title")}
          placeholder={t("search.placeholder")}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if ((e.key === "ArrowDown" || e.key === "ArrowUp") && lines.length > 0) {
              e.preventDefault();
              setChosen((chosen + (e.key === "ArrowDown" ? 1 : lines.length - 1)) % lines.length);
            } else if (e.key === "Enter" && lines[chosen]) {
              e.preventDefault();
              go(lines[chosen]);
            }
          }}
          className="h-11 min-w-0 flex-1 bg-transparent text-sm outline-none select-text placeholder:text-muted-foreground"
        />
      </div>
      <div ref={list} id="search-results" role="listbox" aria-label={t("search.title")} className="min-h-0 overflow-y-auto p-2 empty:hidden">
        {results?.sessions.map((s) => (
          <div key={s.sessionId} className="mb-1.5 last:mb-0">
            {line(
              { session: s, excerpt: null },
              "flex items-center gap-2",
              <>
                <span className="min-w-0 truncate font-medium">{s.title.length === 1 && !s.title[0].found ? sessionTitle(s.title[0].text) : <Parts parts={s.title} />}</span>
                {s.archived && <Archive className="size-3 shrink-0 text-muted-foreground" aria-label={t("search.archived")} />}
                <span className="ml-auto max-w-[40%] shrink-0 truncate text-[0.6875rem] text-muted-foreground">
                  {s.project ?? t("projects.without")} · {relativeTime(s.updatedAt)}
                </span>
              </>,
            )}
            {s.excerpts.map((e, i) =>
              line(
                { session: s, excerpt: i },
                "ml-3 text-xs text-muted-foreground",
                <span className="line-clamp-2 break-words">
                  <span className="font-medium">{t(e.asked ? "search.asked" : e.role === "user" ? "chat.you" : "search.answer")}</span> · <Parts parts={e.parts} />
                </span>,
              ),
            )}
          </div>
        ))}
      </div>
      {(error || !results || results.more || results.sessions.length === 0) && (
        <p className={cn("shrink-0 px-4 py-2.5 text-xs text-muted-foreground", error && "text-destructive")}>
          {error ?? (!results ? t("search.hint") : results.terms.length === 0 ? t("search.short") : results.more ? t("search.more") : t("search.none"))}
        </p>
      )}
    </>
  );
}
