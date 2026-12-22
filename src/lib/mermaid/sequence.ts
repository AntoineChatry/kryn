import { labelText, NotDrawn, sourceLines } from "./graph";
import { type Box, LINE, type Measure, type PlacedText, wrap } from "./layout";

export type Head = "none" | "arrow" | "open" | "cross";

export interface Participant {
  id: string;
  label: string;
  actor: boolean;
}

export type SequenceEvent =
  | { kind: "message"; from: string; to: string; text: string; dotted: boolean; head: Head; both: boolean }
  | { kind: "activate" | "deactivate"; id: string }
  | { kind: "note"; side: "left" | "right" | "over"; ids: string[]; text: string }
  | { kind: "open"; word: string; text: string }
  | { kind: "part"; word: string; text: string }
  | { kind: "close" };

export interface Sequence {
  title: string;
  numbered: boolean;
  participants: Participant[];
  events: SequenceEvent[];
}

// No two parts in a row that both take spaces: a long run of them would be cut in all possible ways.
const MESSAGE = /^([^:\s](?:[^:]*?[^:\s])??)\s*(<<-->>|<<->>|-->>|->>|--x|-x|--\)|-\)|-->(?!>)|->(?!>))(?:\s*([+-]))?\s*([^:\s](?:[^:]*[^:\s])?)\s*(?::\s*(.*))?$/;
const HEADS: Record<string, Head> = { ">>": "arrow", x: "cross", ")": "open" };
/** Parts that a block can have, by its first word. */
const PARTS: Record<string, string | null> = { loop: null, opt: null, break: null, rect: null, alt: "else", par: "and", critical: "option" };

export function parseSequence(code: string): Sequence {
  const lines = sourceLines(code).map((l) => l.trim().replace(/;$/, "")).filter(Boolean);
  if (lines[0] !== "sequenceDiagram") throw new NotDrawn("not a sequence");
  const seq: Sequence = { title: "", numbered: false, participants: [], events: [] };
  const blocks: string[] = [];
  const known = (raw: string) => {
    const id = raw.trim();
    if (!seq.participants.some((p) => p.id === id)) seq.participants.push({ id, label: labelText(id), actor: false });
    return id;
  };

  for (const s of lines.slice(1)) {
    let m: RegExpExecArray | null;
    if ((m = /^(participant|actor)\s+(.+?)(?:\s+as\s+(.+))?$/.exec(s))) {
      const id = known(m[2]!);
      const p = seq.participants.find((x) => x.id === id)!;
      p.actor = m[1] === "actor";
      if (m[3]) p.label = labelText(m[3]);
    } else if (/^autonumber$/.test(s)) seq.numbered = true;
    else if ((m = /^title\s*:?\s*(.+)$/.exec(s))) seq.title = labelText(m[1]!);
    else if ((m = /^(activate|deactivate)\s+(.+)$/.exec(s))) {
      seq.events.push({ kind: m[1] as "activate" | "deactivate", id: known(m[2]!) });
    } else if ((m = /^note\s+(left of|right of|over)\s+([^:\s](?:[^:]*[^:\s])?)\s*:\s*(.+)$/i.exec(s))) {
      const side = m[1]!.toLowerCase().split(" ")[0] as "left" | "right" | "over";
      seq.events.push({ kind: "note", side, ids: m[2]!.split(",").map(known), text: labelText(m[3]!) });
    } else if (s === "end") {
      if (!blocks.pop()) throw new NotDrawn(s);
      seq.events.push({ kind: "close" });
    } else if ((m = /^(loop|opt|break|rect|alt|par|critical)(?:\s+(.*))?$/.exec(s))) {
      blocks.push(m[1]!);
      // The colour of a "rect" is made for another theme: only its frame is drawn.
      seq.events.push({ kind: "open", word: m[1] === "rect" ? "" : m[1]!, text: m[1] === "rect" ? "" : labelText(m[2] ?? "") });
    } else if ((m = /^(else|and|option)(?:\s+(.*))?$/.exec(s))) {
      if (PARTS[blocks.at(-1) ?? ""] !== m[1]) throw new NotDrawn(s);
      seq.events.push({ kind: "part", word: m[1]!, text: labelText(m[2] ?? "") });
    } else if (/^(?:links?|accTitle|accDescr)[\s:]/.test(s)) continue;
    else if ((m = MESSAGE.exec(s))) {
      const [from, to, arrow] = [known(m[1]!), known(m[4]!), m[2]!];
      const head = HEADS[arrow.replace(/^(?:<<)?-+/, "")] ?? "none";
      seq.events.push({ kind: "message", from, to, text: labelText(m[5] ?? ""), dotted: arrow.includes("--"), head, both: arrow.startsWith("<<") });
      if (m[3] === "+") seq.events.push({ kind: "activate", id: to });
      if (m[3] === "-") seq.events.push({ kind: "deactivate", id: from });
    } else throw new NotDrawn(s);
  }
  if (blocks.length) throw new NotDrawn("block without end");
  if (seq.participants.length === 0) throw new NotDrawn("empty");
  if (seq.participants.length > 30 || seq.events.length > 500) throw new NotDrawn("too large");
  return seq;
}

export interface SequenceLayout {
  width: number;
  height: number;
  title: PlacedText | null;
  heads: (Box & { participant: Participant; lines: string[] })[];
  bars: Box[];
  notes: (Box & { lines: string[] })[];
  frames: (Box & { word: string; text: string; parts: { y: number; text: string }[] })[];
  messages: { path: string; end: { x: number; y: number; angle: number }; start: { x: number; y: number; angle: number }; dotted: boolean; head: Head; both: boolean; text: PlacedText; number: number | null }[];
}

const BAR = 10;
const SELF = 34;

export function layoutSequence(seq: Sequence, measure: Measure): SequenceLayout {
  const index = new Map(seq.participants.map((p, i) => [p.id, i]));
  const at = (id: string) => index.get(id)!;
  const cut = (text: string, max = 260) => (text ? wrap(text, measure, max) : []);
  const wide = (lines: string[]) => Math.max(0, ...lines.map((l) => measure(l)));

  // --- Columns: each one far enough from those before it for the texts in between.
  const labels = seq.participants.map((p) => cut(p.label, 160));
  const widths = labels.map((l) => Math.max(70, wide(l) + 24));
  const needs: { a: number; b: number; d: number }[] = [];
  let [roomLeft, roomRight] = [0, 0];
  const beside = (i: number, d: number, toRight: boolean) => {
    if (toRight && i + 1 < widths.length) needs.push({ a: i, b: i + 1, d: d + 12 });
    else if (!toRight && i > 0) needs.push({ a: i - 1, b: i, d: d + 12 });
    else if (toRight) roomRight = Math.max(roomRight, d);
    else roomLeft = Math.max(roomLeft, d);
  };
  for (const e of seq.events) {
    if (e.kind === "message") {
      const [a, b] = [at(e.from), at(e.to)].sort((p, q) => p - q) as [number, number];
      const w = wide(cut(e.text)) + (seq.numbered ? 22 : 0);
      if (a === b) beside(a, Math.max(SELF, w) + 14, true);
      else needs.push({ a, b, d: w + 36 });
    } else if (e.kind === "note") {
      const list = e.ids.map(at);
      const w = wide(cut(e.text, 200)) + 20;
      if (e.side !== "over") beside(list[0]!, w + 12, e.side === "right");
      else {
        beside(Math.min(...list), w / 2, false);
        beside(Math.max(...list), w / 2, true);
      }
    }
  }
  const x: number[] = [];
  widths.forEach((w, i) => {
    const near = i === 0 ? Math.max(w / 2, roomLeft) : x[i - 1]! + (widths[i - 1]! + w) / 2 + 28;
    x.push(Math.max(near, ...needs.filter((n) => n.b === i).map((n) => x[n.a]! + n.d)));
  });

  // --- From top to bottom
  const out: SequenceLayout = { width: 0, height: 0, title: null, heads: [], bars: [], notes: [], frames: [], messages: [] };
  let y = 0;
  if (seq.title) {
    const lines = cut(seq.title, 400);
    out.title = { x: (x[0]! + x.at(-1)!) / 2, y: (lines.length * LINE) / 2, w: wide(lines), lines };
    y += lines.length * LINE + 10;
  }
  const headHeight = Math.max(...labels.map((l, i) => l.length * LINE + (seq.participants[i]!.actor ? 40 : 16)));
  seq.participants.forEach((participant, i) => {
    out.heads.push({ participant, lines: labels[i]!, x: x[i]! - widths[i]! / 2, y, w: widths[i]!, h: headHeight });
  });
  y += headHeight + 14;

  const active = seq.participants.map(() => [] as number[]);
  const open: { frame: SequenceLayout["frames"][number]; min: number; max: number }[] = [];
  const reach = (a: number, b: number) => {
    const block = open.at(-1);
    if (block) [block.min, block.max] = [Math.min(block.min, a), Math.max(block.max, b)];
  };
  const barAt = (i: number, level: number) => x[i]! + (level - 1) * 4;
  /** Where a message touches a life line: the side of its bar if it has one. */
  const touch = (i: number, side: 1 | -1) => (active[i]!.length ? barAt(i, active[i]!.length) + (side * BAR) / 2 : x[i]!);
  const stop = (i: number) => {
    const from = active[i]!.pop();
    if (from !== undefined) out.bars.push({ x: barAt(i, active[i]!.length + 1) - BAR / 2, y: from, w: BAR, h: Math.max(8, y - from) });
  };
  let lineY = y;
  let count = 0;

  seq.events.forEach((e, k) => {
    if (e.kind === "message") {
      const lines = cut(e.text);
      const [a, b] = [at(e.from), at(e.to)];
      const next = seq.events[k + 1];
      y += lines.length * LINE + 6;
      const middle = y - (lines.length * LINE) / 2 - 4;
      const w = wide(lines);
      const number = seq.numbered ? ++count : null;
      // The bar that this message opens starts here: the arrow stops at its side.
      const opens = next?.kind === "activate" && next.id === e.to ? 1 : 0;
      if (a === b) {
        const from = touch(a, 1);
        const to = active[a]!.length + opens ? barAt(a, active[a]!.length + opens) + BAR / 2 : x[a]!;
        out.messages.push({
          path: `M${from} ${y}H${x[a]! + SELF}V${y + 18}H${to + (e.head === "none" ? 0 : 6)}`,
          start: { x: from, y, angle: 180 },
          end: { x: to, y: y + 18, angle: 180 },
          dotted: e.dotted, head: e.head, both: e.both, number,
          text: { x: x[a]! + 12 + (seq.numbered ? 8 : 0) + w / 2, y: middle, w, lines },
        });
        reach(x[a]! - 14, x[a]! + Math.max(SELF, w + (seq.numbered ? 22 : 0)) + 14);
        y += 18;
      } else {
        const side = b > a ? 1 : -1;
        const from = touch(a, side);
        const level = active[b]!.length + opens;
        const to = level ? barAt(b, level) - (side * BAR) / 2 : x[b]!;
        out.messages.push({
          path: `M${from + (e.both ? side * 6 : 0)} ${y}H${to - (e.head === "none" ? 0 : side * 6)}`,
          start: { x: from, y, angle: side > 0 ? 180 : 0 },
          end: { x: to, y, angle: side > 0 ? 0 : 180 },
          dotted: e.dotted, head: e.head, both: e.both, number,
          text: { x: (from + to) / 2, y: middle, w, lines },
        });
        reach(Math.min(from, to) - 14, Math.max(from, to) + 14);
      }
      lineY = y;
      y += 14;
    } else if (e.kind === "activate") active[at(e.id)]!.push(lineY);
    else if (e.kind === "deactivate") {
      const now = y;
      y = lineY;
      stop(at(e.id));
      y = now;
    } else if (e.kind === "note") {
      const lines = cut(e.text, 200);
      const list = e.ids.map((id) => x[at(id)]!);
      const [min, max] = [Math.min(...list), Math.max(...list)];
      const w = Math.max(wide(lines) + 20, e.side === "over" ? max - min + 40 : 0);
      const left = e.side === "over" ? (min + max - w) / 2 : e.side === "right" ? max + 12 : min - 12 - w;
      out.notes.push({ x: left, y, w, h: lines.length * LINE + 10, lines });
      reach(left - 8, left + w + 8);
      y += lines.length * LINE + 22;
      lineY = y - 8;
    } else if (e.kind === "open") {
      const frame = { x: 0, y, w: 0, h: 0, word: e.word, text: e.text, parts: [] };
      out.frames.push(frame);
      open.push({ frame, min: Infinity, max: -Infinity });
      y += e.word ? LINE + 12 : 10;
    } else if (e.kind === "part") {
      open.at(-1)!.frame.parts.push({ y, text: e.text });
      y += LINE + 10;
    } else {
      const block = open.pop()!;
      const { frame } = block;
      if (block.min > block.max) [block.min, block.max] = [x[0]! - 14, x[0]! + 14];
      const text = Math.max(measure(frame.word, true) + 34 + measure(frame.text), ...frame.parts.map((p) => measure(p.text) + 20));
      frame.x = block.min;
      frame.w = Math.max(block.max - block.min, text);
      frame.h = y - frame.y;
      reach(frame.x - 8, frame.x + frame.w + 8);
      y += 12;
      lineY = y - 6;
    }
  });
  active.forEach((bars, i) => {
    while (bars.length) stop(i);
  });
  out.height = y + 8;

  // --- Everything from the corner (0, 0)
  const boxes = [...out.heads, ...out.notes, ...out.frames, { x: x.at(-1)!, w: roomRight }];
  if (out.title) boxes.push({ x: out.title.x - out.title.w / 2, w: out.title.w });
  const dx = 8 - Math.min(...boxes.map((b) => b.x));
  const shift = <T extends { x: number; y: number }>(o: T): T => ({ ...o, x: o.x + dx, y: o.y + 8 });
  out.width = Math.ceil(Math.max(...boxes.map((b) => b.x + b.w)) + dx + 8);
  out.height = Math.ceil(out.height + 8);
  return {
    ...out,
    title: out.title && shift(out.title),
    heads: out.heads.map(shift),
    bars: out.bars.map(shift),
    notes: out.notes.map(shift),
    frames: out.frames.map((fr) => ({ ...shift(fr), parts: fr.parts.map((p) => ({ ...p, y: p.y + 8 })) })),
    messages: out.messages.map((m) => ({
      ...m,
      start: shift(m.start),
      end: shift(m.end),
      text: shift(m.text),
      path: m.path
        .replace(/M(-?[\d.]+) (-?[\d.]+)/, (_, a: string, b: string) => `M${+a + dx} ${+b + 8}`)
        .replace(/H(-?[\d.]+)/g, (_, a: string) => `H${+a + dx}`)
        .replace(/V(-?[\d.]+)/g, (_, b: string) => `V${+b + 8}`),
    })),
  };
}
