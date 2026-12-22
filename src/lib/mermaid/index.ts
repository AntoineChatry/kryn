import { parseClasses } from "./classes";
import { parseEntities } from "./er";
import { parseFlow } from "./flow";
import { type GanttLayout, layoutGantt, parseGantt } from "./gantt";
import { NotDrawn, sourceLines } from "./graph";
import { type Layout, layoutGraph, type Measure } from "./layout";
import { layoutMindmap, parseMindmap } from "./mindmap";
import { layoutPie, parsePie, type PieLayout } from "./pie";
import { layoutSequence, parseSequence, type SequenceLayout } from "./sequence";
import { parseStates } from "./state";
import { layoutTimeline, parseTimeline } from "./timeline";

export type Drawing =
  | { kind: "graph"; layout: Layout }
  | { kind: "sequence"; layout: SequenceLayout }
  | { kind: "pie"; layout: PieLayout }
  | { kind: "gantt"; layout: GanttLayout };

const MAX_CODE = 30_000;
/** No real line is that long, and the time that some of the patterns take grows faster than the line. */
const MAX_LINE = 1000;

/**
 * Drawing of a Mermaid diagram, or null if it is not one that Kryn draws: another type, a form that
 * is not read (one line is enough), or too large. What is read but not followed: docs/ARCHITECTURE.md.
 */
export function draw(code: string, measure: Measure): Drawing | null {
  if (code.length > MAX_CODE || code.split("\n").some((l) => l.length > MAX_LINE)) return null;
  const first = sourceLines(code).find((l) => l.trim())?.trim() ?? "";
  try {
    if (/^(?:flowchart|graph)\b/.test(first)) return { kind: "graph", layout: layoutGraph(parseFlow(code), measure) };
    if (/^classDiagram\b/.test(first)) return { kind: "graph", layout: layoutGraph(parseClasses(code), measure) };
    if (/^stateDiagram\b/.test(first)) return { kind: "graph", layout: layoutGraph(parseStates(code), measure) };
    if (/^erDiagram\b/.test(first)) return { kind: "graph", layout: layoutGraph(parseEntities(code), measure) };
    if (/^pie\b/.test(first)) return { kind: "pie", layout: layoutPie(parsePie(code), measure) };
    if (first === "mindmap") return { kind: "graph", layout: layoutMindmap(parseMindmap(code), measure) };
    if (first === "timeline") return { kind: "graph", layout: layoutTimeline(parseTimeline(code), measure) };
    if (first === "gantt") return { kind: "gantt", layout: layoutGantt(parseGantt(code), measure) };
    if (first.startsWith("sequenceDiagram")) return { kind: "sequence", layout: layoutSequence(parseSequence(code), measure) };
  } catch (e) {
    if (!(e instanceof NotDrawn)) console.error("diagram", e);
  }
  return null;
}
