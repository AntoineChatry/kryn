import { type GraphNode, labelText, NotDrawn, type Shape, sourceLines, type Style } from "./graph";
import { fromCorner, type Layout, LINE, type Measure, type PlacedEdge, type PlacedGroup, type PlacedNode, sizeOf, wrap } from "./layout";
import { HUES } from "./mindmap";

export interface Timeline {
  title: string;
  sections: string[];
  /** `section` is an index, or null before the first section. */
  periods: { section: number | null; text: string; events: string[] }[];
}

export function parseTimeline(code: string): Timeline {
  const lines = sourceLines(code).map((l) => l.trim()).filter(Boolean);
  if (lines[0] !== "timeline") throw new NotDrawn("not a timeline");
  const out: Timeline = { title: "", sections: [], periods: [] };
  let count = 0;
  for (const s of lines.slice(1)) {
    let m: RegExpExecArray | null;
    if ((m = /^title\s+(.+)$/.exec(s))) out.title = labelText(m[1]!);
    else if ((m = /^section\s+([^:]+)$/.exec(s))) out.sections.push(labelText(m[1]!).replace(/\n/g, " "));
    else if (/^acc(?:Title|Descr)\s*:/.test(s)) continue;
    else {
      // A colon without a space after it is part of the text, as in "10:30".
      const [period = "", ...events] = s.split(/:(?=\s|$)/).map((x) => labelText(x));
      if (/[:#]/.test(period)) throw new NotDrawn(s);
      if (period) out.periods.push({ section: out.sections.length ? out.sections.length - 1 : null, text: period, events: [] });
      const last = out.periods.at(-1);
      if (!last || (!period && last.section !== (out.sections.length ? out.sections.length - 1 : null))) throw new NotDrawn(s);
      last.events.push(...events.filter(Boolean));
      count += 1 + events.length;
    }
  }
  if (out.periods.length === 0) throw new NotDrawn("empty");
  if (count > 150) throw new NotDrawn("too large");
  return out;
}

const GAP = 26;
const PAD = 14;

export function layoutTimeline(time: Timeline, measure: Measure): Layout {
  const box = (label: string, shape: Shape, style?: Style) => {
    const node: GraphNode = { id: "", label, shape, group: null, ...(style && { style }) };
    const lines = wrap(label, measure, 150);
    return { node, lines, ...sizeOf(node, lines, measure) };
  };
  const columns = time.periods.map((p, i) => {
    const hue = HUES[(p.section ?? i) % HUES.length]!;
    const head = box(p.text, "rect", { fill: `color-mix(in srgb, ${hue} 22%, var(--code))`, stroke: hue });
    const events = p.events.map((e) => box(e, "round", { fill: "var(--code)", stroke: `color-mix(in srgb, ${hue} 60%, var(--code))` }));
    return { head, events, w: Math.max(90, head.w, ...events.map((e) => e.w)), hue };
  });
  const headHeight = Math.max(...columns.map((c) => c.head.h));
  const nodes: PlacedNode[] = [];
  const edges: PlacedEdge[] = [];
  const groups: PlacedGroup[] = [];
  const line = (x: number, y: number, x1: number, y1: number, hue: string | undefined, arrow: boolean) => {
    edges.push({
      edge: { from: "", to: "", label: "", line: arrow ? "solid" : "dotted", start: "none", end: arrow ? "arrow" : "none", length: 1, color: hue },
      path: `M${x} ${y}L${arrow ? x1 - 6 : x1} ${y1}`,
      start: { x, y, angle: 180 }, end: { x: x1, y: y1, angle: arrow ? 0 : 90 },
      label: null, startLabel: null, endLabel: null,
    });
  };

  let x = 0;
  let bottom = 0;
  columns.forEach((c, i) => {
    const { section } = time.periods[i]!;
    const before = i > 0 ? time.periods[i - 1]!.section : null;
    if (i > 0) x += GAP;
    if (section !== null && section !== before) {
      x += i > 0 && before === null ? 0 : i > 0 ? PAD : 0;
      groups.push({ group: { id: `${section}`, title: time.sections[section]!, parent: null }, x, y: -PAD - LINE - 6, w: 0, h: 0 });
      x += PAD;
    }
    const group = section === null ? null : `${section}`;
    const middle = x + c.w / 2;
    if (i > 0) {
      const last = nodes.find((n) => n.node.id === `p${i - 1}`)!;
      line(last.x + last.w / 2, headHeight / 2, x, headHeight / 2, undefined, true);
    }
    nodes.push({ ...c.head, node: { ...c.head.node, id: `p${i}`, group }, x: middle, y: headHeight / 2, w: c.w, h: headHeight });
    let y = headHeight + 22;
    c.events.forEach((e, k) => {
      nodes.push({ ...e, node: { ...e.node, id: `e${i} ${k}`, group }, x: middle, y: y + e.h / 2, w: c.w });
      y += e.h + 10;
    });
    if (c.events.length) line(middle, headHeight, middle, y - 10, c.hue, false);
    bottom = Math.max(bottom, y - 10);
    x += c.w;
    const frame = groups.at(-1);
    if (section !== null && frame) {
      // The title can be wider than what is under it.
      const more = Math.max(0, measure(frame.group.title, true) + 2 * PAD - (x + PAD - frame.x));
      const ends = time.periods[i + 1]?.section !== section;
      if (ends) x += more;
      frame.w = x + PAD - frame.x;
    }
  });
  for (const g of groups) g.h = bottom + PAD - g.y;
  // A section without a period would be lost.
  if (groups.length < time.sections.length) throw new NotDrawn("empty section");

  const out = fromCorner({ width: 0, height: 0, nodes, groups, edges });
  if (!time.title) return out;
  const lines = wrap(time.title, measure, 420);
  const w = Math.max(...lines.map((l) => measure(l, true)));
  const down = lines.length * LINE + 10;
  const width = Math.ceil(Math.max(out.width, w + 16));
  const moved = fromCorner({ ...out, groups: [...out.groups, { group: { id: "", title: "", parent: null }, x: (out.width - width) / 2, y: -down, w: width, h: 1 }] });
  return { ...moved, groups: moved.groups.slice(0, -1), title: { x: moved.width / 2, y: 8 + (lines.length * LINE) / 2, w, lines } };
}
