import { describe, expect, it } from "vitest";
import { closePanel, columns, MAX_PANELS, openPanel } from "./session-panels";

describe("sessions side by side", () => {
  it("adds panels up to the limit, then replaces the selected one", () => {
    let panels: number[] = [];
    for (let id = 1; id <= MAX_PANELS; id++) panels = openPanel(panels, id, id - 1 || null);
    expect(panels).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
    expect(openPanel(panels, 3, 1)).toBe(panels);
    expect(openPanel(panels, 9, 2)).toEqual([1, 9, 3, 4, 5, 6, 7, 8]);
    expect(openPanel(panels, 9, null)).toEqual([1, 2, 3, 4, 5, 6, 7, 9]);
  });

  it("lays them out on two rows at most", () => {
    expect([1, 2, 3, 4, 5, 6, 7, 8].map(columns)).toEqual([1, 2, 2, 2, 3, 3, 4, 4]);
  });

  it("selects the neighbour of the panel closed", () => {
    expect(closePanel([1, 2, 3], 2)).toEqual({ panels: [1, 3], next: 3 });
    expect(closePanel([1, 2, 3], 3)).toEqual({ panels: [1, 2], next: 2 });
    expect(closePanel([1], 1)).toEqual({ panels: [], next: null });
  });
});
