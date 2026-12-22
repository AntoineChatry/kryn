import { expect, it } from "vitest";
import { snoozeTime } from "./snooze";

it("gives the times of the choices in local time", () => {
  // Wednesday 2026-12-23 22:30, local time.
  const now = new Date(2026, 11, 23, 22, 30);
  expect(snoozeTime("hour", now)).toEqual(new Date(2026, 11, 23, 23, 30));
  expect(snoozeTime("threeHours", now)).toEqual(new Date(2026, 11, 24, 1, 30));
  expect(snoozeTime("tomorrow", now)).toEqual(new Date(2026, 11, 24, 9, 0));
  expect(snoozeTime("monday", now)).toEqual(new Date(2026, 11, 28, 9, 0));
  // On a Monday: that of next week.
  expect(snoozeTime("monday", new Date(2026, 11, 28, 8, 0))).toEqual(new Date(2027, 0, 4, 9, 0));
  // Last day of the month.
  expect(snoozeTime("tomorrow", new Date(2026, 11, 31, 12, 0))).toEqual(new Date(2027, 0, 1, 9, 0));
});
