import { MessageSquare } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { t } from "@/i18n";
import { errorMessage, ipc, type DiffLine, type FileDiff } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";
import { cn } from "@/lib/utils";
import { useUi } from "@/stores/ui";

/** Height of a line in pixels, to draw only the visible ones: a diff can have 250,000 lines. */
const LINE_HEIGHT = { compact: 16, comfortable: 22 };
const VISIBLE = 150;
const ending = (e: DiffLine["ending"]) => (e === "none" ? t("diff.noFinalNewline") : e.toUpperCase());

const LINE: Record<DiffLine["kind"], { sign: string; className: string }> = {
  add: { sign: "+", className: "bg-ok/12 text-ok" },
  del: { sign: "-", className: "bg-destructive/12 text-destructive" },
  context: { sign: " ", className: "text-foreground/80" },
  gap: { sign: "", className: "bg-accent/40 text-muted-foreground" },
};

/** The file change proposed by a tool call, loaded from the core. */
export function DiffView({ callId, onLoaded }: { callId: number; onLoaded?: () => void }) {
  const [diff, setDiff] = useState<FileDiff | null>(null);
  const [error, setError] = useState<string | null>(null);
  const loaded = useRef(onLoaded);
  loaded.current = onLoaded;

  useEffect(() => {
    let stale = false;
    ipc.toolCallsDiff(callId).then(
      (d) => !stale && setDiff(d),
      (e) => !stale && setError(errorMessage(e)),
    );
    return () => {
      stale = true;
    };
  }, [callId]);

  useEffect(() => {
    if (diff) loaded.current?.();
  }, [diff]);

  if (error) return <p className="text-muted-foreground">{error}</p>;
  if (!diff) return <p className="text-muted-foreground">{t("diff.loading")}</p>;
  return <FileDiffView diff={diff} className="max-h-96" />;
}

/** Lines `start..end` that can be left out, with a box on their first line. */
export interface DiffBlock {
  start: number;
  end: number;
  chosen: boolean;
  onToggle(): void;
}

/** Lines that can be commented: a click on the number of one picks it. */
export interface DiffComments {
  has(line: DiffLine): boolean;
  onPick(line: DiffLine): void;
}

/** `className`: height of the lines. */
export function FileDiffView({ diff, className, blocks, comments }: {
  diff: FileDiff;
  className?: string;
  blocks?: DiffBlock[];
  comments?: DiffComments;
}) {
  const [first, setFirst] = useState(0);
  const height = LINE_HEIGHT[useUi((s) => s.density)];
  // Block of each line.
  const owner = useMemo(() => {
    const o = new Int32Array(diff.lines.length).fill(-1);
    blocks?.forEach((b, i) => o.fill(i, b.start, b.end));
    return o;
  }, [diff.lines.length, blocks]);
  return (
    <div className="flex min-h-0 flex-col overflow-hidden rounded-md border border-border bg-background/60">
      <div className="flex items-center gap-2 border-b border-border px-2 py-1 text-[0.6875rem]">
        <span className="min-w-0 truncate font-mono select-text" title={diff.path}>
          {visibleText(diff.path)}
        </span>
        {diff.created && <span className="shrink-0 text-muted-foreground">{t("diff.newFile")}</span>}
        <span className="ml-auto shrink-0 font-mono">
          <span className="text-ok">+{diff.added}</span> <span className="text-destructive">-{diff.removed}</span>
        </span>
      </div>
      {diff.endingsMatter && (
        <p className="border-b border-border px-2 py-1 text-[0.6875rem] text-warn">
          {t("diff.endings")}
        </p>
      )}
      {diff.lines.length === 0 ? (
        <p className="px-2 py-1 text-[0.6875rem] text-muted-foreground">{t(diff.binary ? "git.binary" : "diff.empty")}</p>
      ) : (
        <div
          className={cn("overflow-auto font-mono text-[0.6875rem]", className)}
          onScroll={(e) => setFirst(Math.max(0, Math.floor(e.currentTarget.scrollTop / height) - 20))}
        >
          <div
            className="w-max min-w-full"
            style={{
              paddingTop: first * height,
              paddingBottom: Math.max(0, diff.lines.length - first - VISIBLE) * height,
            }}
          >
            {diff.lines.slice(first, first + VISIBLE).map((l, i) => {
              const block = blocks?.[owner[first + i]];
              return (
                <div
                  key={first + i}
                  style={{ height, lineHeight: `${height}px` }}
                  className={cn("flex", LINE[l.kind].className, block && !block.chosen && "opacity-40")}
                >
                  {blocks && (
                    <span className="flex w-6 shrink-0 items-center justify-center">
                      {block && block.start === first + i && (
                        <input
                          type="checkbox"
                          className="accent-primary"
                          checked={block.chosen}
                          onChange={block.onToggle}
                          title={t("git.blockHint")}
                          aria-label={t("git.blockHint")}
                        />
                      )}
                    </span>
                  )}
                  {comments && (
                    <span className="flex w-5 shrink-0 items-center justify-center text-primary">
                      {comments.has(l) && <MessageSquare className="size-3" aria-label={t("diffNotes.comment")} />}
                    </span>
                  )}
                  {comments && l.kind !== "gap" ? (
                    <button
                      type="button"
                      onClick={() => comments.onPick(l)}
                      title={t("diffNotes.comment")}
                      className="flex w-28 shrink-0 text-muted-foreground/70 select-none hover:bg-primary/15 hover:text-foreground"
                    >
                      <span className="w-14 pr-2 text-right">{l.old}</span>
                      <span className="w-14 pr-2 text-right">{l.new}</span>
                    </button>
                  ) : (
                    <>
                      <span className="w-14 shrink-0 pr-2 text-right text-muted-foreground/70 select-none">{l.old}</span>
                      <span className="w-14 shrink-0 pr-2 text-right text-muted-foreground/70 select-none">{l.new}</span>
                    </>
                  )}
                  <span className="w-4 shrink-0 select-none">{LINE[l.kind].sign}</span>
                  <span className="pr-3 whitespace-pre select-text">
                    {l.kind === "gap" ? t("diff.unchanged", { count: Number(l.text) }) : visibleText(l.text)}
                    {(l.ending === "none" || (diff.endingsMatter && (l.kind === "add" || l.kind === "del"))) && (
                      <span className="text-muted-foreground select-none"> ({ending(l.ending)})</span>
                    )}
                  </span>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
