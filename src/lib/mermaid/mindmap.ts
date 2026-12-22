import { type GraphNode, labelText, NotDrawn, type Shape, sourceLines } from "./graph";
import { fromCorner, type Layout, type Measure, type PlacedEdge, type PlacedNode, sizeOf, wrap } from "./layout";

export interface Branch {
  label: string;
  shape: Shape;
  children: Branch[];
}

// The longest opening first. A cloud and an explosion are only other looks: drawn as the nearest shape there is.
const SHAPES: [open: string, close: string, shape: Shape][] = [
  ["((", "))", "circle"],
  ["))", "((", "hexagon"],
  ["{{", "}}", "hexagon"],
  ["(-", "-)", "stadium"],
  [")", "(", "stadium"],
  ["(", ")", "round"],
  ["[", "]", "rect"],
];
const MAX_NODES = 150;

/** Colours of the branches and of the slices, in an order where neighbours can be told apart by the colour-blind. */
export const HUES = [
  "var(--role-researcher)", "var(--role-debugger)", "var(--role-planner)", "var(--role-tester)", "var(--role-reviewer)", "var(--role-coder)",
];

function readBranch(s: string): Branch {
  const id = /^[^\s()[\]{}]*/.exec(s)![0];
  const rest = s.slice(id.length);
  for (const [open, close, shape] of rest ? SHAPES : []) {
    if (!rest.startsWith(open)) continue;
    const text = rest.slice(open.length, -close.length);
    const quoted = /^\s*"[^"]*"\s*$/.test(text);
    if (rest.length < open.length + close.length || !rest.endsWith(close) || (!quoted && /[()[\]{}]/.test(text))) throw new NotDrawn(s);
    return { label: labelText(text), shape, children: [] };
  }
  // "Storage (S3)": Mermaid would show "S3" alone, the whole text is what was meant.
  return { label: labelText(s), shape: "round", children: [] };
}

export function parseMindmap(code: string): Branch {
  const lines = sourceLines(code).map((l) => l.replace(/\s%%.*$/, "").trimEnd()).filter(Boolean);
  if (lines[0]?.trim() !== "mindmap") throw new NotDrawn("not a mindmap");
  let root: Branch | null = null;
  let count = 0;
  /** From the root to the last line, with their indents. */
  let path: { indent: number; branch: Branch }[] = [];
  for (const line of lines.slice(1)) {
    const s = line.trim();
    if (/^(?:::icon\([^)]*\)|:::[\w\s-]+)$/.test(s) && root) continue;
    if (s.startsWith("::")) throw new NotDrawn(s);
    const indent = line.length - line.trimStart().length;
    const branch = readBranch(s);
    path = path.filter((p) => p.indent < indent);
    const parent = path.at(-1)?.branch;
    if (parent) parent.children.push(branch);
    else if (root) throw new NotDrawn("two roots");
    else root = branch;
    path.push({ indent, branch });
    if (++count > MAX_NODES) throw new NotDrawn("too large");
  }
  if (!root) throw new NotDrawn("empty");
  return root;
}

const ACROSS = 46;
const BETWEEN = 12;

export function layoutMindmap(root: Branch, measure: Measure): Layout {
  interface Sized { branch: Branch; node: GraphNode; lines: string[]; w: number; h: number; tall: number; children: Sized[] }
  let count = 0;
  const size = (branch: Branch, hue: string | null): Sized => {
    const style = hue
      ? { fill: `color-mix(in srgb, ${hue} 16%, var(--code))`, stroke: hue }
      : { fill: "var(--primary)", stroke: "var(--primary)", color: "var(--primary-foreground)" };
    const node: GraphNode = { id: `${count++}`, label: branch.label, shape: branch.shape, group: null, style };
    const lines = wrap(branch.label, measure, 200);
    const children = branch.children.map((c, i) => size(c, hue ?? HUES[i % HUES.length]!));
    const box = sizeOf(node, lines, measure);
    const inner = children.reduce((sum, c) => sum + c.tall + BETWEEN, -BETWEEN);
    return { branch, node, lines, ...box, children, tall: Math.max(box.h, inner) };
  };
  const top = size(root, null);

  const nodes: PlacedNode[] = [];
  const edges: PlacedEdge[] = [];
  const put = (s: Sized, x: number, y: number) => nodes.push({ node: s.node, lines: s.lines, x, y, w: s.w, h: s.h });
  /** Each branch has a band of its own, so nothing can be on anything else. */
  const spread = (from: Sized, x: number, y: number, children: Sized[], side: 1 | -1) => {
    let v = y - children.reduce((sum, c) => sum + c.tall + BETWEEN, -BETWEEN) / 2;
    for (const c of children) {
      const [cx, cy] = [x + side * (from.w / 2 + ACROSS + c.w / 2), v + c.tall / 2];
      v += c.tall + BETWEEN;
      put(c, cx, cy);
      const [a, b] = [x + (side * from.w) / 2, cx - (side * c.w) / 2];
      const angle = side > 0 ? 0 : 180;
      edges.push({
        edge: { from: from.node.id, to: c.node.id, label: "", line: "solid", start: "none", end: "none", length: 1, color: c.node.style!.stroke },
        path: `M${a} ${y}C${(a + b) / 2} ${y} ${(a + b) / 2} ${cy} ${b} ${cy}`,
        start: { x: a, y, angle: 180 - angle },
        end: { x: b, y: cy, angle },
        label: null, startLabel: null, endLabel: null,
      });
      spread(c, cx, cy, c.children, side);
    }
  };
  put(top, 0, 0);
  // The first branches on the right, the others on the left, about as tall on both sides.
  const all = top.children.reduce((sum, c) => sum + c.tall, 0);
  let sum = 0;
  let cut = 0;
  while (cut < top.children.length && sum + top.children[cut]!.tall / 2 <= all / 2) sum += top.children[cut++]!.tall;
  cut = Math.max(cut, 1);
  spread(top, 0, 0, top.children.slice(0, cut), 1);
  spread(top, 0, 0, top.children.slice(cut), -1);
  return fromCorner({ width: 0, height: 0, nodes, groups: [], edges });
}
