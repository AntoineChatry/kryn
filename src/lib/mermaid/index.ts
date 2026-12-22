import { parseClasses } from "./classes";
import { parseFlow } from "./flow";
import { NotDrawn, sourceLines } from "./graph";
import { type Layout, layoutGraph, type Measure } from "./layout";
import { layoutSequence, parseSequence, type SequenceLayout } from "./sequence";

export type Drawing = { kind: "graph"; layout: Layout } | { kind: "sequence"; layout: SequenceLayout };

const MAX_CODE = 30_000;

/**
 * Drawing of a Mermaid diagram, or null if it is not one that Kryn draws: another type, a form that
 * is not read (one line is enough), or too large. What is read but not followed: docs/ARCHITECTURE.md.
 */
export function draw(code: string, measure: Measure): Drawing | null {
  if (code.length > MAX_CODE) return null;
  const first = sourceLines(code).find((l) => l.trim())?.trim() ?? "";
  try {
    if (/^(?:flowchart|graph)\b/.test(first)) return { kind: "graph", layout: layoutGraph(parseFlow(code), measure) };
    if (/^classDiagram\b/.test(first)) return { kind: "graph", layout: layoutGraph(parseClasses(code), measure) };
    if (first.startsWith("sequenceDiagram")) return { kind: "sequence", layout: layoutSequence(parseSequence(code), measure) };
  } catch (e) {
    if (!(e instanceof NotDrawn)) console.error("diagram", e);
  }
  return null;
}
