import i18next from "i18next";
import { t } from "@/i18n";
import type { Schedule } from "@/lib/ipc";

export const EVERY_DAY = 127;
/** Monday first; the value is that of `Date.getDay()`. */
export const WEEK = [1, 2, 3, 4, 5, 6, 0];

/** 2023-01-01 was a Sunday. */
export const dayName = (day: number, length: "short" | "long") => new Date(2023, 0, 1 + day).toLocaleDateString(i18next.language, { weekday: length });

/** Local date, as an `<input type="date">` has it. */
export function dateValue(d: Date): string {
  const two = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
}

/** "Every day at 09:00", "Mon, Wed at 09:00", "Once, on 12/24/2026 at 02:00". */
export function whenText(s: Pick<Schedule, "days" | "time" | "date">): string {
  if (s.days === 0) return t("schedules.onceAt", { date: new Date(`${s.date}T00:00`).toLocaleDateString(), time: s.time });
  if (s.days === EVERY_DAY) return t("schedules.dailyAt", { time: s.time });
  const days = WEEK.filter((d) => s.days & (1 << d)).map((d) => dayName(d, "short"));
  return t("schedules.daysAt", { days: days.join(", "), time: s.time });
}
