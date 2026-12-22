import { labelText, NotDrawn, sourceLines } from "./graph";
import { LINE, type Measure, type PlacedText, wrap } from "./layout";

// All dates are in UTC: a plan has no time zone, and no day of it is an hour short.

export interface Task {
  id: string | null;
  name: string;
  section: number | null;
  tags: string[];
  start: number;
  end: number;
}
export interface Gantt {
  title: string;
  sections: string[];
  tasks: Task[];
  /** Only the hours are known, not the days. */
  hoursOnly: boolean;
}

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const UNITS: Record<string, number> = { ms: 1, s: 1000, m: MINUTE, h: 60 * MINUTE, d: DAY, w: 7 * DAY };
const FIELDS: Record<string, string> = { YYYY: "(?<Y>\\d{4})", MM: "(?<M>\\d\\d)", DD: "(?<D>\\d\\d)", HH: "(?<h>\\d\\d)", mm: "(?<m>\\d\\d)", ss: "(?<s>\\d\\d)" };

function dateReader(format: string): (s: string) => number | null {
  const parts = format.match(/YYYY|MM|DD|HH|mm|ss|[-/. :T]/g) ?? [];
  const fields = parts.filter((p) => p in FIELDS);
  if (parts.join("") !== format || fields.length === 0 || new Set(fields).size < fields.length) throw new NotDrawn(format);
  const re = new RegExp(`^${parts.map((p) => FIELDS[p] ?? (p === "." ? "\\." : p)).join("")}$`);
  return (s) => {
    const g = re.exec(s)?.groups;
    if (!g) return null;
    const [Y, M, D, h, m, sec] = [g.Y ?? 1970, g.M ?? 1, g.D ?? 1, g.h ?? 0, g.m ?? 0, g.s ?? 0].map(Number) as [number, number, number, number, number, number];
    const at = new Date(Date.UTC(Y, M - 1, D, h, m, sec));
    const same = at.getUTCFullYear() === Y && at.getUTCMonth() === M - 1 && at.getUTCDate() === D && at.getUTCHours() === h && m < 60 && sec < 60;
    return same ? at.getTime() : null;
  };
}

/** Months later, on the last day of a month that is too short. */
function addMonths(from: number, n: number): number {
  const d = new Date(from);
  const day = d.getUTCDate();
  d.setUTCDate(1);
  d.setUTCMonth(d.getUTCMonth() + n);
  const last = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).getUTCDate();
  return d.setUTCDate(Math.min(day, last));
}

function addLength(from: number, s: string): number | null {
  const m = /^(\d+(?:\.\d+)?)(ms|[smhdwMy])$/.exec(s);
  if (!m) return null;
  const n = Number(m[1]);
  if (m[2] === "M" || m[2] === "y") return Number.isInteger(n) ? addMonths(from, m[2] === "y" ? 12 * n : n) : null;
  return from + n * UNITS[m[2]!]!;
}

export function parseGantt(code: string): Gantt {
  const lines = sourceLines(code).map((l) => l.trim()).filter(Boolean);
  if (lines[0] !== "gantt") throw new NotDrawn("not a gantt");
  const out: Gantt = { title: "", sections: [], tasks: [], hoursOnly: false };
  const raw: { task: Omit<Task, "start" | "end">; from: string | null; to: string }[] = [];
  let format = "YYYY-MM-DD";
  for (const s of lines.slice(1)) {
    let m: RegExpExecArray | null;
    if ((m = /^title\s+(.+)$/.exec(s))) out.title = labelText(m[1]!);
    else if ((m = /^dateFormat\s+(.+)$/.exec(s))) format = m[1]!.trim();
    else if ((m = /^section\s+(.+)$/.exec(s))) out.sections.push(labelText(m[1]!).replace(/\n/g, " "));
    // How the axis is written, and the line of today: nothing of the plan itself.
    else if (/^(?:axisFormat|tickInterval|todayMarker|weekday|weekend|click)\s|^topAxis$|^acc(?:Title|Descr)\s*:/.test(s)) continue;
    // These change the length of the tasks.
    else if (/^(?:excludes|includes)\s|^inclusiveEndDates$/.test(s)) throw new NotDrawn(s);
    else if ((m = /^([^:]+):([^#;]+)$/.exec(s))) {
      const items = m[2]!.split(",").map((x) => x.trim());
      const tags: string[] = [];
      while (/^(?:active|done|crit|milestone)$/.test(items[0] ?? "")) tags.push(items.shift()!);
      if (items.length < 1 || items.length > 3 || items[0] === "vert") throw new NotDrawn(s);
      const to = items.pop()!;
      const from = items.pop() ?? null;
      const task = { id: items[0] || null, name: labelText(m[1]!), section: out.sections.length ? out.sections.length - 1 : null, tags };
      raw.push({ task, from, to });
    } else throw new NotDrawn(s);
  }
  if (raw.length === 0) throw new NotDrawn("empty");
  if (raw.length > 100) throw new NotDrawn("too large");
  const ids = raw.flatMap((r) => r.task.id ?? []);
  if (new Set(ids).size < ids.length) throw new NotDrawn("one id for two tasks");

  const read = dateReader(format);
  out.hoursOnly = !/[YMD]/.test(format);
  const starts: (number | undefined)[] = raw.map(() => undefined);
  const ends: (number | undefined)[] = raw.map(() => undefined);
  const named = (s: string) =>
    s.trim().split(/\s+/).map((id) => {
      const i = raw.findIndex((r) => r.task.id === id);
      if (i < 0) throw new NotDrawn(id);
      return i;
    });
  const all = (list: (number | undefined)[], pick: (...n: number[]) => number) =>
    list.some((x) => x === undefined) ? undefined : pick(...(list as number[]));
  // A task can wait for one that is written after it: again until nothing more is known.
  for (let again = true; again; ) {
    again = false;
    raw.forEach(({ from, to }, i) => {
      if (starts[i] === undefined) {
        const after = /^after\s+(.+)$/.exec(from ?? "");
        if (after) starts[i] = all(named(after[1]!).map((k) => ends[k]), Math.max);
        else if (from !== null) starts[i] = read(from) ?? undefined;
        else starts[i] = ends[i - 1];
        again ||= starts[i] !== undefined;
      }
      const start = starts[i];
      if (start !== undefined && ends[i] === undefined) {
        const until = /^until\s+(.+)$/.exec(to);
        ends[i] = until ? all(named(until[1]!).map((k) => starts[k]), Math.min) : (read(to) ?? addLength(start, to) ?? undefined);
        again ||= ends[i] !== undefined;
      }
    });
  }
  raw.forEach(({ task }, i) => {
    const [start, end] = [starts[i], ends[i]];
    if (start === undefined || end === undefined || !(end >= start) || !(new Date(end).getUTCFullYear() < 10_000)) throw new NotDrawn(`dates of ${task.name}`);
    out.tasks.push({ ...task, start, end });
  });
  return out;
}

export interface GanttLayout {
  width: number;
  height: number;
  title: PlacedText | null;
  bands: { y: number; h: number; text: string }[];
  ticks: { x: number; text: string }[];
  /** `y` is the middle of the line; `x` the start of the bar, or the middle of a milestone. */
  rows: { y: number; h: number; x: number; w: number; milestone: boolean; lines: string[]; tags: string[]; hint: string }[];
  plot: { x: number; y: number; w: number; h: number };
}

const WIDE = 460;
const STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 180, 360, 720].map((m) => m * MINUTE).concat([1, 2, 7, 14].map((d) => d * DAY));
const MONTHS = [1, 2, 3, 6, 12, 24, 60, 120, 240, 600, 1200, 2400];

function ticksOf(from: number, to: number, most: number): { times: number[]; hours: boolean } {
  const step = STEPS.find((s) => (to - from) / s <= most);
  const times: number[] = [];
  if (step) {
    // Weeks start on a Monday: 1970-01-05 was one.
    const zero = step >= 7 * DAY ? 4 * DAY : 0;
    for (let t = Math.ceil((from - zero) / step) * step + zero; t <= to; t += step) times.push(t);
    return { times, hours: step < DAY };
  }
  const months = MONTHS.find((m) => (to - from) / (m * 30.4 * DAY) <= most) ?? 12_000;
  const first = new Date(from);
  const index = first.getUTCFullYear() * 12 + first.getUTCMonth();
  for (let k = Math.floor(index / months) * months; ; k += months) {
    const t = new Date(0).setUTCFullYear(Math.floor(k / 12), k % 12, 1);
    if (t > to) break;
    if (t >= from) times.push(t);
  }
  return { times, hours: false };
}

export function layoutGantt(plan: Gantt, measure: Measure): GanttLayout {
  const { tasks } = plan;
  let from = Math.min(...tasks.map((t) => t.start));
  let to = Math.max(...tasks.map((t) => t.end));
  if (from === to) [from, to] = [from - DAY / 2, to + DAY / 2];

  const names = tasks.map((t) => wrap(t.name, measure, 200));
  const left = 16 + Math.max(60, ...names.flat().map((l) => measure(l)), ...plan.sections.map((s) => measure(s, true) - 8)) + 24;
  const scale = (t: number) => left + ((t - from) / (to - from)) * WIDE;
  const write = (t: number, hours: boolean) => {
    const iso = new Date(t).toISOString();
    return plan.hoursOnly ? iso.slice(11, 16) : hours ? iso.slice(5, 16).replace("T", " ") : iso.slice(0, 10);
  };
  const { times, hours } = ticksOf(from, to, 5);
  const midnight = (t: number) => t % DAY === 0;

  const title = plan.title ? wrap(plan.title, measure, 500) : [];
  const top = 8 + (title.length ? title.length * LINE + 10 : 0) + 22;
  const bands: GanttLayout["bands"] = [];
  const rows: GanttLayout["rows"] = [];
  let y = top + 4;
  let now: number | null | undefined;
  tasks.forEach((t, i) => {
    if (t.section !== now) {
      if (bands.length) y += 6;
      const text = t.section === null ? "" : plan.sections[t.section]!;
      bands.push({ y, h: 0, text });
      y += text ? LINE + 8 : 4;
      now = t.section;
    }
    const milestone = t.tags.includes("milestone");
    const h = names[i]!.length * LINE + 8;
    const x = milestone ? scale((t.start + t.end) / 2) : scale(t.start);
    const precise = !midnight(t.start) || !midnight(t.end);
    const range = [...new Set([t.start, t.end])].map((d) => (precise ? new Date(d).toISOString().slice(plan.hoursOnly ? 11 : 0, 16).replace("T", " ") : write(d, false)));
    rows.push({
      y: y + h / 2, h, x, w: milestone ? 0 : Math.max(2, scale(t.end) - x), milestone,
      lines: names[i]!, tags: t.tags.filter((g) => g !== "milestone"), hint: `${t.name}: ${range.join(" → ")}`,
    });
    y += h;
    bands.at(-1)!.h = y + 4 - bands.at(-1)!.y;
  });
  if (new Set(tasks.map((t) => t.section).filter((s) => s !== null)).size < plan.sections.length) throw new NotDrawn("empty section");
  y += 4;
  const right = Math.max(left + WIDE + 44, ...rows.map((r) => r.x + r.w + (r.tags.length ? 22 + measure(r.tags.join(", ")) : 12)));
  const titleWidth = Math.max(0, ...title.map((l) => measure(l, true)));
  const width = Math.ceil(Math.max(right, titleWidth + 16));
  return {
    width,
    height: Math.ceil(y + 8),
    title: title.length ? { x: width / 2, y: 8 + (title.length * LINE) / 2, w: titleWidth, lines: title } : null,
    bands,
    rows,
    ticks: times.map((t) => ({ x: scale(t), text: write(t, hours) })),
    plot: { x: left, y: top, w: WIDE, h: y - top },
  };
}
