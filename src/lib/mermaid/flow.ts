import { type Direction, type Graph, type GraphEdge, type GraphNode, labelText, NotDrawn, type Shape, sourceLines, type Style, type Tip } from "./graph";

export const NAME = "[\\p{L}\\p{N}_]+(?:[-.][\\p{L}\\p{N}_]+)*";
const ID = new RegExp(`^${NAME}`, "u");

// The longest opening first: "[(" before "[".
const SHAPES: [open: string, close: string, shape: Shape][] = [
  ["(((", ")))", "doublecircle"],
  ["((", "))", "circle"],
  ["([", "])", "stadium"],
  ["[[", "]]", "subroutine"],
  ["[(", ")]", "cylinder"],
  ["[/", "/]", "leanRight"],
  ["[/", "\\]", "trapezoid"],
  ["[\\", "\\]", "leanLeft"],
  ["[\\", "/]", "trapezoidAlt"],
  ["{{", "}}", "hexagon"],
  ["[", "]", "rect"],
  ["(", ")", "round"],
  ["{", "}", "diamond"],
  [">", "]", "flag"],
];

/** Names of the `A@{ shape: … }` form. Another name gives a rectangle. */
const NAMED_SHAPES: Record<string, Shape> = {
  rounded: "round", event: "round", stadium: "stadium", pill: "stadium", terminal: "stadium", subproc: "subroutine",
  "fr-rect": "subroutine", subprocess: "subroutine", cyl: "cylinder", cylinder: "cylinder", db: "cylinder", database: "cylinder",
  circle: "circle", circ: "circle", "dbl-circ": "doublecircle", "double-circle": "doublecircle", diam: "diamond",
  diamond: "diamond", decision: "diamond", question: "diamond", hex: "hexagon", hexagon: "hexagon", prepare: "hexagon",
  "lean-r": "leanRight", "in-out": "leanRight", "lean-l": "leanLeft", "out-in": "leanLeft", "trap-b": "trapezoid",
  trapezoid: "trapezoid", "trap-t": "trapezoidAlt", odd: "flag",
};

const COLORS: Record<string, string> = {
  white: "#ffffff", black: "#000000", red: "#ff0000", green: "#008000", blue: "#0000ff", yellow: "#ffff00",
  orange: "#ffa500", pink: "#ffc0cb", purple: "#800080", gray: "#808080", grey: "#808080", lightblue: "#add8e6",
  lightgreen: "#90ee90", lightgray: "#d3d3d3", lightgrey: "#d3d3d3", lightyellow: "#ffffe0", cyan: "#00ffff",
};

/** Only plain colours: the text comes from a model and must not reach anything else through a style. */
function color(raw: string): string | undefined {
  const v = raw.trim().toLowerCase();
  return /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/.test(v) ? v : COLORS[v];
}

function luminance(hex: string): number {
  const full = hex.length === 4 ? [...hex.slice(1)].map((c) => c + c).join("") : hex.slice(1);
  const [r = 0, g = 0, b = 0] = [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16));
  return (0.299 * r + 0.587 * g + 0.114 * b) / 255;
}

export function parseStyle(raw: string): Style {
  const style: Style = {};
  for (const part of raw.replace(/;\s*$/, "").split(",")) {
    const [key, value] = part.split(":");
    const c = value === undefined ? undefined : color(value);
    const name = key?.trim();
    if (c && (name === "fill" || name === "stroke" || name === "color")) style[name] = c;
  }
  // A colour chosen for another theme must stay readable in this one.
  if (style.fill && !style.color) style.color = luminance(style.fill) > 0.5 ? "#111111" : "#ffffff";
  return style;
}

/** Style of a box: that of its classes, then its own. */
export function mixStyles(classes: Map<string, Style>, names: string[] = [], own?: Style): Style | undefined {
  const style = Object.assign({}, ...["default", ...names].map((c) => classes.get(c)), own) as Style;
  return Object.keys(style).length ? style : undefined;
}

/** Cuts at the ends of lines and at ";", but not inside quotes or brackets. */
function statements(lines: string[]): string[] {
  const text = lines.join("\n");
  const out: string[] = [];
  let from = 0;
  let depth = 0;
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (c === '"') quoted = quoted ? false : text.indexOf('"', i + 1) > 0;
    else if (quoted) continue;
    else if ("[({".includes(c)) depth++;
    else if ("])}".includes(c)) depth = Math.max(0, depth - 1);
    else if (c === "\n" || (c === ";" && depth === 0 && !/[#&]\w+$/.test(text.slice(Math.max(0, i - 8), i)))) {
      out.push(text.slice(from, i));
      from = i + 1;
      depth = 0;
    }
  }
  out.push(text.slice(from));
  return out.map((s) => s.trim()).filter(Boolean);
}

interface Link {
  size: number;
  line: GraphEdge["line"];
  start: Tip;
  end: Tip;
  length: number;
  label: string;
}

const TIPS: Record<string, Tip> = { "<": "arrow", ">": "arrow", x: "cross", o: "circle" };

// A text starts and ends with something else than a space, unless there are only spaces: were they
// also in its middle part, each run of them would be cut in all possible ways.
const LINKS: [re: RegExp, line: GraphEdge["line"], text: boolean][] = [
  [/^([<xo]?)-(-+)([->xo])/, "solid", false],
  [/^([<xo]?)=(=+)([=>xo])/, "thick", false],
  [/^([<xo]?)-(\.+)-([>xo]?)/, "dotted", false],
  [/^([<xo]?)--\s*("[^"]*"|[^-\s](?:.*?\S)??|(?<=\s)(?:\S(?:.*?\S)??)??)\s*-(-+)([->]|[xo](?=\s))/, "solid", true],
  [/^([<xo]?)==\s*("[^"]*"|[^=\s](?:.*?\S)??|(?<=\s)(?:\S(?:.*?\S)??)??)\s*=(=+)([=>]|[xo](?=\s))/, "thick", true],
  [/^([<xo]?)-\.\s*("[^"]*"|[^.\s](?:.*?\S)??|(?<=\s)(?:\S(?:.*?\S)??)??)\s*(\.+)-([>xo]?)/, "dotted", true],
];

function readLink(s: string): Link | null {
  const hidden = /^~~(~+)/.exec(s);
  let link: Link | null = null;
  if (hidden) {
    link = { size: hidden[0].length, line: "hidden", start: "none", end: "none", length: hidden[1]!.length, label: "" };
  }
  for (const [re, line, text] of link ? [] : LINKS) {
    const m = re.exec(s);
    if (!m) continue;
    const [start, label, body, end] = text ? [m[1], m[2], m[3], m[4]] : [m[1], "", m[2], m[3]];
    link = {
      size: m[0].length,
      line,
      start: TIPS[start ?? ""] ?? "none",
      end: TIPS[end ?? ""] ?? "none",
      length: body!.length,
      label: labelText(label ?? ""),
    };
    break;
  }
  if (!link) return null;
  const after = /^\s*\|(\s*"[^"]*"\s*|[^|]*)\|/.exec(s.slice(link.size));
  if (after) {
    link.size += after[0].length;
    link.label = labelText(after[1]!);
  }
  link.length = Math.min(link.length, 6);
  return link;
}

/** Shape and text written after the id of a node. */
function readShape(s: string): { size: number; shape: Shape; label: string } | null {
  for (const [open, close, shape] of SHAPES) {
    if (!s.startsWith(open)) continue;
    const quoted = /^\s*"([^"]*)"\s*/.exec(s.slice(open.length));
    if (quoted) {
      const at = open.length + quoted[0].length;
      if (s.startsWith(close, at)) return { size: at + close.length, shape, label: labelText(quoted[1]!) };
      continue;
    }
    const at = s.indexOf(close, open.length);
    const label = at < 0 ? "" : s.slice(open.length, at);
    if (at < 0 || (close.endsWith("]") && label.includes("]"))) continue;
    return { size: at + close.length, shape, label: labelText(label) };
  }
  return null;
}

export function parseDirection(raw: string | undefined): Direction {
  return raw === "BT" || raw === "LR" || raw === "RL" ? raw : "TB";
}

export function parseFlow(code: string): Graph {
  const all = statements(sourceLines(code));
  const header = /^(?:flowchart|graph)(?:-elk)?(?:\s+(TB|TD|BT|LR|RL))?\s*$/.exec(all[0] ?? "");
  if (!header) throw new NotDrawn("not a flowchart");

  const graph: Graph = { direction: parseDirection(header[1]), nodes: [], edges: [], groups: [] };
  const nodes = new Map<string, GraphNode & { described: boolean }>();
  const classes = new Map<string, Style>();
  const classOf = new Map<string, string[]>();
  const styleOf = new Map<string, Style>();
  const open: string[] = [];
  /** Colour of a link by its number, the default one at -1. */
  const linkColors = new Map<number, string>();

  const node = (id: string) => {
    let n = nodes.get(id);
    if (!n) {
      n = { id, label: id, shape: "rect", group: null, described: false };
      nodes.set(id, n);
    }
    // Like Mermaid: the first subgraph that names a node holds it.
    n.group ??= open.at(-1) ?? null;
    return n;
  };
  const addClass = (id: string, name: string) => classOf.set(id, [...(classOf.get(id) ?? []), name]);

  const chain = (statement: string) => {
    let s = statement;
    const skip = (n: number) => (s = s.slice(n).trimStart());
    const readNodes = () => {
      const ids: string[] = [];
      for (;;) {
        const id = ID.exec(s)?.[0];
        if (!id) throw new NotDrawn(statement);
        s = s.slice(id.length);
        const n = node(id);
        const named = /^@\{([^}]*)\}/.exec(s);
        const shape = named ? null : readShape(s.trimStart());
        if (named) {
          const name = /\bshape\s*:\s*"?([\w-]+)/.exec(named[1]!)?.[1];
          const label = /\blabel\s*:\s*(?:"([^"]*)"|([^,]+))/.exec(named[1]!);
          n.shape = NAMED_SHAPES[name ?? ""] ?? "rect";
          if (label) n.label = labelText(label[1] ?? label[2]!);
          n.described = true;
          skip(named[0].length);
        } else if (shape) {
          Object.assign(n, { shape: shape.shape, label: shape.label, described: true });
          s = s.trimStart();
          s = s.slice(shape.size);
        }
        const cls = /^:::([\w-]+)/.exec(s);
        if (cls) {
          addClass(id, cls[1]!);
          s = s.slice(cls[0].length);
        }
        ids.push(id);
        s = s.trimStart();
        if (!s.startsWith("&")) return ids;
        skip(1);
      }
    };
    let left = readNodes();
    while (s) {
      const link = readLink(s);
      if (!link) throw new NotDrawn(statement);
      skip(link.size);
      const right = readNodes();
      const { line, start, end, length, label } = link;
      for (const from of left) for (const to of right) graph.edges.push({ from, to, line, start, end, length, label });
      left = right;
    }
  };

  for (const s of all.slice(1)) {
    const word = /^[\w]+/.exec(s)?.[0];
    if (word === "subgraph" && /^subgraph(?:\s|$)/.test(s)) {
      const rest = s.slice(8).trim();
      const titled = /^([^\s["]+)\s*\[(.*)\]$/.exec(rest);
      const id = titled ? titled[1]! : labelText(rest) || `subgraph ${graph.groups.length + 1}`;
      if (graph.groups.some((g) => g.id === id)) throw new NotDrawn(s);
      graph.groups.push({ id, title: titled ? labelText(titled[2]!) : labelText(rest), parent: open.at(-1) ?? null });
      open.push(id);
    } else if (s === "end") {
      if (!open.pop()) throw new NotDrawn(s);
    } else if (/^direction\s+(?:TB|TD|BT|LR|RL)$/.test(s)) {
      const direction = parseDirection(s.split(/\s+/)[1]);
      (graph.groups.find((g) => g.id === open.at(-1)) ?? graph).direction = direction;
    } else if (/^classDef\s/.test(s)) {
      const m = /^classDef\s+(\S+)\s+(.*)$/.exec(s);
      if (!m) throw new NotDrawn(s);
      for (const name of m[1]!.split(",")) classes.set(name, parseStyle(m[2]!));
    } else if (/^class\s/.test(s)) {
      const m = /^class\s+(\S(?:.*\S)?)\s+([\w-]+)$/.exec(s);
      if (!m) throw new NotDrawn(s);
      for (const id of m[1]!.split(",")) addClass(id.trim(), m[2]!);
    } else if (/^style\s/.test(s)) {
      const m = /^style\s+(\S+)\s+(.*)$/.exec(s);
      if (!m) throw new NotDrawn(s);
      styleOf.set(m[1]!, parseStyle(m[2]!));
    } else if (/^linkStyle\s/.test(s)) {
      const m = /^linkStyle\s+(default|\d+(?:\s*,\s*\d+)*)\s+(.*)$/.exec(s);
      if (!m) throw new NotDrawn(s);
      const { stroke } = parseStyle(m[2]!);
      for (const n of m[1]!.split(",")) if (stroke) linkColors.set(n === "default" ? -1 : Number(n), stroke);
    } else if (!/^(?:click|accTitle|accDescr)[\s:]/.test(s)) {
      chain(s);
    }
  }
  if (open.length) throw new NotDrawn("subgraph without end");
  graph.edges.forEach((e, i) => {
    const color = linkColors.get(i) ?? linkColors.get(-1);
    // Chosen for another theme: mixed with the colour of the text, a line can be seen in all of them.
    if (color) e.color = `color-mix(in srgb, ${color} 55%, var(--foreground))`;
  });

  // A subgraph used as the end of a link is not a node; an empty one is drawn as a node.
  for (const g of [...graph.groups]) {
    const same = nodes.get(g.id);
    if (same?.described) throw new NotDrawn(g.id);
    nodes.delete(g.id);
  }
  for (let again = true; again; ) {
    again = false;
    for (const g of [...graph.groups]) {
      if (graph.groups.some((c) => c.parent === g.id) || [...nodes.values()].some((n) => n.group === g.id)) continue;
      graph.groups = graph.groups.filter((x) => x !== g);
      nodes.set(g.id, { id: g.id, label: g.title, shape: "rect", group: g.parent, described: true });
      again = true;
    }
  }
  for (const { described: _, ...n } of nodes.values()) {
    const style = mixStyles(classes, classOf.get(n.id), styleOf.get(n.id));
    graph.nodes.push(style ? { ...n, style } : n);
  }
  return graph;
}
