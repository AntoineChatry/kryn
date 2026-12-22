/** Times offered to put a session to sleep, in local time. */
export type SnoozeChoice = "hour" | "threeHours" | "tomorrow" | "monday";

export const SNOOZE_CHOICES: SnoozeChoice[] = ["hour", "threeHours", "tomorrow", "monday"];

/** The time of `choice` from `now`: tomorrow and Monday at 9:00, Monday of next week on a Monday. */
export function snoozeTime(choice: SnoozeChoice, now: Date): Date {
  const at = new Date(now);
  switch (choice) {
    case "hour":
      return new Date(now.getTime() + 3_600_000);
    case "threeHours":
      return new Date(now.getTime() + 3 * 3_600_000);
    case "tomorrow":
      at.setDate(at.getDate() + 1);
      break;
    case "monday":
      at.setDate(at.getDate() + (((8 - at.getDay()) % 7) || 7));
      break;
  }
  at.setHours(9, 0, 0, 0);
  return at;
}
