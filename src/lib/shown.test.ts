import { expect, it } from "vitest";
import { DRAWN, firstBefore, firstDrawn } from "@/features/sessions/shown";

it("draws the end of a long conversation, and all of a short one", () => {
  expect(firstDrawn(Infinity, 500, true)).toBe(500 - DRAWN);
  expect(firstDrawn(Infinity, 10, true)).toBe(0);
  expect(firstDrawn(0, 0, true)).toBe(0);
});

it("lets older messages go by steps, and only with the end in sight", () => {
  expect(firstDrawn(440, 440 + 2 * DRAWN, true)).toBe(440);
  expect(firstDrawn(440, 441 + 2 * DRAWN, true)).toBe(441 + DRAWN);
  expect(firstDrawn(0, 500, false)).toBe(0);
});

it("still fills the screen when the conversation starts again from an older message", () => {
  expect(firstDrawn(440, 445, false)).toBe(445 - DRAWN);
  expect(firstDrawn(440, 30, false)).toBe(0);
});

it("reaches the beginning in a few steps", () => {
  let start = 500 - DRAWN;
  let steps = 0;
  for (; start > 0; steps++) start = firstBefore(start, 500);
  expect(steps).toBe(4);
});
