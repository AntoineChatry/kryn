import { generics } from "./classes";
import { mixStyles, parseDirection, parseStyle } from "./flow";
import { type Graph, type GraphNode, labelText, NotDrawn, sourceLines, type Style, type Tip } from "./graph";

const ENTITY = '"[^"]+"|[\\p{L}\\p{N}_*-]+';
// Its spaces are inside: two `\\s*` in a row take a time that explodes with the number of spaces.
const CLASS = "(?:\\s*:::([\\w,-]+))?";
const DECLARED = new RegExp(`^(${ENTITY})(?:\\s*\\[\\s*(${ENTITY})\\s*\\])?${CLASS}\\s*(\\{.*)?$`, "u");
const WORDS = "only one|one or zero|one or more|one or many|one|zero or one|zero or more|zero or many|many\\([01]\\)|many|[01]\\+|1";
const RELATION = new RegExp(
  `^(${ENTITY})${CLASS}(?:\\s*(\\|o|\\|\\||\\}o|\\}\\|)|\\s+(${WORDS}))(?:\\s*(--|\\.\\.|\\.-|-\\.)\\s*|\\s+(to|optionally to)\\s+)` +
    `(?:(o\\||\\|\\||o\\{|\\|\\{)\\s*|(${WORDS})\\s+)(${ENTITY})${CLASS}\\s*(?::\\s*(.*))?$`,
  "iu",
);
const WORD = '(?!(?:PK|FK|UK)(?![\\p{L}\\p{N}_-]))[\\p{L}_*][^\\s{}"]*';
const ATTRIBUTE = new RegExp(
  `^(${WORD})[ \\t]+(${WORD})(?:[ \\t]+((?:PK|FK|UK)(?:[ \\t]*,[ \\t]*(?:PK|FK|UK))*)(?=\\s|"|$))?(?:[ \\t]*"([^"]*)")?(?:\\s+|$)`,
  "iu",
);

const MAX_ATTRIBUTES = 500;

function tipOf(raw: string): Tip {
  const s = raw.toLowerCase();
  if (s === "|o" || s === "o|" || s === "one or zero" || s === "zero or one") return "zeroOne";
  if (s === "||" || s === "one" || s === "only one" || s === "1") return "one";
  return /^(?:\}\||\|\{|one or|1\+|many\(1\))/.test(s) ? "oneMany" : "zeroMany";
}

export function parseEntities(code: string): Graph {
  const lines = sourceLines(code).map((l) => l.trim()).filter(Boolean);
  if (lines[0] !== "erDiagram") throw new NotDrawn("not an entity diagram");

  const graph: Graph = { direction: "TB", nodes: [], edges: [], groups: [] };
  const entities = new Map<string, GraphNode>();
  const classes = new Map<string, Style>();
  const classOf = new Map<string, string[]>();
  const styleOf = new Map<string, Style>();

  let count = 0;

  const bare = (raw: string) => raw.replace(/"/g, "");
  const addClasses = (id: string, names: string | undefined) => names && classOf.set(id, [...(classOf.get(id) ?? []), ...names.split(",")]);
  const get = (raw: string, names?: string): GraphNode => {
    const id = bare(raw);
    let n = entities.get(id);
    if (!n) {
      n = { id, label: labelText(id), shape: "entity", group: null, rows: [] };
      entities.set(id, n);
      graph.nodes.push(n);
    }
    addClasses(id, names);
    return n;
  };

  for (let i = 1; i < lines.length; i++) {
    const s = lines[i]!;
    let m: RegExpExecArray | null;
    if ((m = /^direction\s+(TB|TD|BT|LR|RL)$/.exec(s))) graph.direction = parseDirection(m[1]);
    else if ((m = /^classDef\s+([\w,-]+)\s+(.*)$/.exec(s))) for (const name of m[1]!.split(",")) classes.set(name, parseStyle(m[2]!));
    else if ((m = /^style\s+(\S+)\s+(.*)$/.exec(s))) for (const id of m[1]!.split(",")) styleOf.set(id, parseStyle(m[2]!));
    else if ((m = /^class\s+(\S+)\s+([\w,-]+)$/.exec(s))) for (const id of m[1]!.split(",")) addClasses(id, m[2]);
    else if (/^acc(?:Title|Descr)\s*:/.test(s)) continue;
    else if ((m = RELATION.exec(s))) {
      const from = get(m[1]!, m[2]).id;
      const to = get(m[9]!, m[10]).id;
      graph.edges.push({
        from,
        to,
        label: labelText(m[11] ?? ""),
        line: m[5] === "--" || m[6]?.toLowerCase() === "to" ? "solid" : "dotted",
        start: tipOf(m[3] ?? m[4]!),
        end: tipOf(m[7] ?? m[8]!),
        length: 1,
      });
    } else if ((m = DECLARED.exec(s))) {
      const n = get(m[1]!, m[3]);
      if (m[2]) n.label = labelText(bare(m[2]));
      if (!m[4]) continue;
      let body = m[4].slice(1);
      const closed = (line: string) => line.replace(/"[^"]*"/g, "").includes("}");
      for (let line = body; !closed(line) && ++i < lines.length; body += `\n${line}`) line = lines[i]!;
      body = body.trim();
      if (!body.endsWith("}")) throw new NotDrawn(s);
      body = body.slice(0, -1).trim();
      while (body) {
        const a = ATTRIBUTE.exec(body);
        if (!a) throw new NotDrawn(body);
        const keys = a[3]?.toUpperCase().replace(/\s*,\s*/g, ", ") ?? "";
        if (++count > MAX_ATTRIBUTES) throw new NotDrawn("too large");
        n.rows!.push([generics(a[1]!), generics(a[2]!), keys, labelText(a[4] ?? "")]);
        body = body.slice(a[0].length);
      }
    } else throw new NotDrawn(s);
  }
  for (const n of graph.nodes) {
    const style = mixStyles(classes, classOf.get(n.id), styleOf.get(n.id));
    if (style) n.style = style;
  }
  return graph;
}
