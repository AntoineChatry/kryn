import { describe, expect, it } from "vitest";
import { canSplit, closePanel, evenGrid, evenRow, MAX_PANELS, movePanel, NO_PANEL, openPanel, panelIds, readGrid, resizePanel, resizeRows, type Grid } from "./session-panels";

const order = (g: Grid) => g.rows.map((row) => row.map((p) => p.id));
const sizes = (g: Grid) => g.rows.map((row) => row.map((p) => Math.round(p.size * 100)));
const opened = (n: number) => Array.from({ length: n }, (_, i) => i + 1).reduce((g, id) => openPanel(g, id, null), NO_PANEL);

describe("sessions side by side", () => {
  it("adds panels to the shorter row, without moving the others", () => {
    expect([1, 2, 3, 4, 5, 6].map((n) => order(opened(n)))).toEqual([
      [[1]],
      [[1, 2]],
      [[1, 2], [3]],
      [[1, 2], [3, 4]],
      [[1, 2, 5], [3, 4]],
      [[1, 2, 5], [3, 4, 6]],
    ]);
    expect(sizes(opened(5))).toEqual([[33, 33, 33], [50, 50]]);
  });

  it("replaces the selected one once full", () => {
    const full = opened(MAX_PANELS);
    expect(openPanel(full, 3, 1)).toBe(full);
    expect(panelIds(openPanel(full, 9, 2))).toEqual(panelIds(full).map((x) => (x === 2 ? 9 : x)));
    expect(panelIds(openPanel(full, 9, null)).at(-1)).toBe(9);
  });

  it("gives the room of a closed panel to its row, and selects its neighbour", () => {
    const wide = resizePanel(evenGrid([1, 2, 3, 4, 5]), 0, 1, 1 / 6, 0.1);
    const { grid, next } = closePanel(wide, 2);
    expect([order(grid), sizes(grid), next]).toEqual([[[1, 3], [4, 5]], [[60, 40], [50, 50]], 3]);
    expect(closePanel(evenGrid([1, 2, 3]), 2)).toEqual({ grid: evenGrid([1, 3]), next: 3 });
    expect(closePanel(evenGrid([1]), 1)).toEqual({ grid: NO_PANEL, next: null });
    expect(closePanel(wide, 9).grid).toBe(wide);
  });

  it("moves a session: exchange, between two, in a row of its own", () => {
    const g = resizePanel(evenGrid([1, 2, 3, 4]), 0, 1, 0.2, 0.1);
    const swapped = movePanel(g, 1, 4, "swap");
    expect([order(swapped), sizes(swapped)]).toEqual([[[4, 2], [3, 1]], [[70, 30], [50, 50]]]);
    expect(order(movePanel(g, 1, 4, "left"))).toEqual([[2], [3, 1, 4]]);
    expect(order(movePanel(g, 1, 4, "right"))).toEqual([[2], [3, 4, 1]]);
    expect(movePanel(g, 1, 2, "left")).toBe(g);
    expect(movePanel(g, 1, 3, "above")).toBe(g);
    expect(canSplit(g, 1)).toBe(false);
    const two = evenGrid([1, 2]);
    expect(canSplit(two, 1)).toBe(true);
    expect(canSplit(evenGrid([1]), 1)).toBe(false);
    expect(order(movePanel(two, 1, 2, "below"))).toEqual([[2], [1]]);
    expect(order(movePanel(evenGrid([1, 2, 3]), 3, 1, "above"))).toEqual([[3], [1, 2]]);
    // The last one of its row leaves no empty row.
    expect(order(movePanel(evenGrid([1, 2, 3]), 3, 1, "right"))).toEqual([[1, 3, 2]]);
  });

  it("resizes two neighbours only, down to the least size", () => {
    const g = evenGrid([1, 2, 3, 4, 5, 6]);
    expect(sizes(resizePanel(g, 0, 1, -0.1, 0.2))).toEqual([[23, 43, 33], [33, 33, 33]]);
    expect(sizes(resizePanel(g, 0, 1, -0.9, 0.2))[0]).toEqual([20, 47, 33]);
    expect(sizes(resizePanel(g, 0, 2, 0.9, 0.2))[0]).toEqual([33, 47, 20]);
    // Already smaller, in a window made narrower.
    expect(sizes(resizePanel(g, 0, 1, -0.1, 0.5))[0]).toEqual([33, 33, 33]);
    expect(sizes(evenRow(resizePanel(g, 0, 1, -0.1, 0.2), 0))).toEqual(sizes(g));
    expect(resizeRows(g, 0.9, 0.2).top).toBeCloseTo(0.8);
  });

  it("reads what was saved, without the sessions that are gone", () => {
    const g = resizeRows(resizePanel(evenGrid([1, 2, 3, 4]), 0, 1, 0.2, 0.1), 0.1, 0.2);
    const saved = JSON.parse(JSON.stringify(g));
    expect(readGrid(saved, () => true)).toEqual(g);
    expect(order(readGrid(saved, (id) => id !== 3))).toEqual([[1, 2], [4]]);
    expect(readGrid(saved, () => false).rows).toEqual([]);
    const row = [{ id: 1, size: 1 }];
    for (const bad of [undefined, 3, {}, { rows: [[]], top: 0.5 }, { rows: [row, row], top: 0.5 }, { rows: [[{ id: 1, size: 0 }]], top: 0.5 }, { rows: [row], top: 2 }, { rows: [[null]], top: 0.5 }])
      expect(readGrid(bad, () => true)).toBe(NO_PANEL);
  });
});
