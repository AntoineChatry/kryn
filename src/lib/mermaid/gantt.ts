import { labelText, NotDrawn, sourceLines } from "./graph";
import { LINE, type Measure, type PlacedText, wrap } from "./layout";

// All dates are in UTC: a plan has no time zone, and no day of it is an hour short.

export interface Task {
  id: string | null;
  name: string;
  section: number | null;
  tags: string[];
  start: number;
  /** When a task that follows can start. */
  end: number;
  /** Where the bar stops: before the excluded days that come last. */
  shown: number;
}
export interface Gantt {
  title: string;
  sections: string[];
  tasks: Task[];
  /** Only the hours are known, not the days. */
  hoursOnly: boolean;
  /** An end is the last day of its task, not the day after. */
  inclusive: boolean;
  axisFormat: string;
  isExcluded: ((day: number) => boolean) | null;
}

const MINUTE = 60_000;
const DAY = 24 * 60 * MINUTE;
const UNITS: Record<string, number> = { ms: 1, s: 1000, m: MINUTE, h: 60 * MINUTE, d: DAY, w: 7 * DAY };
const FIELDS: Record<string, string> = { YYYY: "(?<Y>\\d{4})", MM: "(?<M>\\d\\d)", DD: "(?<D>\\d\\d)", HH: "(?<h>\\d\\d)", mm: "(?<m>\\d\\d)", ss: "(?<s>\\d\\d)" };

/** Most days gone through to lengthen the tasks of a plan: if all days are excluded, there is no end. */
const MAX_DAYS = 50_000;
const DAYS = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];

const pad = (n: number, size = 2) => String(n).padStart(size, "0");

/** `isInvalidDate` of Mermaid 11 (ganttDb.js), but a word that is not known is refused and not ignored. */
function excluder(format: string, excludes: string[], includes: string[], weekend: "friday" | "saturday"): (at: number) => boolean {
  const iso = (at: number) => new Date(at).toISOString().slice(0, 10);
  const written = (at: number) => {
    const d = new Date(at);
    const fields: Record<string, string> = {
      YYYY: pad(d.getUTCFullYear(), 4), MM: pad(d.getUTCMonth() + 1), DD: pad(d.getUTCDate()),
      HH: pad(d.getUTCHours()), mm: pad(d.getUTCMinutes()), ss: pad(d.getUTCSeconds()),
    };
    return format.replace(/YYYY|MM|DD|HH|mm|ss/g, (f) => fields[f]!);
  };
  const readers = [dateReader("YYYY-MM-DD"), dateReader(format)];
  const isDate = (s: string) => readers.some((r) => r(s) !== null);
  const wrong = [...excludes.filter((s) => s !== "weekends" && !DAYS.includes(s)), ...includes].find((s) => !isDate(s));
  if (wrong !== undefined) throw new NotDrawn(wrong);
  const [out, back] = [new Set(excludes), new Set(includes)];
  const first = DAYS.indexOf(weekend);
  return (at) => {
    if (back.has(written(at)) || back.has(iso(at))) return false;
    const day = new Date(at).getUTCDay();
    if (out.has("weekends") && (day === first || day === (first + 1) % 7)) return true;
    return out.has(DAYS[day]!) || out.has(written(at)) || out.has(iso(at));
  };
}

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
  const out: Gantt = { title: "", sections: [], tasks: [], hoursOnly: false, inclusive: false, axisFormat: "", isExcluded: null };
  const raw: { task: Omit<Task, "start" | "end" | "shown">; from: string | null; to: string }[] = [];
  let format = "YYYY-MM-DD";
  let excludes: string[] = [];
  let includes: string[] = [];
  let weekend: "friday" | "saturday" = "saturday";
  const words = (s: string) => s.toLowerCase().split(/[\s,]+/).filter(Boolean);
  for (const s of lines.slice(1)) {
    let m: RegExpExecArray | null;
    if ((m = /^title\s+(.+)$/.exec(s))) out.title = labelText(m[1]!);
    else if ((m = /^dateFormat\s+(.+)$/.exec(s))) format = m[1]!.trim();
    else if ((m = /^section\s+(.+)$/.exec(s))) out.sections.push(labelText(m[1]!).replace(/\n/g, " "));
    // Like Mermaid: a second line takes the place of the first.
    else if ((m = /^excludes\s+(.+)$/.exec(s))) excludes = words(m[1]!);
    else if ((m = /^includes\s+(.+)$/.exec(s))) includes = words(m[1]!);
    else if ((m = /^weekend\s+(friday|saturday)$/.exec(s))) weekend = m[1] as "friday" | "saturday";
    else if (s === "inclusiveEndDates") out.inclusive = true;
    else if ((m = /^axisFormat\s+(.+)$/.exec(s))) out.axisFormat = m[1]!;
    // How many lines the axis has, and the one of today: nothing of the plan itself.
    else if (/^(?:tickInterval|todayMarker|weekday|click)\s|^topAxis$|^acc(?:Title|Descr)\s*:/.test(s)) continue;
    else if ((m = /^([^:]+):([^#;]+)$/.exec(s))) {
      const items = m[2]!.split(",").map((x) => x.trim());
      const tags: string[] = [];
      while (/^(?:active|done|crit|milestone|vert)$/.test(items[0] ?? "")) tags.push(items.shift()!);
      if (items.length < 1 || items.length > 3) throw new NotDrawn(s);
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
  if (excludes.length) out.isExcluded = excluder(format, excludes, includes, weekend);
  out.hoursOnly = !/[YMD]/.test(format);
  const starts: (number | undefined)[] = raw.map(() => undefined);
  const ends: (number | undefined)[] = raw.map(() => undefined);
  const shown: (number | undefined)[] = raw.map(() => undefined);
  const isoDate = dateReader("YYYY-MM-DD");
  let days = 0;
  /**
   * `checkTaskDates` and `fixTaskDates` of Mermaid 11 (ganttDb.js): one day more for each excluded day after
   * the first one. An end written as YYYY-MM-DD stays; one in another format or an "until" does not, as there.
   */
  const lengthen = (i: number, to: string) => {
    if (!out.isExcluded || isoDate(to) !== null) return;
    let end = ends[i]!;
    let excluded = false;
    for (let day = starts[i]! + DAY; day <= end; day += DAY) {
      if (++days > MAX_DAYS) throw new NotDrawn("too many days");
      if (!excluded) shown[i] = end;
      excluded = out.isExcluded(day);
      if (excluded) end += DAY;
    }
    ends[i] = end;
  };
  const endDate = (s: string) => {
    const at = read(s);
    return at !== null && out.inclusive ? at + DAY : at;
  };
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
        ends[i] = until ? all(named(until[1]!).map((k) => starts[k]), Math.min) : (endDate(to) ?? addLength(start, to) ?? undefined);
        if (ends[i] !== undefined) {
          lengthen(i, to);
          again = true;
        }
      }
    });
  }
  raw.forEach(({ task }, i) => {
    const [start, end] = [starts[i], ends[i]];
    if (start === undefined || end === undefined || !(end >= start) || !(new Date(end).getUTCFullYear() < 10_000)) throw new NotDrawn(`dates of ${task.name}`);
    out.tasks.push({ ...task, start, end, shown: shown[i] ?? end });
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
  /** Days left out, when they are wide enough to be seen. */
  excluded: { x: number; w: number }[];
  /** Upright lines at a date, with their names under the plan. */
  verticals: { x: number; text: PlacedText; hint: string }[];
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

const MONTH_NAMES = [
  "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];

/** The codes of d3 that are plain fields of a date, or null: the axis is then written in Kryn's own way. */
function axisWriter(format: string): ((at: number) => string) | null {
  const CODE = /%([-_0]?)([a-zA-Z%])/g;
  if (!format || [...format.matchAll(CODE)].some((m) => !"aAbBdeHIjmMpSyY%".includes(m[2]!)) || format.replace(CODE, "").includes("%")) return null;
  const upper = (s: string) => s[0]!.toUpperCase() + s.slice(1);
  return (at) =>
    format.replace(CODE, (_, fill: string, code: string) => {
      const d = new Date(at);
      const n = (value: number, size = 2, by = "0") => String(value).padStart(fill === "-" ? 0 : size, fill === "_" ? " " : fill || by);
      const [day, month, hour] = [upper(DAYS[d.getUTCDay()]!), MONTH_NAMES[d.getUTCMonth()]!, d.getUTCHours()];
      switch (code) {
        case "a": return day.slice(0, 3);
        case "A": return day;
        case "b": return month.slice(0, 3);
        case "B": return month;
        case "d": return n(d.getUTCDate());
        case "e": return n(d.getUTCDate(), 2, " ");
        case "H": return n(hour);
        case "I": return n(hour % 12 || 12);
        case "j": return n((Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate()) - Date.UTC(d.getUTCFullYear(), 0, 1)) / DAY + 1, 3);
        case "m": return n(d.getUTCMonth() + 1);
        case "M": return n(d.getUTCMinutes());
        case "p": return hour < 12 ? "AM" : "PM";
        case "S": return n(d.getUTCSeconds());
        case "y": return n(d.getUTCFullYear() % 100);
        case "Y": return n(d.getUTCFullYear(), 4);
        default: return "%";
      }
    });
}

export function layoutGantt(plan: Gantt, measure: Measure): GanttLayout {
  const { tasks } = plan;
  let from = Math.min(...tasks.map((t) => t.start));
  let to = Math.max(...tasks.map((t) => t.end));
  if (from === to) [from, to] = [from - DAY / 2, to + DAY / 2];

  const lined = tasks.filter((t) => !t.tags.includes("vert"));
  const names = lined.map((t) => wrap(t.name, measure, 200));
  const left = 16 + Math.max(60, ...names.flat().map((l) => measure(l)), ...plan.sections.map((s) => measure(s, true) - 8)) + 24;
  const scale = (t: number) => left + ((t - from) / (to - from)) * WIDE;
  const write = (t: number, hours: boolean) => {
    const iso = new Date(t).toISOString();
    return plan.hoursOnly ? iso.slice(11, 16) : hours ? iso.slice(5, 16).replace("T", " ") : iso.slice(0, 10);
  };
  const custom = axisWriter(plan.axisFormat);
  let ticks: GanttLayout["ticks"] = [];
  // Fewer of them if what is written on the axis is long.
  for (let most = 5; most > 0; most--) {
    const { times, hours } = ticksOf(from, to, most);
    ticks = times.map((t) => ({ x: scale(t), text: custom ? custom(t) : write(t, hours) }));
    if (ticks.every((k, i) => i === 0 || k.x - ticks[i - 1]!.x > (measure(k.text) + measure(ticks[i - 1]!.text)) / 2 + 8)) break;
  }
  const midnight = (t: number) => t % DAY === 0;
  const hintOf = (t: Task) => {
    const precise = !midnight(t.start) || !midnight(t.shown);
    const last = plan.inclusive && !precise && t.shown > t.start ? t.shown - DAY : t.shown;
    const range = [...new Set([t.start, last])].map((d) => (precise ? new Date(d).toISOString().slice(plan.hoursOnly ? 11 : 0, 16).replace("T", " ") : write(d, false)));
    return `${t.name}: ${range.join(" → ")}`;
  };

  const title = plan.title ? wrap(plan.title, measure, 500) : [];
  const top = 8 + (title.length ? title.length * LINE + 10 : 0) + 22;
  const bands: GanttLayout["bands"] = [];
  const rows: GanttLayout["rows"] = [];
  let y = top + 4;
  const openBand = (text: string) => {
    if (bands.length) y += 6;
    bands.push({ y, h: text ? LINE + 10 : 4, text });
    y += text ? LINE + 8 : 4;
  };
  let opened = 0;
  // A section with no task in it is a band with only its title.
  const openTo = (section: number) => {
    while (opened <= section) openBand(plan.sections[opened++]!);
  };
  lined.forEach((t, i) => {
    if (t.section !== null) openTo(t.section);
    else if (i === 0) openBand("");
    const milestone = t.tags.includes("milestone");
    const h = names[i]!.length * LINE + 8;
    const x = milestone ? scale((t.start + t.end) / 2) : scale(t.start);
    rows.push({
      y: y + h / 2, h, x, w: milestone ? 0 : Math.max(2, scale(t.shown) - x), milestone,
      lines: names[i]!, tags: t.tags.filter((g) => g !== "milestone"), hint: hintOf(t),
    });
    y += h;
    bands.at(-1)!.h = y + 4 - bands.at(-1)!.y;
  });
  openTo(plan.sections.length - 1);
  y += 4;
  const plot = { x: left, y: top, w: WIDE, h: y - top };

  const excluded: GanttLayout["excluded"] = [];
  if (plan.isExcluded && (WIDE * DAY) / (to - from) >= 2) {
    for (let day = Math.floor(from / DAY) * DAY; day < to; day += DAY) {
      if (!plan.isExcluded(day)) continue;
      const [a, b] = [scale(Math.max(day, from)), scale(Math.min(day + DAY, to))];
      const last = excluded.at(-1);
      if (last && a - last.x - last.w < 0.01) last.w = b - last.x;
      else excluded.push({ x: a, w: b - a });
    }
  }
  const verticals: GanttLayout["verticals"] = [];
  for (const t of tasks.filter((v) => v.tags.includes("vert")).sort((a, b) => a.start - b.start)) {
    const label = wrap(t.name, measure, 140);
    const w = Math.max(...label.map((l) => measure(l)));
    const x = scale(t.start);
    const h = label.length * LINE;
    // Under the names already there, if it would be on one of them.
    let at = plot.y + plot.h + 6;
    for (const { text } of verticals) {
      if (Math.abs(text.x - x) < (text.w + w) / 2 + 8) at = Math.max(at, text.y + (text.lines.length * LINE) / 2 + 2);
    }
    verticals.push({ x, text: { x, y: at + h / 2, w, lines: label }, hint: hintOf({ ...t, shown: t.start }) });
    y = Math.max(y, at + h);
  }
  const right = Math.max(left + WIDE + 44, ...rows.map((r) => r.x + r.w + (r.tags.length ? 22 + measure(r.tags.join(", ")) : 12)), ...verticals.map((v) => v.x + v.text.w / 2 + 8));
  const titleWidth = Math.max(0, ...title.map((l) => measure(l, true)));
  const width = Math.ceil(Math.max(right, titleWidth + 16));
  return {
    width,
    height: Math.ceil(y + 8),
    title: title.length ? { x: width / 2, y: 8 + (title.length * LINE) / 2, w: titleWidth, lines: title } : null,
    bands,
    rows,
    ticks,
    plot,
    excluded,
    verticals,
  };
}
