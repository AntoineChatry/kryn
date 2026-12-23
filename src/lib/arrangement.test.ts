import { expect, it } from "vitest";
import { BLOCKS, DEFAULTS, inOrder, isDefault, isHalf, MENU, moved, readArrangement, terminalFits } from "./arrangement";

it("keeps the order saved and puts a new screen after its usual neighbour", () => {
  expect(inOrder(["a", "b", "c", "d"], ["d", "b", "a"])).toEqual(["d", "b", "c", "a"]);
  expect(inOrder(["a", "b", "c"], ["c", "b"])).toEqual(["a", "c", "b"]);
  expect(inOrder(["a", "b"], ["b", "gone", "b", 3, "a"])).toEqual(["b", "a"]);
});

it("reads only what it knows", () => {
  for (const v of [null, "x", 3, [], { menu: "x", menuHidden: 1, start: "settings", menuSide: "top", terminalSide: "left", inspector: 0 }]) expect(isDefault(readArrangement(v))).toBe(true);
  const a = readArrangement({ menuHidden: ["logs", "settings", "gone"], blocksHidden: ["plans"], start: "sessions", other: 1 });
  expect(a).toEqual({ ...DEFAULTS, menuHidden: ["logs"], blocksHidden: ["plans"], start: "sessions" });
  expect(MENU).not.toContain("settings");
});

it("puts the terminal beside the page only where it fits", () => {
  expect(readArrangement({ terminalSide: "right", inspector: false, menuSide: "right" })).toEqual({ ...DEFAULTS, terminalSide: "right", inspector: false, menuSide: "right" });
  expect([terminalFits(871, false), terminalFits(872, false), terminalFits(872, true), terminalFits(1192, true)]).toEqual([false, true, false, true]);
});

it("moves an item", () => {
  expect(moved(["a", "b", "c"], "a", 2)).toEqual(["b", "c", "a"]);
  expect(moved(["a", "b", "c"], "c", 0)).toEqual(["c", "a", "b"]);
  expect(moved(["a", "b", "c"], "a", -1)).toEqual(["a", "b", "c"]);
});

it("gives the whole width to a small block left alone", () => {
  expect(isHalf("projects", [...BLOCKS])).toBe(true);
  expect(isHalf("servers", ["servers", "projects"])).toBe(true);
  expect(isHalf("projects", ["projects", "activity", "servers"])).toBe(false);
  expect(isHalf("activity", ["projects", "activity"])).toBe(false);
});
