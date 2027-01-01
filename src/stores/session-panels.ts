/** Sessions shown side by side at most. */
export const MAX_PANELS = 8;

/** A session and its part of the width of its row, 1 being the whole row. */
export interface Panel {
  id: number;
  size: number;
}

/** Sessions side by side, on two rows at most. No row is empty. */
export interface Grid {
  rows: Panel[][];
  /** Part of the height of the first row, when there are two. */
  top: number;
}

/** Where a session is dropped: around another one, in exchange for it, or in a row of its own. */
export type Side = "left" | "right" | "swap" | "above" | "below";

export const NO_PANEL: Grid = { rows: [], top: 0.5 };

export const panelIds = (grid: Grid) => grid.rows.flatMap((row) => row.map((p) => p.id));

const whole = (row: Panel[]): Panel[] => {
  const sum = row.reduce((n, p) => n + p.size, 0);
  return row.map((p) => ({ ...p, size: p.size / sum }));
};

const even = (ids: number[]): Panel[] => ids.map((id) => ({ id, size: 1 / ids.length }));

/** Adds a session to a row, as wide as the others are on average. */
const insert = (row: Panel[], at: number, id: number) => whole([...row.slice(0, at), { id, size: 1 / row.length }, ...row.slice(at)]);

/** Only some sessions; the others of a row share the room left. */
export function keepPanels(grid: Grid, keep: (id: number) => boolean): Grid {
  if (panelIds(grid).every(keep)) return grid;
  const rows = grid.rows.map((row) => row.filter((p) => keep(p.id))).filter((row) => row.length > 0);
  return { ...grid, rows: rows.map(whole) };
}

/** These sessions, in this order, all of the same size in their row. */
export function evenGrid(ids: number[]): Grid {
  const some = ids.slice(0, MAX_PANELS);
  const first = some.length <= 2 ? some.length : Math.ceil(some.length / 2);
  return { rows: [some.slice(0, first), some.slice(first)].filter((row) => row.length > 0).map(even), top: 0.5 };
}

const replace = (grid: Grid, to: (id: number) => number): Grid => ({ ...grid, rows: grid.rows.map((row) => row.map((p) => ({ ...p, id: to(p.id) }))) });

/** Shows a session: in the shorter row, or in place of the selected one when there is no room. Nothing else moves. */
export function openPanel(grid: Grid, id: number, selected: number | null): Grid {
  const ids = panelIds(grid);
  if (ids.includes(id)) return grid;
  if (ids.length >= MAX_PANELS) {
    const replaced = selected !== null && ids.includes(selected) ? selected : ids[ids.length - 1];
    return replace(grid, (x) => (x === replaced ? id : x));
  }
  const [first, second] = grid.rows;
  if (!first) return { ...grid, rows: [[{ id, size: 1 }]] };
  if (!second) return { ...grid, rows: first.length < 2 ? [insert(first, first.length, id)] : [first, [{ id, size: 1 }]] };
  const shorter = second.length < first.length ? 1 : 0;
  return { ...grid, rows: grid.rows.map((row, i) => (i === shorter ? insert(row, row.length, id) : row)) };
}

/** Closes a panel. Returns the grid left and the session to select if it was this one. */
export function closePanel(grid: Grid, id: number): { grid: Grid; next: number | null } {
  const at = panelIds(grid).indexOf(id);
  const left = keepPanels(grid, (x) => x !== id);
  const ids = panelIds(left);
  // The last two go back side by side.
  return { grid: at >= 0 && ids.length === 2 ? evenGrid(ids) : left, next: ids[Math.min(Math.max(at, 0), ids.length - 1)] ?? null };
}

/** Whether this session can have a row of its own: the others are on a single one. */
export const canSplit = (grid: Grid, id: number) => keepPanels(grid, (x) => x !== id).rows.length === 1;

/** Moves a session next to another one. An exchange leaves the sizes to the places. */
export function movePanel(grid: Grid, id: number, target: number, side: Side): Grid {
  const ids = panelIds(grid);
  if (id === target || !ids.includes(id) || !ids.includes(target)) return grid;
  if (side === "swap") return replace(grid, (x) => (x === id ? target : x === target ? id : x));
  const left = keepPanels(grid, (x) => x !== id);
  if (side === "above" || side === "below") {
    if (left.rows.length !== 1) return grid;
    const own = [{ id, size: 1 }];
    return { rows: side === "above" ? [own, left.rows[0]] : [left.rows[0], own], top: 0.5 };
  }
  const rows = left.rows.map((row) => {
    const at = row.findIndex((p) => p.id === target);
    return at === -1 ? row : insert(row, side === "left" ? at : at + 1, id);
  });
  // Dropped where it was: its size stays.
  const order = (all: Panel[][]) => all.map((row) => row.map((p) => p.id).join()).join("/");
  return order(rows) === order(grid.rows) ? grid : { ...grid, rows };
}

/** Gives a part of one side to the other. A side already smaller than `min` does not shrink further. */
const share = (a: number, b: number, delta: number, min: number): [number, number] => {
  const by = Math.min(Math.max(delta, -Math.max(0, a - min)), Math.max(0, b - min));
  return [a + by, b - by];
};

/** Moves the border before the panel `at` of a row. `delta` and `min` are parts of the width. */
export function resizePanel(grid: Grid, row: number, at: number, delta: number, min: number): Grid {
  const [a, b] = share(grid.rows[row][at - 1].size, grid.rows[row][at].size, delta, min);
  const sizes = (p: Panel, i: number) => (i === at - 1 ? { ...p, size: a } : i === at ? { ...p, size: b } : p);
  return { ...grid, rows: grid.rows.map((r, i) => (i === row ? r.map(sizes) : r)) };
}

/** Moves the border between the two rows. */
export const resizeRows = (grid: Grid, delta: number, min: number): Grid => ({ ...grid, top: share(grid.top, 1 - grid.top, delta, min)[0] });

/** Same widths in this row. */
export const evenRow = (grid: Grid, row: number): Grid => ({ ...grid, rows: grid.rows.map((r, i) => (i === row ? even(r.map((p) => p.id)) : r)) });

/** The grid saved, without the sessions that are gone, or none if it cannot be used. */
export function readGrid(saved: unknown, exists: (id: number) => boolean): Grid {
  const { rows, top } = (saved ?? {}) as Partial<Grid>;
  const part = (n: unknown) => typeof n === "number" && n > 0 && n <= 1;
  if (!Array.isArray(rows) || rows.length > 2 || !part(top)) return NO_PANEL;
  if (!rows.every((row) => Array.isArray(row) && row.length > 0 && row.every((p) => p && Number.isInteger(p.id) && part(p.size)))) return NO_PANEL;
  const grid: Grid = { rows: rows.map(whole), top: top as number };
  const ids = panelIds(grid);
  return ids.length > MAX_PANELS || new Set(ids).size < ids.length ? NO_PANEL : keepPanels(grid, exists);
}
