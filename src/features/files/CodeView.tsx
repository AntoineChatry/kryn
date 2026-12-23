import { memo, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { highlightParts } from "@/lib/highlight";

/** Lines drawn together: the parts out of sight cost nothing, and each gets its colours in turn. */
const LINES = 200;
const LINE_HEIGHT = 18;

/** The lines of a text, numbered, with the colours of its language once they are ready. `top`: the first one in sight, from 0. */
export function CodeView({ text, language, top }: { text: string; language: string; top: RefObject<number> }) {
  const scroller = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => void (scroller.current!.scrollTop = top.current * LINE_HEIGHT), [top]);
  const parts = useMemo(() => {
    const lines = text.split("\n");
    return Array.from({ length: Math.ceil(lines.length / LINES) }, (_, i) => lines.slice(i * LINES, (i + 1) * LINES).join("\n"));
  }, [text]);
  const [coloured, setColoured] = useState<{ of: string[]; html: string[] }>({ of: parts, html: [] });
  useEffect(() => {
    let stale = false;
    void (async () => {
      const html: string[] = [];
      for await (const part of highlightParts(parts, language)) {
        if (stale) return;
        html.push(part);
        setColoured({ of: parts, html: [...html] });
      }
    })().catch(() => {});
    return () => void (stale = true);
  }, [parts, language]);
  // The colours of the text before are not those of this one.
  const html = coloured.of === parts ? coloured.html : [];
  return (
    <div
      ref={scroller}
      onScroll={(e) => (top.current = Math.floor(e.currentTarget.scrollTop / LINE_HEIGHT))}
      className="min-h-0 flex-1 overflow-auto bg-(--code) py-1 font-mono text-xs"
      style={{ lineHeight: `${LINE_HEIGHT}px` }}
    >
      {parts.map((part, i) => (
        <Part key={i} text={part} html={html[i]} first={i * LINES + 1} />
      ))}
    </div>
  );
}

const Part = memo(function Part({ text, html, first }: { text: string; html: string | undefined; first: number }) {
  const count = text.split("\n").length;
  return (
    <div className="flex w-max min-w-full" style={{ contentVisibility: "auto", containIntrinsicHeight: `auto ${count * LINE_HEIGHT}px` }}>
      <pre className="sticky left-0 min-w-12 shrink-0 bg-(--code) pr-3 pl-2 text-right text-muted-foreground select-none" aria-hidden>
        {Array.from({ length: count }, (_, i) => first + i).join("\n")}
      </pre>
      {html === undefined ? <pre className="pr-3 select-text">{text}</pre> : <pre className="shiki pr-3 select-text" dangerouslySetInnerHTML={{ __html: html }} />}
    </div>
  );
});
