import { type Graph, type GraphEdge, type GraphGroup, type GraphNode, NotDrawn, type Tip } from "./graph";

// Layered layout, in the manner of Sugiyama: ranks, order in each rank, then positions.
// It is computed along two axes, "rank" (the direction of the links) and "cross" (across them),
// and turned to x and y at the end, so the four directions share all of the code.

export type Measure = (text: string, bold?: boolean) => number;

export const LINE = 18;

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}
export interface End {
  x: number;
  y: number;
  /** Direction of the link when it reaches the box, in degrees (0: to the right). */
  angle: number;
}
/** x and y of a node are its center. */
export type PlacedNode = Box & { node: GraphNode; lines: string[]; table?: Table };
export type PlacedGroup = Box & { group: GraphGroup };
export interface PlacedText {
  x: number;
  y: number;
  w: number;
  lines: string[];
}
export interface PlacedEdge {
  edge: GraphEdge;
  path: string;
  start: End;
  end: End;
  label: PlacedText | null;
  startLabel: PlacedText | null;
  endLabel: PlacedText | null;
}
export interface Layout {
  width: number;
  height: number;
  nodes: PlacedNode[];
  groups: PlacedGroup[];
  edges: PlacedEdge[];
  title?: PlacedText;
}

const PAD = 14;
const MARGIN = 8;
const LOOP = 30;
/** Length of the marks that say how many, at the ends of the links between entities. */
const CROW = 20;
const MAX_NODES = 150;
const MAX_EDGES = 300;
const MAX_ITEMS = 3000;

/** Cuts a text into lines of at most `max` pixels, between words. */
export function wrap(text: string, measure: Measure, max: number): string[] {
  return text.split("\n").flatMap((line) => {
    const out: string[] = [];
    let now = "";
    for (const word of line.split(/\s+/)) {
      const longer = now ? `${now} ${word}` : word;
      if (now && measure(longer) > max) {
        out.push(now);
        now = word;
      } else now = longer;
    }
    return [...out, now];
  });
}

const widest = (lines: string[], measure: Measure, bold = false) => Math.max(0, ...lines.map((l) => measure(l, bold)));

const isCrow = (tip: Tip) => tip === "one" || tip === "zeroOne" || tip === "oneMany" || tip === "zeroMany";
const loopReach = (e: GraphEdge) => (isCrow(e.start) || isCrow(e.end) ? LOOP + CROW + 6 : LOOP);

export interface Table {
  columns: number[];
  rows: { cells: string[][]; h: number }[];
}

function tableOf(node: GraphNode, measure: Measure): Table {
  const cells = node.rows!.map((row) => row.map((c) => (c ? wrap(c, measure, 200) : [])));
  const columns = [0, 1, 2, 3].map((c) => Math.max(0, ...cells.map((row) => (row[c]!.length ? widest(row[c]!, measure) + 16 : 0))));
  return { columns, rows: cells.map((row) => ({ cells: row, h: Math.max(...row.map((c) => c.length)) * LINE + 4 })) };
}

export function sizeOf(node: GraphNode, lines: string[], measure: Measure, flat = false): { w: number; h: number } {
  const w = widest(lines, measure);
  const h = lines.length * LINE;
  switch (node.shape) {
    case "frame":
      return node.size!;
    case "startcircle":
      return { w: 16, h: 16 };
    case "endcircle":
      return { w: 20, h: 20 };
    case "bar":
      return flat ? { w: 7, h: 90 } : { w: 90, h: 7 };
    case "class": {
      const rows = node.sections!.flat();
      const name = Math.max(widest(lines, measure, true), node.stereotype ? measure(`«${node.stereotype}»`) : 0);
      const parts = node.sections!.reduce((sum, s) => sum + Math.max(1, s.length) * LINE + 8, 0);
      return { w: Math.max(90, name + 24, widest(rows, measure) + 20), h: h + (node.stereotype ? LINE : 0) + 10 + parts };
    }
    case "entity": {
      const { columns, rows } = tableOf(node, measure);
      const wide = columns.reduce((a, b) => a + b, 0);
      return { w: Math.max(90, widest(lines, measure, true) + 28, wide), h: Math.max(44, h + 12 + rows.reduce((sum, r) => sum + r.h, 0)) };
    }
    case "diamond":
      if (!node.label) return { w: 30, h: 30 };
      return { w: w * 1.5 + 24, h: Math.max(48, h * 2.8 + 6) };
    case "circle":
    case "doublecircle": {
      const d = Math.max(36, Math.hypot(w, h) + (node.shape === "circle" ? 12 : 22));
      return { w: d, h: d };
    }
    case "cylinder":
      return { w: Math.max(60, w + 28), h: h + 32 };
    case "hexagon":
    case "leanRight":
    case "leanLeft":
    case "trapezoid":
    case "trapezoidAlt":
      return { w: w + 52, h: h + 18 };
    case "subroutine":
    case "flag":
      return { w: w + 44, h: h + 18 };
    default:
      return { w: Math.max(44, w + 28), h: h + 18 };
  }
}

/** One thing in a rank: a node, a point where a link goes through, or an empty place of a group. */
interface Item {
  node: number;
  rank: number;
  group: number;
  cross: number;
  /** Size along the ranks. */
  deep: number;
  up: Item[];
  down: Item[];
  /** Place in its rank, counted from the middle. */
  at: number;
  u: number;
  id: number;
}

/** Ranks of the nodes. `pairs` are the links between nodes; those that close a cycle are turned round. */
function rankNodes(count: number, pairs: { a: number; b: number; len: number }[]): number[] {
  const out: number[][] = Array.from({ length: count }, () => []);
  const entered = new Array<boolean>(count).fill(false);
  pairs.forEach((p, i) => {
    out[p.a]!.push(i);
    entered[p.b] = true;
  });
  const state = new Array<number>(count).fill(0);
  const done: number[] = [];
  const visit = (n: number) => {
    state[n] = 1;
    for (const i of out[n]!) {
      const p = pairs[i]!;
      if (p.a !== n) continue;
      if (state[p.b] === 1) [p.a, p.b] = [p.b, p.a];
      else if (state[p.b] === 0) visit(p.b);
    }
    state[n] = 2;
    done.push(n);
  };
  for (const first of [true, false]) for (let n = 0; n < count; n++) if (state[n] === 0 && entered[n] !== first) visit(n);

  const rank = new Array<number>(count).fill(0);
  const next: typeof pairs[] = Array.from({ length: count }, () => []);
  for (const p of pairs) next[p.a]!.push(p);
  const order = done.reverse();
  for (const n of order) for (const p of next[n]!) rank[p.b] = Math.max(rank[p.b]!, rank[n]! + p.len);
  // A node that nothing enters goes next to what it leads to, not to the top.
  const inside = new Set(pairs.map((p) => p.b));
  for (const n of order) {
    if (!inside.has(n) && next[n]!.length) rank[n] = Math.min(...next[n]!.map((p) => rank[p.b]! - p.len));
  }
  const least = Math.min(...rank);
  return rank.map((r) => r - least);
}

/** Several links of a node to itself are one loop with all of their texts. */
function joinLoops(edges: GraphEdge[]): GraphEdge[] {
  const loops = new Map<string, GraphEdge>();
  return edges.flatMap((e) => {
    if (e.from !== e.to) return [e];
    const first = loops.get(e.from);
    if (first) {
      // One line cannot have two kinds of ends.
      if (e.start !== first.start || e.end !== first.end || e.line !== first.line) throw new NotDrawn("different loops");
      first.label = [first.label, e.label].filter(Boolean).join("\n");
      return [];
    }
    const loop = { ...e };
    loops.set(e.from, loop);
    return [loop];
  });
}

const tenth = (n: number) => Math.round(n * 10) / 10;
const movePath = (d: string, dx: number, dy: number) =>
  d.replace(/(-?[\d.]+) (-?[\d.]+)/g, (_, px: string, py: string) => `${tenth(+px + dx)} ${tenth(+py + dy)}`);

function moveEdge(e: PlacedEdge, dx: number, dy: number): PlacedEdge {
  const move = <T extends { x: number; y: number }>(o: T): T => ({ ...o, x: o.x + dx, y: o.y + dy });
  return {
    ...e,
    path: movePath(e.path, dx, dy),
    start: move(e.start),
    end: move(e.end),
    label: e.label && move(e.label),
    startLabel: e.startLabel && move(e.startLabel),
    endLabel: e.endLabel && move(e.endLabel),
  };
}

/** Moves everything so that it starts at the corner, and gives the size of the whole. */
export function fromCorner(l: Layout): Layout {
  const boxes = [...l.nodes.map((n) => ({ ...n, x: n.x - n.w / 2, y: n.y - n.h / 2 })), ...l.groups];
  const [dx, dy] = [MARGIN - Math.min(...boxes.map((b) => b.x)), MARGIN - Math.min(...boxes.map((b) => b.y))];
  const move = <T extends { x: number; y: number }>(o: T): T => ({ ...o, x: o.x + dx, y: o.y + dy });
  return {
    width: Math.ceil(Math.max(...boxes.map((b) => b.x + b.w)) + dx + MARGIN),
    height: Math.ceil(Math.max(...boxes.map((b) => b.y + b.h)) + dy + MARGIN),
    nodes: l.nodes.map(move),
    groups: l.groups.map(move),
    edges: l.edges.map((e) => moveEdge(e, dx, dy)),
  };
}

/**
 * A frame with a direction of its own, or a link to itself, is laid out alone, then put in the diagram as one box. Like
 * Mermaid: only if no link goes from the outside to something in it, otherwise its direction is not followed.
 */
export function layoutGraph(source: Graph, measure: Measure): Layout {
  if (source.nodes.length > MAX_NODES || source.edges.length > MAX_EDGES || source.groups.length > MAX_NODES) throw new NotDrawn("too large");
  const holders = new Map<string, string | null>(source.groups.map((g) => [g.id, g.parent]));
  for (const n of source.nodes) holders.set(n.id, n.group);
  const inside = (id: string, g: string): boolean => {
    const h = holders.get(id) ?? null;
    return h !== null && (h === g || inside(h, g));
  };
  const own = source.groups.find(
    ({ id, direction }) =>
      ((direction && direction !== source.direction) || source.edges.some((e) => e.from === id && e.to === id)) &&
      source.edges.every((e) => inside(e.from, id) === inside(e.to, id)),
  );
  if (!own) return layoutRanks(source, measure);

  const part = <T extends { id: string }>(list: T[], within: boolean) => list.filter((x) => inside(x.id, own.id) === within);
  const up = (h: string | null) => (h === own.id ? null : h);
  const inner = layoutGraph(
    {
      direction: own.direction ?? source.direction,
      nodes: part(source.nodes, true).map((n) => ({ ...n, group: up(n.group) })),
      groups: part(source.groups, true).map((g) => ({ ...g, parent: up(g.parent) })),
      edges: source.edges.filter((e) => inside(e.from, own.id)),
    },
    measure,
  );
  const head = own.title ? LINE + 6 : 0;
  const size = {
    w: Math.max(inner.width + 2 * (PAD - MARGIN), own.title ? measure(own.title, true) + 2 * PAD : 0),
    h: inner.height + 2 * (PAD - MARGIN) + head,
  };
  const outer = layoutGraph(
    {
      direction: source.direction,
      nodes: [...part(source.nodes, false), { id: own.id, label: "", shape: "frame", group: own.parent, size }],
      groups: part(source.groups, false).filter((g) => g !== own),
      edges: source.edges.filter((e) => !inside(e.from, own.id)),
    },
    measure,
  );
  const at = outer.nodes.find((n) => n.node.id === own.id)!;
  const dx = at.x - inner.width / 2;
  const dy = at.y + (head - inner.height) / 2;
  const nodeOf = new Map(source.nodes.map((n) => [n.id, n]));
  const groupOf = new Map(source.groups.map((g) => [g.id, g]));
  return {
    ...outer,
    nodes: [...outer.nodes.filter((n) => n !== at), ...inner.nodes.map((n) => ({ ...n, node: nodeOf.get(n.node.id)!, x: n.x + dx, y: n.y + dy }))],
    groups: [
      ...outer.groups,
      { group: own, x: at.x - at.w / 2, y: at.y - at.h / 2, w: at.w, h: at.h },
      ...inner.groups.map((g) => ({ ...g, group: groupOf.get(g.group.id)!, x: g.x + dx, y: g.y + dy })),
    ],
    edges: [...outer.edges, ...inner.edges.map((e) => moveEdge(e, dx, dy))],
  };
}

function layoutRanks(source: Graph, measure: Measure): Layout {
  const graph = { ...source, edges: joinLoops(source.edges) };
  const { nodes, groups } = graph;
  if (nodes.length === 0) throw new NotDrawn("empty");
  const flat = graph.direction === "LR" || graph.direction === "RL";
  const back = graph.direction === "BT" || graph.direction === "RL";

  // Groups by index, -1 for the whole diagram.
  const groupAt = new Map(groups.map((g, i) => [g.id, i]));
  const parent = groups.map((g) => (g.parent === null ? -1 : groupAt.get(g.parent)!));
  const around = (g: number): number[] => (g < 0 ? [] : [g, ...around(parent[g]!)]);
  const depth = groups.map((_, i) => around(i).length);
  const deepestFirst = groups.map((_, i) => i).sort((a, b) => depth[b]! - depth[a]!);
  const nodeAt = new Map(nodes.map((n, i) => [n.id, i]));
  const nodeGroup = nodes.map((n) => (n.group === null ? -1 : groupAt.get(n.group)!));
  const membersOf = groups.map((_, g) => nodes.flatMap((_, i) => (around(nodeGroup[i]!).includes(g) ? [i] : [])));

  const lines = nodes.map((n) => wrap(n.label, measure, 220));
  const sizes = nodes.map((n, i) => sizeOf(n, lines[i]!, measure, flat));

  // The marks of an entity must not be on one another: a side is long enough for all of its links.
  nodes.forEach((n, i) => {
    if (n.shape !== "entity") return;
    const links = graph.edges.filter((e) => e.from !== e.to && (e.from === n.id || e.to === n.id)).length;
    const side = flat ? "h" : "w";
    sizes[i]![side] = Math.max(sizes[i]![side], links * CROW + 12);
  });

  // --- Ranks
  const ends = graph.edges.map((e) => {
    const side = (id: string) => {
      const g = groupAt.get(id);
      return g === undefined ? { group: -1, members: [nodeAt.get(id)!] } : { group: g, members: membersOf[g]! };
    };
    const [from, to] = [side(e.from), side(e.to)];
    const loop = e.from === e.to;
    if (loop ? from.group >= 0 : from.members.some((m) => to.members.includes(m))) throw new NotDrawn("link into itself");
    return { from, to, loop };
  });
  const seen = new Set<string>();
  const spread = graph.edges.some((e, i) => {
    const key = [e.from, e.to].sort().join("\n");
    const twice = seen.has(key);
    seen.add(key);
    return !ends[i]!.loop && (!!e.label || twice);
  });
  // With a label somewhere, one rank out of two is there to hold the labels.
  const step = spread ? 2 : 1;
  const pairs = graph.edges.flatMap((e, i) => {
    const { from, to, loop } = ends[i]!;
    return loop ? [] : from.members.flatMap((a) => to.members.map((b) => ({ a, b, len: e.length * step })));
  });
  if (pairs.length > 20_000) throw new NotDrawn("too large");
  const nodeRank = rankNodes(nodes.length, pairs);

  // --- Items
  const items: Item[] = [];
  const add = (item: Partial<Item> & Pick<Item, "rank" | "group">): Item => {
    const full: Item = { node: -1, cross: 0, deep: 0, up: [], down: [], at: 0, u: 0, id: items.length, ...item };
    items.push(full);
    if (items.length > MAX_ITEMS) throw new NotDrawn("too large");
    return full;
  };
  const loopText = nodes.map(() => 0);
  graph.edges.forEach((e, i) => {
    if (!ends[i]!.loop) return;
    const n = nodeAt.get(e.from)!;
    const l = wrap(e.label, measure, 160);
    const size = loopReach(e) + (e.label ? (flat ? l.length * LINE : widest(l, measure)) + 8 : 0);
    loopText[n] = Math.max(loopText[n]!, size);
  });
  const nodeItems = nodes.map((_, i) => {
    const { w, h } = sizes[i]!;
    return add({ node: i, rank: nodeRank[i]!, group: nodeGroup[i]!, cross: (flat ? h : w) + 2 * loopText[i]!, deep: flat ? w : h });
  });

  interface Route {
    edge: number;
    low: Item;
    high: Item;
    lowGroup: number;
    highGroup: number;
    via: Item[];
    /** The link goes against the ranks. */
    turned: boolean;
    label: Item | null;
    text: string[];
  }
  const routes: Route[] = [];
  graph.edges.forEach((edge, i) => {
    const { from, to, loop } = ends[i]!;
    if (loop) return;
    const ranks = (m: number[]) => m.map((n) => nodeRank[n]!);
    const at = (m: number[], rank: number) => nodeItems[m.find((n) => nodeRank[n] === rank)!]!;
    const [fromMin, fromMax] = [Math.min(...ranks(from.members)), Math.max(...ranks(from.members))];
    const [toMin, toMax] = [Math.min(...ranks(to.members)), Math.max(...ranks(to.members))];
    let turned = false;
    let [lowGroup, highGroup] = [from.group, to.group];
    let low: Item;
    let high: Item;
    if (fromMax < toMin) [low, high] = [at(from.members, fromMax), at(to.members, toMin)];
    else if (toMax < fromMin) {
      turned = true;
      [low, high, lowGroup, highGroup] = [at(to.members, toMax), at(from.members, fromMin), to.group, from.group];
    } else {
      // The group is on both sides of the other end: the link goes to one of its nodes.
      const found = from.members.flatMap((a) => to.members.map((b) => [a, b] as const)).find(([a, b]) => nodeRank[a] !== nodeRank[b]);
      if (!found) throw new NotDrawn("link between boxes of one rank");
      turned = nodeRank[found[0]]! > nodeRank[found[1]]!;
      [low, high] = turned ? [nodeItems[found[1]]!, nodeItems[found[0]]!] : [nodeItems[found[0]]!, nodeItems[found[1]]!];
      lowGroup = highGroup = -1;
    }
    const shared = around(high.group);
    const group = around(low.group).find((g) => shared.includes(g)) ?? -1;
    const via: Item[] = [];
    for (let r = low.rank + 1; r < high.rank; r++) via.push(add({ rank: r, group }));
    const chain = [low, ...via, high];
    for (let k = 1; k < chain.length; k++) {
      chain[k - 1]!.down.push(chain[k]!);
      chain[k]!.up.push(chain[k - 1]!);
    }
    const text = edge.label ? wrap(edge.label, measure, 180) : [];
    const label = text.length ? via[(via.length - 1) >> 1]! : null;
    if (label) {
      const [w, h] = [widest(text, measure) + 10, text.length * LINE + 4];
      [label.cross, label.deep] = flat ? [h, w] : [w, h];
    }
    routes.push({ edge: i, low, high, lowGroup, highGroup, via, turned, label, text });
  });

  const span = groups.map(() => [Infinity, -Infinity] as [number, number]);
  for (const it of items) {
    for (const g of around(it.group)) span[g] = [Math.min(span[g]![0], it.rank), Math.max(span[g]![1], it.rank)];
  }
  // A group has something in each of its ranks, so that nothing else is put inside its frame.
  for (const g of deepestFirst) {
    const has = new Set(items.filter((it) => around(it.group).includes(g)).map((it) => it.rank));
    for (let r = span[g]![0]; r <= span[g]![1]; r++) if (!has.has(r)) add({ rank: r, group: g });
  }

  // --- Order in each rank. The items of a group stay together, and groups keep the same order in all ranks.
  const last = Math.max(...items.map((it) => it.rank));
  let ranks: Item[][] = Array.from({ length: last + 1 }, (_, r) => items.filter((it) => it.rank === r));
  const place = (list: Item[]) => list.forEach((it, i) => (it.at = i - (list.length - 1) / 2));
  const childAt = (g: number, inside: number) => around(g).find((x) => parent[x] === inside)!;
  const sorted = (list: Item[], key: (it: Item) => number, groupKey: number[], inside = -1): Item[] => {
    const parts = new Map<string, { key: number; items: Item[]; group: number }>();
    for (const it of list) {
      const g = it.group === inside ? -1 : childAt(it.group, inside);
      const name = g < 0 ? `i${it.id}` : `g${g}`;
      const part = parts.get(name);
      if (part) part.items.push(it);
      else parts.set(name, { key: g < 0 ? key(it) : groupKey[g]! + g * 1e-6, items: [it], group: g });
    }
    return [...parts.values()]
      .sort((a, b) => a.key - b.key)
      .flatMap((p) => (p.group < 0 ? p.items : sorted(p.items, key, groupKey, p.group)));
  };
  const mean = (list: number[]) => list.reduce((a, b) => a + b, 0) / list.length;
  const crossings = () => {
    let n = 0;
    for (const list of ranks) {
      const links = list.flatMap((a) => a.down.map((b) => [a.at, b.at] as const));
      for (let i = 0; i < links.length; i++) {
        for (let j = i + 1; j < links.length; j++) {
          if ((links[i]![0] - links[j]![0]) * (links[i]![1] - links[j]![1]) < 0) n++;
        }
      }
    }
    return n;
  };
  const membersIn = groups.map((_, g) => items.filter((it) => around(it.group).includes(g)));
  {
    const first = new Map(items.map((it) => [it, it.id]));
    for (const r of routes) r.via.forEach((v) => first.set(v, (r.low.id + r.high.id) / 2));
    const firstOf = (it: Item) => first.get(it)!;
    const keys = membersIn.map((m) => mean(m.map(firstOf)));
    ranks = ranks.map((list) => sorted(list, firstOf, keys));
    ranks.forEach(place);
  }
  let best = { n: crossings(), ranks };
  for (let round = 0; round < 16 && best.n > 0; round++) {
    const side = round % 2 === 0 ? "up" : "down";
    const near = (it: Item) => (it[side].length ? mean(it[side].map((o) => o.at)) : it.at);
    const keys = membersIn.map((m) => mean(m.map(near)));
    const next = [...ranks];
    for (let k = 0; k <= last; k++) {
      const r = side === "up" ? k : last - k;
      next[r] = sorted(next[r]!, near, keys);
      place(next[r]!);
    }
    ranks = next;
    const n = crossings();
    if (n < best.n) best = { n, ranks };
  }
  ranks = best.ranks;
  ranks.forEach(place);

  // --- Positions across the ranks: least distances between neighbours, then each item as near as
  // possible to what it is linked to. Variables: the items, then the two sides of each group.
  const title = groups.map((g) => (g.title ? measure(g.title, true) + 2 * PAD : 0));
  const titleHeight = groups.map((g) => (g.title ? LINE + 6 : 0));
  const left = (g: number) => items.length + 2 * g;
  const right = (g: number) => left(g) + 1;
  const count = items.length + 2 * groups.length;
  const after: [to: number, least: number][][] = Array.from({ length: count }, () => []);
  const before: [from: number, least: number][][] = Array.from({ length: count }, () => []);
  const apart = (a: number, b: number, d: number) => {
    after[a]!.push([b, d]);
    before[b]!.push([a, d]);
  };
  const gap = (a: Item | null, b: Item | null) => (a?.node === -1 || b?.node === -1 ? 18 : 32);
  const startPad = (g: number) => PAD + (flat ? titleHeight[g]! : 0);
  for (const list of ranks) {
    let prev: { v: number; half: number; item: Item | null; opened: number } | null = null;
    let inside: number[] = [];
    const meet = (v: number, half: number, item: Item | null, pad: number | null) => {
      if (prev) apart(prev.v, v, prev.half + half + (pad ?? (prev.opened >= 0 ? startPad(prev.opened) : gap(prev.item, item))));
    };
    const close = (g: number) => {
      meet(right(g), 0, null, PAD);
      prev = { v: right(g), half: 0, item: null, opened: -1 };
    };
    for (const it of list) {
      const path = around(it.group).reverse();
      while (inside.length && path[inside.length - 1] !== inside.at(-1)) close(inside.pop()!);
      for (const g of path.slice(inside.length)) {
        meet(left(g), 0, null, null);
        prev = { v: left(g), half: 0, item: null, opened: g };
      }
      inside = path;
      meet(it.id, it.cross / 2, it, null);
      prev = { v: it.id, half: it.cross / 2, item: it, opened: -1 };
    }
    while (inside.length) close(inside.pop()!);
  }
  if (!flat) groups.forEach((_, g) => apart(left(g), right(g), title[g]!));

  const waiting = before.map((b) => b.length);
  const order = waiting.flatMap((n, v) => (n === 0 ? [v] : []));
  for (let i = 0; i < order.length; i++) for (const [to] of after[order[i]!]!) if (--waiting[to]! === 0) order.push(to);
  if (order.length < count) throw new NotDrawn("no order");
  let x = new Array<number>(count).fill(0);
  // Both passes respect all of the distances, so their mean does too.
  const settle = (wish: number[]) => {
    const low = [...wish];
    const high = [...wish];
    for (const v of order) for (const [from, d] of before[v]!) low[v] = Math.max(low[v]!, low[from]! + d);
    for (let i = count - 1; i >= 0; i--) {
      const v = order[i]!;
      for (const [to, d] of after[v]!) high[v] = Math.min(high[v]!, high[to]! - d);
    }
    x = low.map((l, v) => (l + high[v]!) / 2);
  };
  settle(x);
  const pull = (it: Item, sides: ("up" | "down")[]) => {
    let sum = 0;
    let weight = 0;
    for (const side of sides) {
      for (const o of it[side]) {
        const w = it.node < 0 && o.node < 0 ? 6 : it.node < 0 || o.node < 0 ? 2 : 1;
        sum += x[o.id]! * w;
        weight += w;
      }
    }
    return weight ? sum / weight : x[it.id]!;
  };
  for (let round = 0; round < 8; round++) {
    const side = round % 2 === 0 ? "up" : "down";
    for (let k = 0; k <= last; k++) {
      const wish = [...x];
      for (const it of ranks[side === "up" ? k : last - k]!) wish[it.id] = pull(it, [side]);
      settle(wish);
    }
  }
  for (let round = 0; round < 40; round++) {
    const wish = [...x];
    for (const it of items) wish[it.id] = (x[it.id]! + pull(it, ["up", "down"])) / 2;
    settle(wish);
  }
  /** How far from the middle of a node its links can be, on one side. */
  const room = (it: Item, down: boolean): number => {
    const { shape } = nodes[it.node]!;
    const cross = flat ? sizes[it.node]!.h : sizes[it.node]!.w;
    if (flat && /^(?:lean|trap|flag)/.test(shape)) return 0;
    if (shape === "entity") return cross / 2 - 10;
    if (shape === "diamond" || (flat && shape === "hexagon")) {
      // One point for all of the links, unless some come and others go.
      const turned = new Set(routes.filter((r) => (down ? r.low : r.high) === it).map((r) => r.turned));
      return turned.size > 1 ? cross * 0.15 : 0;
    }
    return cross * (shape.endsWith("circle") ? 0.2 : 0.3);
  };
  const clamp = (n: number, least: number, most: number) => Math.max(least, Math.min(most, n));
  /** Place where a link can go straight from one box to the other, as near as possible to `u`. */
  const straight = (r: Route, u: number): number | null => {
    const [a, b] = [room(r.low, true), room(r.high, false)];
    const least = Math.max(x[r.low.id]! - a, x[r.high.id]! - b);
    const most = Math.min(x[r.low.id]! + a, x[r.high.id]! + b);
    return least <= most ? clamp(u, least, most) : null;
  };
  // The points of a long link on one line, wherever there is room for it.
  for (let round = 0; round < 12; round++) {
    const wish = [...x];
    for (const r of routes) {
      if (r.via.length === 0) continue;
      const u = mean(r.via.map((it) => x[it.id]!));
      const line = straight(r, u) ?? u;
      for (const it of r.via) wish[it.id] = line;
    }
    settle(wish);
  }
  for (const it of items) it.u = x[it.id]!;

  // --- Positions along the ranks
  // The title of a frame is at the top of the screen: before the ranks, after them if they go up.
  const deep = ranks.map((list) => Math.max(0, ...list.map((it) => it.deep)));
  const padIn = groups.map(() => 0);
  const padOut = groups.map(() => 0);
  for (const g of deepestFirst) {
    const inner = groups.flatMap((_, c) => (parent[c] === g ? [c] : []));
    const first = inner.filter((c) => span[c]![0] === span[g]![0]).map((c) => padIn[c]!);
    const end = inner.filter((c) => span[c]![1] === span[g]![1]).map((c) => padOut[c]!);
    padIn[g] = Math.max(0, ...first) + PAD + (!flat && !back ? titleHeight[g]! : 0);
    padOut[g] = Math.max(0, ...end) + PAD + (!flat && back ? titleHeight[g]! : 0);
    if (!flat) continue;
    // The title runs along the ranks here: a short frame is made longer.
    const [a, b] = span[g]!;
    const has = deep.slice(a, b + 1).reduce((sum, d) => sum + d, 0) + (b - a) * 24 + padIn[g]! + padOut[g]!;
    const more = Math.max(0, title[g]! - has) / 2;
    padIn[g]! += more;
    padOut[g]! += more;
  }
  const top: number[] = [];
  // Room for the texts at the ends of the links, as "0..*".
  const between = (spread ? 24 : 46) + (graph.edges.some((e) => e.startLabel || e.endLabel) ? 10 : 0) + (graph.edges.some((e) => isCrow(e.start) || isCrow(e.end)) ? CROW : 0);
  let v = 0;
  for (let r = 0; r <= last; r++) {
    const begins = Math.max(0, ...groups.map((_, g) => (span[g]![0] === r ? padIn[g]! : 0)));
    const ended = Math.max(0, ...groups.map((_, g) => (span[g]![1] === r - 1 ? padOut[g]! : 0)));
    if (r > 0) v += between + ended + begins;
    top.push(v);
    v += deep[r]!;
  }
  const bottom = (r: number) => top[r]! + deep[r]!;

  // --- To x and y
  const sign = back ? -1 : 1;
  const point = (u: number, w: number) => (flat ? { x: sign * w, y: u } : { x: u, y: sign * w });
  const box = (u0: number, u1: number, v0: number, v1: number): Box => {
    const [a, b] = [point(u0, v0), point(u1, v1)];
    return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) };
  };
  const middle = (r: number) => (top[r]! + bottom(r)) / 2;
  const placedNodes = nodeItems.map((it, i): PlacedNode => ({
    node: nodes[i]!,
    lines: lines[i]!,
    ...point(it.u, middle(it.rank)),
    ...sizes[i]!,
    ...(nodes[i]!.rows && { table: tableOf(nodes[i]!, measure) }),
  }));

  const sides = groups.map(() => [0, 0] as [number, number]);
  for (const g of deepestFirst) {
    const inner = groups.flatMap((_, c) => (parent[c] === g ? [sides[c]!] : []));
    const own = items.filter((it) => it.group === g);
    let a = Math.min(...inner.map((s) => s[0]), ...own.map((it) => it.u - it.cross / 2)) - startPad(g);
    let b = Math.max(...inner.map((s) => s[1]), ...own.map((it) => it.u + it.cross / 2)) + PAD;
    if (!flat && b - a < title[g]!) {
      b = Math.min(x[right(g)]!, a + title[g]!);
      a = Math.max(x[left(g)]!, b - title[g]!);
    }
    sides[g] = [a, b];
  }
  const groupIn = (g: number) => top[span[g]![0]]! - padIn[g]!;
  const groupOut = (g: number) => bottom(span[g]![1]) + padOut[g]!;
  const placedGroups = groups
    .map((group, g): PlacedGroup => ({ group, ...box(sides[g]![0], sides[g]![1], groupIn(g), groupOut(g)) }))
    .sort((a, b) => depth[groupAt.get(a.group.id)!]! - depth[groupAt.get(b.group.id)!]!);

  /** Where a link leaves a node that goes to `u`: distance from the center on both axes. */
  const port = (it: Item, u: number, down: boolean): [number, number] => {
    const { shape } = nodes[it.node]!;
    const { w, h } = sizes[it.node]!;
    const half = it.deep / 2;
    const most = room(it, down);
    const off = clamp(u - it.u, -most, most);
    if (flat && /^(?:lean|trap)/.test(shape)) return [0, half - h / 4];
    if (flat && shape === "flag" && down === back) return [0, half - 10];
    if (flat && shape === "hexagon") return [off, half - Math.abs(off)];
    if (shape === "diamond") return [off, half * (1 - Math.abs(off) / ((flat ? h : w) / 2))];
    if (shape.endsWith("circle")) return [off, Math.sqrt(half * half - off * off)];
    return [off, half];
  };

  const f = tenth;
  const angleOf = (du: number, dv: number) => {
    const p = point(du, dv);
    return (Math.atan2(p.y, p.x) * 180) / Math.PI;
  };
  const endText = (text: string | undefined, e: End): PlacedText | null => {
    if (!text) return null;
    const w = measure(text);
    // Beside the link, a little away from the box.
    const a = (e.angle * Math.PI) / 180;
    const [dx, dy] = [Math.cos(a), Math.sin(a)];
    return Math.abs(dy) > 0.5
      ? { x: e.x + 10 + w / 2, y: e.y - dy * 18, w, lines: [text] }
      : { x: e.x - dx * (18 + w / 2), y: e.y - 11, w, lines: [text] };
  };
  const placedEdges: PlacedEdge[] = [];
  const TIP = 6;
  const directOf = (r: Route) => (r.via.length ? null : straight(r, (r.low.u + r.high.u) / 2));
  const lowPort = (r: Route) => port(r.low, directOf(r) ?? (r.via[0] ?? r.high).u, true);
  const highPort = (r: Route) => port(r.high, directOf(r) ?? (r.via.at(-1) ?? r.low).u, false);
  // The links of an entity, on each side, far enough from one another for their marks.
  const apartOf = new Map<Route, { low?: number; high?: number }>(routes.map((r) => [r, {}]));
  for (const it of nodeItems) {
    if (nodes[it.node]!.shape !== "entity") continue;
    for (const side of ["low", "high"] as const) {
      const toward = (r: Route) => (side === "low" ? (r.via[0] ?? r.high) : (r.via.at(-1) ?? r.low)).u;
      const own = routes.filter((r) => r[side] === it).sort((a, b) => toward(a) - toward(b));
      const off = own.map((r) => (side === "low" ? lowPort(r) : highPort(r))[0]);
      const most = room(it, side === "low");
      for (let i = 1; i < off.length; i++) off[i] = Math.max(off[i]!, off[i - 1]! + CROW);
      for (let i = off.length - 1; i >= 0; i--) off[i] = Math.min(off[i]!, i === off.length - 1 ? most : off[i + 1]! - CROW);
      own.forEach((r, i) => (apartOf.get(r)![side] = off[i]));
    }
  }
  for (const r of routes) {
    const edge = graph.edges[r.edge]!;
    const [lowTip, highTip] = r.turned ? [edge.end, edge.start] : [edge.start, edge.end];
    const [lowAt, lowHalf] = lowPort(r);
    const [highAt, highHalf] = highPort(r);
    const { low: lowOff = lowAt, high: highOff = highAt } = apartOf.get(r)!;
    const a: [number, number] = [r.low.u + lowOff, r.lowGroup < 0 ? middle(r.low.rank) + lowHalf : groupOut(r.lowGroup)];
    const b: [number, number] = [r.high.u + highOff, r.highGroup < 0 ? middle(r.high.rank) - highHalf : groupIn(r.highGroup)];
    // These marks are on the line itself, straight in front of the box.
    const [lowCrow, highCrow] = [isCrow(lowTip), isCrow(highTip)];
    const points: [number, number][] = [[a[0], a[1] + (lowTip === "none" || lowCrow ? 0 : TIP)]];
    if (lowCrow) points.push([a[0], Math.max(a[1] + CROW, bottom(r.low.rank))]);
    else if (r.lowGroup < 0 && bottom(r.low.rank) > a[1] + TIP) points.push([a[0], bottom(r.low.rank)]);
    for (const it of r.via) points.push([it.u, top[it.rank]!], [it.u, bottom(it.rank)]);
    if (highCrow) points.push([b[0], Math.min(b[1] - CROW, top[r.high.rank]!)]);
    else if (r.highGroup < 0 && top[r.high.rank]! < b[1] - TIP) points.push([b[0], top[r.high.rank]!]);
    points.push([b[0], b[1] - (highTip === "none" || highCrow ? 0 : TIP)]);
    if (r.turned) points.reverse();
    const xy = (u: number, w: number) => {
      const p = point(u, w);
      return `${f(p.x)} ${f(p.y)}`;
    };
    let path = `M${xy(...points[0]!)}`;
    for (let i = 1; i < points.length; i++) {
      const [[u0, v0], [u1, v1]] = [points[i - 1]!, points[i]!];
      if (Math.abs(u0 - u1) < 0.5) path += `L${xy(u1, v1)}`;
      else path += `C${xy(u0, (v0 + v1) / 2)} ${xy(u1, (v0 + v1) / 2)} ${xy(u1, v1)}`;
    }
    const lowEnd: End = { ...point(...a), angle: angleOf(0, -1) };
    const highEnd: End = { ...point(...b), angle: angleOf(0, 1) };
    const [start, end] = r.turned ? [highEnd, lowEnd] : [lowEnd, highEnd];
    const label = r.label && { ...point(r.label.u, middle(r.label.rank)), w: widest(r.text, measure), lines: r.text };
    placedEdges.push({ edge, path, start, end, label, startLabel: endText(edge.startLabel, start), endLabel: endText(edge.endLabel, end) });
  }
  graph.edges.forEach((edge, i) => {
    if (!ends[i]!.loop) return;
    const n = nodeAt.get(edge.from)!;
    const it = nodeItems[n]!;
    const half = (flat ? sizes[n]!.h : sizes[n]!.w) / 2;
    const crow = isCrow(edge.start) || isCrow(edge.end);
    const off = crow ? 12 : it.deep / 6;
    const reach = loopReach(edge);
    const { shape } = nodes[n]!;
    const edgeAt = it.u + (shape === "diamond" ? half * (2 / 3) : shape.endsWith("circle") ? half * 0.94 : half);
    const [out, m] = [it.u + half + reach - 6, middle(it.rank)];
    const at = (u: number, w: number) => {
      const p = point(u, w);
      return `${f(p.x)} ${f(p.y)}`;
    };
    const lead = (w: number) => (crow ? `L${at(edgeAt + CROW, w)}` : "");
    const path = crow
      ? `M${at(edgeAt, m - off)}${lead(m - off)}C${at(out + 8, m - off)} ${at(out + 8, m + off)} ${at(edgeAt + CROW, m + off)}L${at(edgeAt, m + off)}`
      : `M${at(edgeAt, m - off)}C${at(out, m - off * 2)} ${at(out, m + off * 2)} ${at(edgeAt + TIP, m + off)}`;
    const text = edge.label ? wrap(edge.label, measure, 160) : null;
    const w = text ? widest(text, measure) : 0;
    const beside = it.u + half + reach + (text ? (flat ? text.length * LINE : w) / 2 : 0);
    placedEdges.push({
      edge,
      path,
      start: { ...point(edgeAt, m - off), angle: angleOf(-1, 0) },
      end: { ...point(edgeAt, m + off), angle: angleOf(-1, 0) },
      label: text && { ...point(beside, m), w, lines: text },
      startLabel: null,
      endLabel: null,
    });
  });

  // --- Everything from the corner (0, 0)
  const texts = placedEdges.flatMap((e) => [e.label, e.startLabel, e.endLabel].filter((t) => t !== null));
  const boxes: Box[] = [
    ...placedNodes.map((n) => ({ x: n.x - n.w / 2, y: n.y - n.h / 2, w: n.w, h: n.h })),
    ...placedGroups,
    ...texts.map((t) => ({ x: t.x - t.w / 2, y: t.y - (t.lines.length * LINE) / 2, w: t.w, h: t.lines.length * LINE })),
    ...routes.flatMap((r) => r.via.map((it) => ({ ...point(it.u, middle(it.rank)), w: 0, h: 0 }))),
    ...graph.edges.flatMap((e, i) => {
      if (!ends[i]!.loop) return [];
      const it = nodeItems[nodeAt.get(e.from)!]!;
      return [{ ...point(it.u + it.cross / 2 - loopText[it.node]! + loopReach(e), middle(it.rank)), w: 0, h: 0 }];
    }),
  ];
  const dx = MARGIN - Math.min(...boxes.map((b) => b.x));
  const dy = MARGIN - Math.min(...boxes.map((b) => b.y));
  const shift = <T extends { x: number; y: number }>(o: T): T => ({ ...o, x: o.x + dx, y: o.y + dy });
  return {
    width: Math.ceil(Math.max(...boxes.map((b) => b.x + b.w)) + dx + MARGIN),
    height: Math.ceil(Math.max(...boxes.map((b) => b.y + b.h)) + dy + MARGIN),
    nodes: placedNodes.map(shift),
    groups: placedGroups.map(shift),
    edges: placedEdges.map((e) => moveEdge(e, dx, dy)),
  };
}
