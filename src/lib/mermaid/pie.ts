import { labelText, NotDrawn, sourceLines } from "./graph";
import { LINE, type Measure, type PlacedText, wrap } from "./layout";

export interface Pie {
  title: string;
  showData: boolean;
  slices: { label: string; value: number; raw: string }[];
}

/** Six colours, each one twice: with more parts than that, a pie cannot be read. */
const MAX_SLICES = 12;

export function parsePie(code: string): Pie {
  const lines = sourceLines(code).map((l) => l.trim()).filter(Boolean);
  const head = /^pie(?:\s+(showData))?(?:\s+(.*))?$/.exec(lines[0] ?? "");
  if (!head) throw new NotDrawn("not a pie");
  const pie: Pie = { title: "", showData: !!head[1], slices: [] };
  for (const s of [...(head[2] ? [head[2]] : []), ...lines.slice(1)]) {
    let m: RegExpExecArray | null;
    if ((m = /^title\s+(.+)$/.exec(s))) pie.title = labelText(m[1]!);
    else if ((m = /^("[^"]*"|'[^']*')\s*:\s*(\d+(?:\.\d+)?)$/.exec(s))) {
      pie.slices.push({ label: labelText(m[1]!.slice(1, -1)), value: Number(m[2]), raw: m[2]! });
    } else if (!/^acc(?:Title|Descr)\s*:/.test(s)) throw new NotDrawn(s);
  }
  const total = pie.slices.reduce((sum, x) => sum + x.value, 0);
  if (!(total > 0) || !Number.isFinite(total)) throw new NotDrawn("nothing to share");
  if (pie.slices.length > MAX_SLICES) throw new NotDrawn("too large");
  return pie;
}

export interface PieLayout {
  width: number;
  height: number;
  title: PlacedText | null;
  slices: {
    path: string;
    /** Beside the slice: its number and its share. Null if there is no room. */
    mark: PlacedText | null;
    hint: string;
    row: { y: number; h: number; lines: string[]; value: string; share: string };
  }[];
  /** Left of the squares and of the texts, right of the values and of the shares. */
  columns: { square: number; text: number; value: number; share: number };
}

const R = 105;

export function layoutPie(pie: Pie, measure: Measure): PieLayout {
  const total = pie.slices.reduce((sum, s) => sum + s.value, 0);
  const title = pie.title ? wrap(pie.title, measure, 420) : [];
  const top = title.length ? title.length * LINE + 18 : 8;
  const rows = pie.slices.map((s, i) => {
    const part = (s.value / total) * 100;
    const share = part > 0 && part < 0.1 ? "<0.1%" : `${Math.round(part * 10) / 10}%`;
    const lines = wrap(`${i + 1}. ${s.label}`, measure, 240);
    return { lines, h: lines.length * LINE + 6, value: pie.showData ? s.raw : "", share, y: 0 };
  });
  const wide = (list: string[]) => Math.max(0, ...list.map((l) => measure(l)));
  const around = 21 + wide(rows.map((r, i) => `${i + 1}: ${r.share}`));
  const square = 2 * (R + around) + 12;
  const text = square + 20;
  const value = text + wide(rows.flatMap((r) => r.lines)) + (pie.showData ? 20 + wide(rows.map((r) => r.value)) : 0);
  const share = value + 20 + wide(rows.map((r) => r.share));

  const legend = rows.reduce((sum, r) => sum + r.h, 0);
  const inner = Math.max(2 * (R + 26), legend);
  const [cx, cy] = [R + around, top + inner / 2];
  let y = cy - legend / 2;
  for (const r of rows) {
    r.y = y + r.h / 2;
    y += r.h;
  }

  let sum = 0;
  const at = (part: number, r: number) => {
    const a = (part / total) * 2 * Math.PI;
    return { x: Math.round((cx + r * Math.sin(a)) * 100) / 100, y: Math.round((cy - r * Math.cos(a)) * 100) / 100 };
  };
  const marks: PlacedText[] = [];
  const free = (m: PlacedText) => marks.every((o) => Math.abs(o.x - m.x) >= (o.w + m.w) / 2 + 4 || Math.abs(o.y - m.y) >= LINE - 2);
  const slices = pie.slices.map((s, i) => {
    const [a, b] = [at(sum, R), at(sum + s.value, R)];
    const side = at(sum + s.value / 2, 1);
    const line = `${i + 1}: ${rows[i]!.share}`;
    const w = measure(line);
    const place = at(sum + s.value / 2, R + 17);
    const mark = { x: place.x + (side.x - cx) * (w / 2 - 6), y: place.y, w, lines: [line] };
    const all = s.value === total;
    const path = all
      ? `M${cx} ${cy - R}A${R} ${R} 0 1 1 ${cx} ${cy + R}A${R} ${R} 0 1 1 ${cx} ${cy - R}Z`
      : `M${cx} ${cy}L${a.x} ${a.y}A${R} ${R} 0 ${s.value * 2 > total ? 1 : 0} 1 ${b.x} ${b.y}Z`;
    sum += s.value;
    const shown = s.value > 0 && free(mark);
    if (shown) marks.push(mark);
    return { path: s.value > 0 ? path : "", mark: shown ? mark : null, hint: `${s.label}: ${s.raw} (${rows[i]!.share})`, row: rows[i]! };
  });
  const titleWidth = Math.max(0, ...title.map((l) => measure(l, true)));
  const width = Math.ceil(Math.max(share + 10, titleWidth + 16));
  return {
    width,
    height: Math.ceil(top + inner + 8),
    title: title.length ? { x: width / 2, y: 8 + (title.length * LINE) / 2, w: titleWidth, lines: title } : null,
    slices,
    columns: { square, text, value, share },
  };
}
