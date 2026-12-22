// What the diagrams made of boxes have in common: boxes, links and frames.

export type Direction = "TB" | "BT" | "LR" | "RL";

export type Shape =
  | "rect" | "round" | "stadium" | "subroutine" | "cylinder" | "circle" | "doublecircle" | "diamond" | "hexagon"
  | "leanRight" | "leanLeft" | "trapezoid" | "trapezoidAlt" | "flag" | "note" | "class" | "entity" | "startcircle"
  | "endcircle" | "bar" | "frame";

export type Tip =
  | "none" | "arrow" | "open" | "cross" | "circle" | "ring" | "triangle" | "diamond" | "diamondHollow"
  | "one" | "zeroOne" | "oneMany" | "zeroMany";

export interface Style {
  fill?: string;
  stroke?: string;
  color?: string;
}

export interface GraphNode {
  id: string;
  label: string;
  shape: Shape;
  group: string | null;
  style?: Style;
  /** Class diagrams: what is above the name, then the attributes and the methods. */
  stereotype?: string;
  sections?: string[][];
  /** Entities: type, name, keys and comment of each attribute. */
  rows?: string[][];
  /** A frame laid out on its own is one box for the diagram around it. */
  size?: { w: number; h: number };
}

export interface GraphEdge {
  from: string;
  to: string;
  label: string;
  line: "solid" | "dotted" | "thick" | "hidden";
  start: Tip;
  end: Tip;
  /** Least number of ranks between both ends. */
  length: number;
  startLabel?: string;
  endLabel?: string;
  color?: string;
}

export interface GraphGroup {
  id: string;
  title: string;
  parent: string | null;
  direction?: Direction;
  dashed?: boolean;
}

export interface Graph {
  direction: Direction;
  nodes: GraphNode[];
  /** An end can be the id of a group. */
  edges: GraphEdge[];
  groups: GraphGroup[];
}

/** The text is not one of the diagrams drawn here: the caller shows its code. */
export class NotDrawn extends Error {}

const ENTITIES: Record<string, string> = { quot: '"', amp: "&", lt: "<", gt: ">", nbsp: " ", apos: "'" };

/** Text of a label: line breaks, entities, no quotes and no formatting. */
export function labelText(raw: string): string {
  let s = raw.trim();
  if (s.length > 1 && s.startsWith('"') && s.endsWith('"')) s = s.slice(1, -1).trim();
  if (s.length > 1 && s.startsWith("`") && s.endsWith("`")) s = s.slice(1, -1).replace(/\*\*|__/g, "");
  return s
    .replace(/<br\s*\/?>|\\n/gi, "\n")
    .replace(/<\/?(?:b|i|u|em|strong|small|sub|sup|code|span|div|p)(?:\s[^<>]*)?>/gi, "")
    .replace(/[#&](#?\w+);/g, (all, name: string) => {
      const code = /^#?(\d+)$/.exec(name)?.[1];
      if (code) return Number(code) <= 0x10ffff ? String.fromCodePoint(Number(code)) : all;
      return ENTITIES[name] ?? all;
    })
    .split("\n")
    .map((l) => l.trim())
    .join("\n")
    .trim();
}

/** Lines of a diagram without its front matter, its directives and its comments. */
export function sourceLines(code: string): string[] {
  return code
    .replace(/^\s*---\r?\n[\s\S]*?\n---[ \t]*(?:\r?\n|$)/, "")
    .replace(/%%\{[\s\S]*?\}%%/g, "")
    .split(/\r?\n/)
    .filter((l) => !/^\s*%%/.test(l));
}
