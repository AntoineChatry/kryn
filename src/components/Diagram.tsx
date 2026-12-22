import type { ReactNode } from "react";
import type { Drawing } from "@/lib/mermaid";
import type { Style, Tip } from "@/lib/mermaid/graph";
import { type End, LINE, type Layout, type Measure, type PlacedEdge, type PlacedNode, type PlacedText } from "@/lib/mermaid/layout";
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
  anchor?: "start" | "middle";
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
function TipMark({ tip, at }: { tip: Tip; at: End }) {
  const marks: Record<Tip, ReactNode> = {
    none: null,
    arrow: <path d="M0 0L-9 -4.5L-9 4.5Z" fill={LINK} />,
    open: <path d="M-9 -5L0 0L-9 5M-7 0H0" fill="none" />,
    cross: <path d="M-10 -4L-2 4M-10 4L-2 -4M-7 0H0" />,
    circle: <circle cx={-5} r={4.5} fill={LINK} />,
    ring: <circle cx={-6} r={5.5} fill={BACK} />,
    triangle: <path d="M0 0L-13 -7L-13 7Z" fill={BACK} />,
    diamond: <path d="M0 0L-8 -5L-16 0L-8 5Z" fill={LINK} />,
    diamondHollow: <path d="M0 0L-8 -5L-16 0L-8 5Z" fill={BACK} />,
  };
  if (tip === "none") return null;
  return (
    <g transform={`translate(${at.x} ${at.y}) rotate(${at.angle})`} stroke={LINK} strokeWidth={1.4}>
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
  let y = -h / 2 + 5;
  const block = (n: number) => {
    const middle = y + (n * LINE) / 2;
    y += n * LINE;
    return middle;
  };
  return (
    <>
      {node.stereotype && <Lines x={0} y={block(1)} lines={[`«${node.stereotype}»`]} fill={LINK} />}
      <Lines x={0} y={block(lines.length)} lines={lines} bold />
      {node.sections!.map((rows, i) => {
        const line = (y += i === 0 ? 5 : 4);
        y += 4;
        const middle = block(Math.max(1, rows.length));
        return (
          <g key={i}>
            <path d={`M${-w / 2} ${line}H${w / 2}`} stroke={STROKE} />
            {rows.length > 0 && <Lines x={10 - w / 2} y={middle} lines={rows} anchor="start" />}
          </g>
        );
      })}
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
      <path d={path} fill="none" stroke={LINK} strokeWidth={edge.line === "thick" ? 3 : 1.4} strokeDasharray={dash} />
      <TipMark tip={edge.start} at={start} />
      <TipMark tip={edge.end} at={end} />
    </>
  );
}

function GraphDrawing({ layout }: { layout: Layout }) {
  return (
    <>
      {layout.groups.map(({ group, x, y, w, h }) => (
        <g key={group.id}>
          <rect x={x} y={y} width={w} height={h} rx={6} fill="var(--muted-foreground)" fillOpacity={0.07} stroke={FRAME} />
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
        {drawing.kind === "graph" ? <GraphDrawing layout={drawing.layout} /> : <SequenceDrawing layout={drawing.layout} />}
      </svg>
    </div>
  );
}
