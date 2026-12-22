import { mixStyles, NAME, parseDirection, parseStyle } from "./flow";
import { type Graph, type GraphGroup, labelText, NotDrawn, type Shape, sourceLines, type Style } from "./graph";

const STATE = `(\\[\\*\\]|${NAME})(?:\\s*:::([\\w-]+))?`;
const TRANSITION = new RegExp(`^${STATE}\\s*-->\\s*${STATE}\\s*(?::\\s*(.*))?$`, "u");
const DESCRIBED = new RegExp(`^(${NAME})(?::::([\\w-]+))?\\s*(?::\\s*(.+))?$`, "u");
const DECLARED = new RegExp(`^state\\s+(?:"([^"]*)"\\s+as\\s+)?(${NAME})\\s*(\\{\\s*(\\})?)?$`, "u");
const SPECIAL = new RegExp(`^state\\s+(${NAME})\\s*(?:<<|\\[\\[)(fork|join|choice)(?:>>|\\]\\])$`, "u");
const NOTE = new RegExp(`^note\\s+(?:left|right)\\s+of\\s+(${NAME})\\s*(?::\\s*(.+))?$`, "iu");

export function parseStates(code: string): Graph {
  const lines = sourceLines(code).map((l) => l.replace(/\s%%.*$/, "").trim().replace(/;$/, "")).filter(Boolean);
  if (!/^stateDiagram(?:-v2)?$/.test(lines[0] ?? "")) throw new NotDrawn("not a state diagram");

  const graph: Graph = { direction: "TB", nodes: [], edges: [], groups: [] };
  const shapes = new Map<string, Shape>();
  const texts = new Map<string, string[]>();
  /** What holds each state: a composite one, or one of its parts that run side by side. */
  const home = new Map<string, string | null>();
  const boxes = new Map<string, Pick<GraphGroup, "direction" | "dashed">>();
  const classes = new Map<string, Style>();
  const classOf = new Map<string, string[]>();
  const styleOf = new Map<string, Style>();
  const open: { state: string; part: string; count: number }[] = [];
  const here = () => open.at(-1)?.part ?? null;
  let notes = 0;

  const put = (id: string, shape: Shape = "round") => {
    const now = home.get(id) ?? null;
    // Named in a composite state, a state is inside it, even if the lines around it name it too.
    if (now !== null && here() !== null && now !== here()) throw new NotDrawn(`${id} is in two states`);
    home.set(id, now ?? here());
    if (!shapes.has(id) || shape !== "round") shapes.set(id, shape);
    return id;
  };
  const addClass = (id: string, name: string | undefined) => name && classOf.set(id, [...(classOf.get(id) ?? []), name]);
  const describe = (id: string, text: string) => texts.set(id, [...(texts.get(id) ?? []), labelText(text)]);
  const end = (name: string, cls: string | undefined, start: boolean) => {
    if (name !== "[*]") {
      addClass(name, cls);
      return put(name);
    }
    return put(`${here() ?? ""}\n${start ? "start" : "end"}`, start ? "startcircle" : "endcircle");
  };
  const note = (of: string, text: string) => {
    const id = `note ${++notes}`;
    put(of);
    shapes.set(id, "note");
    texts.set(id, [labelText(text)]);
    graph.edges.push({ from: id, to: of, label: "", line: "dotted", start: "none", end: "none", length: 1 });
  };

  for (let i = 1; i < lines.length; i++) {
    const s = lines[i]!;
    let m: RegExpExecArray | null;
    if ((m = TRANSITION.exec(s))) {
      const from = end(m[1]!, m[2], true);
      const to = end(m[3]!, m[4], false);
      graph.edges.push({ from, to, label: labelText(m[5] ?? ""), line: "solid", start: "none", end: "arrow", length: 1 });
    } else if (s === "}") {
      if (!open.pop()) throw new NotDrawn(s);
    } else if (s === "--") {
      const top = open.at(-1);
      if (!top) throw new NotDrawn(s);
      if (top.count === 0) {
        // The first part is known as one only now.
        const first = `${top.state}\n1`;
        for (const [id, h] of home) if (h === top.state) home.set(id, first);
        home.set(first, top.state);
        boxes.set(first, { dashed: true });
        top.count = 1;
      }
      top.part = `${top.state}\n${++top.count}`;
      home.set(top.part, top.state);
      boxes.set(top.part, { dashed: true });
    } else if ((m = /^direction\s+(TB|TD|BT|LR|RL)$/.exec(s))) {
      const box = boxes.get(here() ?? "");
      if (box) box.direction = parseDirection(m[1]);
      else graph.direction = parseDirection(m[1]);
    } else if ((m = SPECIAL.exec(s))) put(m[1]!, m[2] === "choice" ? "diamond" : "bar");
    else if ((m = DECLARED.exec(s))) {
      const id = put(m[2]!);
      if (m[1]) describe(id, m[1]);
      if (m[3]) {
        if (boxes.has(id)) throw new NotDrawn(s);
        boxes.set(id, {});
        if (!m[4]) open.push({ state: id, part: id, count: 0 });
      }
    } else if ((m = NOTE.exec(s))) {
      if (m[2]) note(m[1]!, m[2]);
      else {
        const last = lines.findIndex((l, k) => k > i && /^end note$/i.test(l));
        if (last < 0) throw new NotDrawn(s);
        note(m[1]!, lines.slice(i + 1, last).join("\n"));
        i = last;
      }
    } else if ((m = /^classDef\s+([\w,-]+)\s+(.*)$/.exec(s))) {
      for (const name of m[1]!.split(",")) classes.set(name, parseStyle(m[2]!));
    } else if ((m = /^class\s+(\S(?:.*\S)?)\s+([\w-]+)$/.exec(s))) for (const id of m[1]!.split(",")) addClass(id.trim(), m[2]);
    else if ((m = /^style\s+(\S+)\s+(.*)$/.exec(s))) for (const id of m[1]!.split(",")) styleOf.set(id, parseStyle(m[2]!));
    else if (/^(?:hide empty description$|scale\s+\d+\s+width$|click\s|accTitle\s*:|accDescr\s*:)/.test(s)) continue;
    else if ((m = DESCRIBED.exec(s))) {
      addClass(put(m[1]!), m[2]);
      if (m[3]) describe(m[1]!, m[3]);
    } else throw new NotDrawn(s);
  }
  if (open.length) throw new NotDrawn("state without }");

  for (const id of home.keys()) {
    const seen = new Set<string>();
    for (let g: string | null = id; g !== null; g = home.get(g) ?? null) {
      if (seen.has(g)) throw new NotDrawn(`${g} is in itself`);
      seen.add(g);
    }
  }
  // A composite state with nothing in it is a plain one, an empty part is nothing.
  for (let again = true; again; ) {
    again = false;
    const full = new Set(home.values());
    for (const [id, { dashed }] of boxes) {
      if (full.has(id)) continue;
      boxes.delete(id);
      if (dashed) home.delete(id);
      again = true;
    }
  }
  for (const e of graph.edges) if (shapes.get(e.from) === "note") home.set(e.from, home.get(e.to) ?? null);

  for (const [id, parent] of home) {
    const box = boxes.get(id);
    const text = texts.get(id)?.join("\n");
    if (box) {
      graph.groups.push({ id, title: box.dashed ? "" : (text ?? id).replace(/\n/g, " "), parent, ...box });
      continue;
    }
    const shape = shapes.get(id)!;
    // Mermaid writes nothing in these either.
    const bare = shape !== "round" && shape !== "note";
    const style = bare ? undefined : mixStyles(classes, classOf.get(id), styleOf.get(id));
    graph.nodes.push({ id, label: bare ? "" : (text ?? id), shape, group: parent, ...(style && { style }) });
  }
  return graph;
}
