import { describe, expect, it } from "vitest";
import { closePanel, openPanel } from "./session-panels";

describe("sessions side by side", () => {
  it("adds up to 4 panels, then replaces the selected one", () => {
    let panels: number[] = [];
    for (const id of [1, 2, 3, 4]) panels = openPanel(panels, id, id - 1 || null);
    expect(panels).toEqual([1, 2, 3, 4]);
    expect(openPanel(panels, 3, 1)).toBe(panels);
    expect(openPanel(panels, 5, 2)).toEqual([1, 5, 3, 4]);
    expect(openPanel(panels, 5, null)).toEqual([1, 2, 3, 5]);
  });

  it("selects the neighbour of the panel closed", () => {
    expect(closePanel([1, 2, 3], 2)).toEqual({ panels: [1, 3], next: 3 });
    expect(closePanel([1, 2, 3], 3)).toEqual({ panels: [1, 2], next: 2 });
    expect(closePanel([1], 1)).toEqual({ panels: [], next: null });
  });
});
