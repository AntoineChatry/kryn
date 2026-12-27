import { MessageSquare, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import { openSession } from "@/features/sessions/ActiveSessions";
import { t } from "@/i18n";
import { notesMessage, sameLine, type DiffNote } from "@/lib/diff-notes";
import { sessionTitle } from "@/lib/format";
import type { DiffLine, GitPlace } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { useSessions } from "@/stores/sessions";

/** Comments survive a change of screen, by place. */
const kept = new Map<string, DiffNote[]>();
const keyOf = (p: GitPlace) => `${p.project} ${p.session}`;

export interface Notes {
  list: DiffNote[];
  /** The line being commented. */
  picked: { path: string; line: DiffLine } | null;
  pick(path: string, line: DiffLine): void;
  has(path: string, line: DiffLine): boolean;
  /** An empty text removes the comment. */
  write(path: string, line: DiffLine, text: string): void;
  close(): void;
  clear(): void;
}

export function useNotes(place: GitPlace): Notes {
  const [list, setList] = useState(() => kept.get(keyOf(place)) ?? []);
  const [picked, setPicked] = useState<Notes["picked"]>(null);
  useEffect(() => void kept.set(keyOf(place), list), [place, list]);
  return {
    list,
    picked,
    pick: (path, line) => setPicked({ path, line }),
    has: (path, line) => list.some((n) => sameLine(n, { path, line })),
    write: (path, line, text) => {
      setList((all) => [...all.filter((n) => !sameLine(n, { path, line })), ...(text.trim() ? [{ path, line, text }] : [])]);
      setPicked(null);
    },
    close: () => setPicked(null),
    clear: () => setList([]),
  };
}

/** The session the comments go to: that of the copy, or the one selected that works in the project folder. */
export function useTarget(place: GitPlace) {
  return useSessions((s) => {
    const id = place.session ?? s.selectedId;
    const session = s.sessions.find((x) => x.id === id && x.projectId === place.project);
    return session && (place.session !== null || !session.worktree) ? session : null;
  });
}

/** Writes the comment of the line picked. */
function Editor({ notes }: { notes: Notes }) {
  const picked = notes.picked;
  const [text, setText] = useState(() =>
    picked ? (notes.list.find((n) => sameLine(n, picked))?.text ?? "") : "",
  );
  if (!picked) return null;
  const { path, line } = picked;
  const save = () => notes.write(path, line, text);
  return (
    <div className="flex flex-col gap-1.5 rounded-md border border-primary/40 bg-primary/5 p-2 text-xs">
      <div className="flex items-center gap-2">
        <MessageSquare className="size-3.5 shrink-0 text-primary" />
        <span className="min-w-0 truncate font-mono" title={path}>
          {visibleText(path)}:{line.kind === "del" ? line.old : line.new}
        </span>
      </div>
      <code className="truncate rounded bg-background/60 px-1.5 py-0.5 font-mono text-[0.6875rem] whitespace-pre">
        {visibleText(line.text)}
      </code>
      <textarea
        autoFocus
        value={text}
        rows={2}
        placeholder={t("diffNotes.placeholder")}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            save();
          }
          if (e.key === "Escape") notes.close();
        }}
        className="block w-full resize-y rounded-md border border-input bg-input/20 px-2 py-1 outline-none select-text focus:border-ring"
      />
      <div className="flex justify-end gap-2">
        <Button type="button" size="xs" variant="ghost" onClick={notes.close}>
          {t("common.cancel")}
        </Button>
        <Button type="button" size="xs" onClick={save}>
          {t("common.save")}
        </Button>
      </div>
    </div>
  );
}

/** The comments written, and the button that gives them to the agent. */
export function NotesPanel({ place, notes }: { place: GitPlace; notes: Notes }) {
  const target = useTarget(place);
  const give = async () => {
    if (!target) return;
    useSessions.getState().giveBack(target.id, notesMessage(notes.list));
    notes.clear();
    await openSession(target);
  };
  return (
    <div className="flex shrink-0 flex-col gap-2 px-3 pb-3">
      <Editor key={notes.picked ? `${notes.picked.path} ${notes.picked.line.old} ${notes.picked.line.new}` : ""} notes={notes} />
      {notes.list.length === 0 ? (
        !notes.picked && <p className="text-[0.6875rem] text-muted-foreground">{t("diffNotes.hint")}</p>
      ) : (
        <div className="flex flex-col gap-1.5 rounded-md border border-border p-2 text-xs">
          <div className="flex items-center gap-2">
            <span className="font-medium">{t("diffNotes.title", { n: notes.list.length })}</span>
            <Button type="button" size="xs" variant="ghost" className="ml-auto" onClick={notes.clear}>
              {t("diffNotes.clear")}
            </Button>
          </div>
          <ul className="flex max-h-32 flex-col gap-1 overflow-auto">
            {notes.list.map((n) => (
              <li key={`${n.path} ${n.line.kind} ${n.line.old} ${n.line.new}`} className="flex items-start gap-2">
                <button
                  type="button"
                  onClick={() => notes.pick(n.path, n.line)}
                  className="min-w-0 flex-1 text-left hover:text-foreground"
                >
                  <span className="font-mono text-muted-foreground">
                    {visibleText(n.path)}:{n.line.kind === "del" ? n.line.old : n.line.new}
                  </span>{" "}
                  <span className="whitespace-pre-wrap select-text">{n.text}</span>
                </button>
                <button
                  type="button"
                  title={t("common.remove")}
                  aria-label={t("common.remove")}
                  onClick={() => notes.write(n.path, n.line, "")}
                  className="shrink-0 rounded p-0.5 text-muted-foreground hover:bg-accent hover:text-foreground"
                >
                  <X className="size-3" />
                </button>
              </li>
            ))}
          </ul>
          {target ? (
            <Button type="button" size="sm" className="self-end" onClick={() => void give()} title={t("diffNotes.giveHint")}>
              {t("diffNotes.give", { title: sessionTitle(target.title) })}
            </Button>
          ) : (
            <p className="text-[0.6875rem] text-warn">{t("diffNotes.noSession")}</p>
          )}
        </div>
      )}
    </div>
  );
}
