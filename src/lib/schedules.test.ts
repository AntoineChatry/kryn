import { expect, it } from "vitest";
import { setLanguage } from "@/i18n";
import { dateValue, whenText } from "./schedules";

it("says when a task runs", () => {
  setLanguage("en");
  expect(whenText({ days: 127, time: "09:00", date: null })).toBe("Every day at 09:00");
  // Bit 0 is Sunday, shown last.
  expect(whenText({ days: 0b0001011, time: "18:30", date: null })).toBe("Mon, Wed, Sun at 18:30");
  expect(whenText({ days: 0, time: "02:00", date: "2026-12-24" })).toContain("24");
  setLanguage("fr");
  expect(whenText({ days: 2, time: "09:00", date: null })).toBe("lun. à 09:00");
});

it("gives the local date", () => {
  expect(dateValue(new Date(2026, 0, 5, 23, 59))).toBe("2026-01-05");
});
