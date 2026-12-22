import type { ReactNode } from "react";
import type { Drawing } from "@/lib/mermaid";
import type { Style, Tip } from "@/lib/mermaid/graph";
import { type End, LINE, type Layout, type Measure, type PlacedEdge, type PlacedNode, type PlacedText } from "@/lib/mermaid/layout";
import type { GanttLayout } from "@/lib/mermaid/gantt";
import { HUES } from "@/lib/mermaid/mindmap";
import type { PieLayout } from "@/lib/mermaid/pie";
import type { SequenceLayout } from "@/lib/mermaid/sequence";

// Diagrams of src/lib/mermaid as SVG elements made by React: the text of the model is only ever text.

const FONT = '"Inter Variable", system-ui, sans-serif';
const SIZE = 13;

let context: CanvasRenderingContext2D | null = null;
export const measureText: Measure = (text, bold) => {
  context ??= document.createElement("canvas").getContext("2d");
  if (!context) return text.length * 7.5;
  context.font = `${bold ? 600 : 400} ${SIZE}px ${FONT}`;
  return context.measureText(text).width;
};

const BACK = "var(--code)";
const LINK = "var(--muted-foreground)";
const TEXT = "var(--foreground)";
const FILL = "color-mix(in srgb, var(--primary) 14%, var(--code))";
const STROKE = "color-mix(in srgb, var(--primary) 65%, var(--code))";
const NOTE_FILL = "color-mix(in srgb, var(--warn) 14%, var(--code))";
const NOTE_STROKE = "color-mix(in srgb, var(--warn) 55%, var(--code))";
const FRAME = "color-mix(in srgb, var(--muted-foreground) 45%, var(--code))";

interface TextProps {
  x: number;
  y: number;
  lines: string[];
  fill?: string;
  bold?: boolean;
  anchor?: "start" | "middle" | "end";
}

/** Lines of text, centered on `y`. */
function Lines({ x, y, lines, fill = TEXT, bold, anchor = "middle" }: TextProps) {
  return (
    <text x={x} textAnchor={anchor} fill={fill} fontWeight={bold ? 600 : 400}>
      {lines.map((l, i) => (
        <tspan key={i} x={x} y={y + (i - (lines.length - 1) / 2) * LINE + SIZE * 0.35}>
          {l}
        </tspan>
      ))}
    </text>
  );
}

function OnLink({ text }: { text: PlacedText }) {
  const h = text.lines.length * LINE;
  return (
    <>
      <rect x={text.x - text.w / 2 - 4} y={text.y - h / 2} width={text.w + 8} height={h} rx={3} fill={BACK} />
      <Lines {...text} />
    </>
  );
}

/** The end of a link, drawn with its point on the box and the link coming from the left. */
function TipMark({ tip, at, color = LINK }: { tip: Tip; at: End; color?: string }) {
  const marks: Record<Tip, ReactNode> = {
    none: null,
    arrow: <path d="M0 0L-9 -4.5L-9 4.5Z" fill={color} />,
    open: <path d="M-9 -5L0 0L-9 5M-7 0H0" fill="none" />,
    cross: <path d="M-10 -4L-2 4M-10 4L-2 -4M-7 0H0" />,
    circle: <circle cx={-5} r={4.5} fill={color} />,
    ring: <circle cx={-6} r={5.5} fill={BACK} />,
    triangle: <path d="M0 0L-13 -7L-13 7Z" fill={BACK} />,
    diamond: <path d="M0 0L-8 -5L-16 0L-8 5Z" fill={LINK} />,
    // How many: a bar for one, a ring for zero, a crow's foot for many. The one next to the box is the most.
    one: <path d="M-7 -6V6M-12 -6V6" />,
    zeroOne: <><path d="M-6 -6V6" /><circle cx={-14} r={4.5} fill={BACK} /></>,
    oneMany: <path d="M0 -7L-11 0L0 7M-15 -6V6" fill="none" />,
    zeroMany: <><path d="M0 -7L-11 0L0 7" fill="none" /><circle cx={-15.5} r={4.5} fill={BACK} /></>,
    diamondHollow: <path d="M0 0L-8 -5L-16 0L-8 5Z" fill={BACK} />,
  };
  if (tip === "none") return null;
  return (
    <g transform={`translate(${at.x} ${at.y}) rotate(${at.angle})`} stroke={color} strokeWidth={1.4}>
      {marks[tip]}
    </g>
  );
}

function Shape({ placed: { node, w, h }, style }: { placed: PlacedNode; style: Style }) {
  const [a, b] = [w / 2, h / 2];
  const look = { fill: style.fill ?? FILL, stroke: style.stroke ?? STROKE, strokeWidth: 1.3 };
  const slant = h / 2;
  const poly = (...points: [number, number][]) => <polygon points={points.map((p) => p.join(",")).join(" ")} strokeLinejoin="round" {...look} />;
  switch (node.shape) {
    case "round":
      return <rect x={-a} y={-b} width={w} height={h} rx={9} {...look} />;
    case "stadium":
      return <rect x={-a} y={-b} width={w} height={h} rx={b} {...look} />;
    case "startcircle":
      return <circle r={a} fill={LINK} />;
    case "endcircle":
      return (
        <>
          <circle r={a - 1} fill={BACK} stroke={LINK} strokeWidth={1.4} />
          <circle r={a - 5} fill={LINK} />
        </>
      );
    case "bar":
      return <rect x={-a} y={-b} width={w} height={h} rx={2} fill={LINK} />;
    case "circle":
      return <circle r={a} {...look} />;
    case "doublecircle":
      return (
        <>
          <circle r={a} {...look} />
          <circle r={a - 4} {...look} />
        </>
      );
    case "diamond":
      return poly([0, -b], [a, 0], [0, b], [-a, 0]);
    case "hexagon":
      return poly([-a, 0], [slant - a, -b], [a - slant, -b], [a, 0], [a - slant, b], [slant - a, b]);
    case "leanRight":
      return poly([slant - a, -b], [a, -b], [a - slant, b], [-a, b]);
    case "leanLeft":
      return poly([-a, -b], [a - slant, -b], [a, b], [slant - a, b]);
    case "trapezoid":
      return poly([slant - a, -b], [a - slant, -b], [a, b], [-a, b]);
    case "trapezoidAlt":
      return poly([-a, -b], [a, -b], [a - slant, b], [slant - a, b]);
    case "flag":
      return poly([-a, -b], [a, -b], [a, b], [-a, b], [10 - a, 0]);
    case "subroutine":
      return (
        <>
          <rect x={-a} y={-b} width={w} height={h} {...look} />
          <path d={`M${8 - a} ${-b}V${b}M${a - 8} ${-b}V${b}`} {...look} />
        </>
      );
    case "cylinder":
      return (
        <>
          <path d={`M${-a} ${7 - b}A${a} 7 0 0 1 ${a} ${7 - b}V${b - 7}A${a} 7 0 0 1 ${-a} ${b - 7}Z`} {...look} />
          <path d={`M${-a} ${7 - b}A${a} 7 0 0 0 ${a} ${7 - b}`} {...look} fill="none" />
        </>
      );
    case "note":
      return <rect x={-a} y={-b} width={w} height={h} fill={NOTE_FILL} stroke={NOTE_STROKE} />;
    default:
      return <rect x={-a} y={-b} width={w} height={h} rx={3} {...look} />;
  }
}

function ClassText({ placed: { node, lines, w, h } }: { placed: PlacedNode }) {
  const { stroke = STROKE, color } = node.style ?? {};
  let y = -h / 2 + 5;
  const block = (n: number) => {
    const middle = y + (n * LINE) / 2;
    y += n * LINE;
    return middle;
  };
  return (
    <>
      {node.stereotype && <Lines x={0} y={block(1)} lines={[`«${node.stereotype}»`]} fill={color ?? LINK} />}
      <Lines x={0} y={block(lines.length)} lines={lines} fill={color} bold />
      {node.sections!.map((rows, i) => {
        const line = (y += i === 0 ? 5 : 4);
        y += 4;
        const middle = block(Math.max(1, rows.length));
        return (
          <g key={i}>
            <path d={`M${-w / 2} ${line}H${w / 2}`} stroke={stroke} />
            {rows.length > 0 && <Lines x={10 - w / 2} y={middle} lines={rows} fill={color} anchor="start" />}
          </g>
        );
      })}
    </>
  );
}

function EntityText({ placed: { node, lines, table, w, h } }: { placed: PlacedNode }) {
  const wide = table!.columns.reduce((a, b) => a + b, 0) || 1;
  let x = -w / 2;
  const columns = table!.columns.map((c) => (x += (c * w) / wide) - (c * w) / wide);
  const head = lines.length * LINE + 12;
  let y = head - h / 2;
  const down = `V${y + table!.rows.reduce((sum, r) => sum + r.h, 0)}`;
  return (
    <>
      <Lines x={0} y={table!.rows.length ? (head - h) / 2 : 0} lines={lines} bold fill={node.style?.color} />
      {table!.rows.map((row, i) => {
        const at = y;
        y += row.h;
        return (
          <g key={i}>
            <rect x={-w / 2} y={at} width={w} height={row.h} fill={BACK} fillOpacity={i % 2 ? 0.45 : 0.75} />
            <path d={`M${-w / 2} ${at}h${w}`} stroke={STROKE} />
            {row.cells.map((cell, c) => (
              <Lines key={c} x={columns[c]! + 8} y={at + row.h / 2} lines={cell} fill={c === 1 ? TEXT : LINK} bold={c === 2} anchor="start" />
            ))}
          </g>
        );
      })}
      {columns.map((at, c) => c > 0 && table!.columns[c]! > 0 && <path key={c} d={`M${at} ${head - h / 2}${down}`} stroke={STROKE} strokeOpacity={0.5} />)}
    </>
  );
}

function Node({ placed }: { placed: PlacedNode }) {
  const { node, lines, x, y } = placed;
  const style = node.style ?? {};
  return (
    <g transform={`translate(${x} ${y})`}>
      <Shape placed={placed} style={style} />
      {node.shape === "class" ? (
        <ClassText placed={placed} />
      ) : node.shape === "entity" ? (
        <EntityText placed={placed} />
      ) : (
        <Lines x={node.shape === "flag" ? 5 : 0} y={node.shape === "cylinder" ? 5 : 0} lines={lines} fill={style.color} />
      )}
    </g>
  );
}

function Link({ placed: { edge, path, start, end } }: { placed: PlacedEdge }) {
  if (edge.line === "hidden") return null;
  const dash = edge.line === "dotted" ? "4 4" : undefined;
  return (
    <>
      <path d={path} fill="none" stroke={edge.color ?? LINK} strokeWidth={edge.line === "thick" ? 3 : 1.4} strokeDasharray={dash} />
      <TipMark tip={edge.start} at={start} color={edge.color} />
      <TipMark tip={edge.end} at={end} color={edge.color} />
    </>
  );
}

function GraphDrawing({ layout }: { layout: Layout }) {
  return (
    <>
      {layout.title && <Lines {...layout.title} bold />}
      {layout.groups.map(({ group, x, y, w, h }) => (
        <g key={group.id}>
          <rect x={x} y={y} width={w} height={h} rx={6} fill="var(--muted-foreground)" fillOpacity={0.07} stroke={FRAME} strokeDasharray={group.dashed ? "4 4" : undefined} />
          {group.title && <Lines x={x + w / 2} y={y + 15} lines={[group.title]} fill={LINK} bold />}
        </g>
      ))}
      {layout.edges.map((e, i) => <Link key={i} placed={e} />)}
      {layout.nodes.map((n) => <Node key={n.node.id} placed={n} />)}
      {layout.edges.map((e, i) => (
        <g key={i}>
          {e.label && <OnLink text={e.label} />}
          {e.startLabel && <Lines {...e.startLabel} fill={LINK} />}
          {e.endLabel && <Lines {...e.endLabel} fill={LINK} />}
        </g>
      ))}
    </>
  );
}

function SequenceDrawing({ layout }: { layout: SequenceLayout }) {
  return (
    <>
      {layout.title && <Lines {...layout.title} bold />}
      {layout.heads.map((p) => (
        <path key={p.participant.id} d={`M${p.x + p.w / 2} ${p.y + p.h}V${layout.height - 8}`} stroke={FRAME} strokeDasharray="3 4" />
      ))}
      {layout.frames.map((fr, i) => (
        <g key={i}>
          <rect x={fr.x} y={fr.y} width={fr.w} height={fr.h} rx={4} fill="var(--muted-foreground)" fillOpacity={0.06} stroke={FRAME} />
          {fr.word && (
            <>
              <rect x={fr.x} y={fr.y} width={measureText(fr.word, true) + 14} height={LINE + 2} rx={4} fill={FRAME} fillOpacity={0.5} />
              <Lines x={fr.x + 7} y={fr.y + 10} lines={[fr.word]} bold anchor="start" />
              <Lines x={fr.x + measureText(fr.word, true) + 22} y={fr.y + 10} lines={[fr.text]} fill={LINK} anchor="start" />
            </>
          )}
          {fr.parts.map((p, k) => (
            <g key={k}>
              <path d={`M${fr.x} ${p.y}H${fr.x + fr.w}`} stroke={FRAME} strokeDasharray="4 4" />
              <Lines x={fr.x + 10} y={p.y + 12} lines={[p.text]} fill={LINK} anchor="start" />
            </g>
          ))}
        </g>
      ))}
      {layout.bars.map((b, i) => <rect key={i} x={b.x} y={b.y} width={b.w} height={b.h} fill={FILL} stroke={STROKE} />)}
      {layout.heads.map(({ participant, lines, x, y, w, h }) => (
        <g key={participant.id}>
          {participant.actor ? (
            <g transform={`translate(${x + w / 2} ${y})`} fill="none" stroke={STROKE} strokeWidth={1.5}>
              <circle cy={7} r={6} fill={FILL} />
              <path d="M0 13V25M-10 17H10M-8 35L0 25L8 35" />
            </g>
          ) : (
            <rect x={x} y={y} width={w} height={h} rx={4} fill={FILL} stroke={STROKE} strokeWidth={1.3} />
          )}
          <Lines x={x + w / 2} y={participant.actor ? y + 38 + (lines.length * LINE) / 2 : y + h / 2} lines={lines} />
        </g>
      ))}
      {layout.messages.map((m, i) => (
        <g key={i}>
          <path d={m.path} fill="none" stroke={LINK} strokeWidth={1.4} strokeDasharray={m.dotted ? "4 4" : undefined} />
          <TipMark tip={m.head} at={m.end} />
          {m.both && <TipMark tip={m.head} at={m.start} />}
          {m.text.lines.length > 0 && <OnLink text={m.number === null ? m.text : { ...m.text, x: m.text.x + 7 }} />}
          {m.number !== null && (
            <Lines x={m.text.x - m.text.w / 2 - 7} y={m.text.y} lines={[`${m.number}.`]} fill={LINK} />
          )}
        </g>
      ))}
      {layout.notes.map((n, i) => (
        <g key={i}>
          <rect x={n.x} y={n.y} width={n.w} height={n.h} fill={NOTE_FILL} stroke={NOTE_STROKE} />
          <Lines x={n.x + n.w / 2} y={n.y + n.h / 2} lines={n.lines} />
        </g>
      ))}
    </>
  );
}

/** Colour of a slice: the second time around, a lighter one. The number beside it says which one it is. */
const sliceColor = (i: number) => (i < HUES.length ? HUES[i]! : `color-mix(in srgb, ${HUES[i % HUES.length]!} 50%, var(--code))`);

function PieDrawing({ layout: { title, slices, columns } }: { layout: PieLayout }) {
  return (
    <>
      {title && <Lines {...title} bold />}
      {slices.map(({ path, mark, hint, row }, i) => (
        <g key={i}>
          <title>{hint}</title>
          <path d={path} fill={sliceColor(i)} stroke={BACK} strokeWidth={2} strokeLinejoin="round" />
          {mark && <Lines {...mark} />}
          <rect x={columns.square} y={row.y - 6} width={12} height={12} rx={3} fill={sliceColor(i)} />
          <Lines x={columns.text} y={row.y} lines={row.lines} anchor="start" />
          {row.value && <Lines x={columns.value} y={row.y} lines={[row.value]} anchor="end" />}
          <Lines x={columns.share} y={row.y} lines={[row.share]} fill={LINK} anchor="end" />
        </g>
      ))}
    </>
  );
}

const PLANNED = "color-mix(in srgb, var(--primary) 38%, var(--code))";

function GanttDrawing({ layout }: { layout: GanttLayout }) {
  const { title, bands, ticks, rows, plot, width, excluded, verticals } = layout;
  return (
    <>
      {title && <Lines {...title} bold />}
      {bands.map((b, i) => (
        <g key={i}>
          <rect x={0} y={b.y} width={width} height={b.h} rx={4} fill="var(--muted-foreground)" fillOpacity={0.07} />
          {b.text && <Lines x={8} y={b.y + 14} lines={[b.text]} fill={LINK} bold anchor="start" />}
        </g>
      ))}
      {excluded.map((e, i) => (
        <rect key={i} x={e.x} y={plot.y} width={e.w} height={plot.h} fill="var(--muted-foreground)" fillOpacity={0.11} />
      ))}
      {ticks.map((k, i) => (
        <g key={i}>
          <path d={`M${k.x} ${plot.y}V${plot.y + plot.h}`} stroke={FRAME} strokeDasharray="2 4" />
          <Lines x={k.x} y={plot.y - 10} lines={[k.text]} fill={LINK} />
        </g>
      ))}
      {verticals.map((v, i) => (
        <g key={i}>
          <title>{v.hint}</title>
          <path d={`M${v.x} ${plot.y}V${v.text.y - (v.text.lines.length * LINE) / 2}`} stroke="var(--warn)" strokeWidth={2} />
          <Lines {...v.text} />
        </g>
      ))}
      {rows.map((r, i) => {
        const critical = r.tags.includes("crit");
        const look = {
          fill: r.tags.includes("done") ? "color-mix(in srgb, var(--muted-foreground) 40%, var(--code))" : r.tags.includes("active") ? "var(--primary)" : PLANNED,
          stroke: critical ? "var(--destructive)" : STROKE,
          strokeWidth: critical ? 2 : 1.3,
        };
        return (
          <g key={i}>
            <title>{r.hint}</title>
            <Lines x={16} y={r.y} lines={r.lines} anchor="start" />
            {r.milestone ? (
              <path d={`M${r.x} ${r.y - 9}l9 9l-9 9l-9 -9Z`} {...look} fill={LINK} />
            ) : (
              <rect x={r.x} y={r.y - 8} width={r.w} height={16} rx={3} {...look} />
            )}
            {/* The state in words too, not only as a colour. */}
            {r.tags.length > 0 && <Lines x={r.x + r.w + (r.milestone ? 14 : 7)} y={r.y} lines={[r.tags.join(", ")]} fill={LINK} anchor="start" />}
          </g>
        );
      })}
    </>
  );
}

export function Diagram({ drawing, label }: { drawing: Drawing; label: string }) {
  const { width, height } = drawing.layout;
  return (
    <div className="max-h-[80vh] overflow-auto p-3">
      {/* A little too wide: made smaller. Much too wide: scrolled, or the text could not be read. */}
      <svg
        role="img"
        aria-label={label}
        viewBox={`0 0 ${width} ${height}`}
        width={width}
        className="mx-auto block h-auto select-text"
        style={{ maxWidth: "100%", minWidth: width * 0.7, fontFamily: FONT, fontSize: SIZE }}
      >
        {drawing.kind === "graph" && <GraphDrawing layout={drawing.layout} />}
        {drawing.kind === "sequence" && <SequenceDrawing layout={drawing.layout} />}
        {drawing.kind === "pie" && <PieDrawing layout={drawing.layout} />}
        {drawing.kind === "gantt" && <GanttDrawing layout={drawing.layout} />}
      </svg>
    </div>
  );
}
