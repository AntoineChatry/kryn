import { parseDirection } from "./flow";
import { type Graph, type GraphNode, labelText, NotDrawn, sourceLines, type Tip } from "./graph";

const NAME = "`[^`]+`|[\\p{L}\\p{N}_][\\p{L}\\p{N}_.-]*(?:~[^\\s\"]+~)?";
const RELATION = new RegExp(
  `^(${NAME})\\s*("[^"]*")?\\s*(<\\||\\*|o|<|\\(\\))?(--|\\.\\.)(\\|>|\\*|o|>|\\(\\))?\\s*("[^"]*")?\\s*(${NAME})\\s*(?::\\s*(.*))?$`,
  "u",
);
const DECLARED = new RegExp(`^class\\s+(${NAME})\\s*(?:\\["?([^\\]"]*)"?\\])?\\s*(?::::[\\w-]+)?\\s*(\\{\\s*(\\})?)?$`, "u");
const MEMBER = new RegExp(`^(${NAME})\\s*:\\s*(.+)$`, "u");

const TIPS: Record<string, Tip> = {
  "<|": "triangle", "|>": "triangle", "*": "diamond", o: "diamondHollow", "<": "open", ">": "open", "()": "ring",
};

/** `List~Map~K,V~~` is written `List<Map<K,V>>`: "~" opens between two letters, and closes otherwise. */
export function generics(s: string): string {
  let depth = 0;
  const out = s.replace(/~/g, (_, at: number) => {
    if (/[\p{L}\p{N}_]/u.test(s[at - 1] ?? "") && /[\p{L}\p{N}_]/u.test(s[at + 1] ?? "")) {
      depth++;
      return "<";
    }
    return depth > 0 && depth-- ? ">" : "~";
  });
  return depth === 0 ? out : s;
}

export function parseClasses(code: string): Graph {
  const lines = sourceLines(code).map((l) => l.trim().replace(/;$/, "")).filter(Boolean);
  if (!/^classDiagram(?:-v2)?$/.test(lines[0] ?? "")) throw new NotDrawn("not a class diagram");

  const graph: Graph = { direction: "TB", nodes: [], edges: [], groups: [] };
  const classes = new Map<string, GraphNode>();
  let namespace: string | null = null;
  let body: GraphNode | null = null;
  let notes = 0;

  const get = (raw: string): GraphNode => {
    const name = raw.replace(/`/g, "");
    const id = name.replace(/~.*$/, "");
    let n = classes.get(id);
    if (!n) {
      n = { id, label: id, shape: "class", group: namespace, sections: [[], []] };
      classes.set(id, n);
      graph.nodes.push(n);
    }
    if (name !== id) n.label = generics(name);
    return n;
  };
  const member = (n: GraphNode, raw: string) => {
    const stereotype = /^<<(.+)>>$/.exec(raw);
    if (stereotype) n.stereotype = stereotype[1]!.trim();
    // "$" and "*" at the end only say static and abstract.
    else n.sections![raw.includes("(") ? 1 : 0]!.push(generics(labelText(raw)).replace(/[$*]$/, ""));
  };
  const note = (text: string, of: string | null) => {
    const id = `note ${++notes}`;
    graph.nodes.push({ id, label: labelText(text), shape: "note", group: null });
    if (of) graph.edges.push({ from: id, to: get(of).id, label: "", line: "dotted", start: "none", end: "none", length: 1 });
  };

  for (const s of lines.slice(1)) {
    if (body) {
      if (s === "}") body = null;
      else member(body, s);
      continue;
    }
    let m: RegExpExecArray | null;
    if (s === "}" && namespace) namespace = null;
    else if ((m = /^direction\s+(TB|TD|BT|LR|RL)$/.exec(s))) graph.direction = parseDirection(m[1]);
    else if ((m = /^namespace\s+([^\s{]+)\s*\{$/.exec(s)) && !namespace) {
      namespace = `namespace ${m[1]}`;
      if (!graph.groups.some((g) => g.id === namespace)) graph.groups.push({ id: namespace, title: m[1]!, parent: null });
    } else if ((m = DECLARED.exec(s))) {
      const n = get(m[1]!);
      n.group ??= namespace;
      if (m[2]) n.label = labelText(m[2]);
      if (m[3] && !m[4]) body = n;
    } else if ((m = /^class\s+([^\s{]+)\s*\{(.+)\}$/.exec(s))) {
      const n = get(m[1]!);
      m[2]!.split(";").map((x) => x.trim()).filter(Boolean).forEach((x) => member(n, x));
    } else if ((m = /^<<(.+)>>\s+(\S+)$/.exec(s))) get(m[2]!).stereotype = m[1]!.trim();
    else if ((m = /^note\s+(?:for\s+(\S+)\s+)?("[^"]*")$/.exec(s))) note(m[2]!, m[1] ?? null);
    else if ((m = RELATION.exec(s))) {
      const from = get(m[1]!).id;
      const to = get(m[7]!).id;
      graph.edges.push({
        from,
        to,
        label: generics(labelText(m[8] ?? "")),
        line: m[4] === ".." ? "dotted" : "solid",
        start: TIPS[m[3] ?? ""] ?? "none",
        end: TIPS[m[5] ?? ""] ?? "none",
        length: 1,
        startLabel: labelText(m[2] ?? ""),
        endLabel: labelText(m[6] ?? ""),
      });
    } else if (/^(?:classDef|cssClass|style|click|link|callback|accTitle|accDescr)[\s:]/.test(s)) continue;
    else if ((m = MEMBER.exec(s))) member(get(m[1]!), m[2]!);
    else throw new NotDrawn(s);
  }
  if (body || namespace) throw new NotDrawn("not closed");
  graph.groups = graph.groups.filter((g) => graph.nodes.some((n) => n.group === g.id));
  return graph;
}
