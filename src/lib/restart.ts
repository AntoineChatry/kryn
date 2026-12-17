import { t } from "@/i18n";
import type { LeftBehind } from "@/lib/ipc";

/** What the agent did on the disk after the message, which stays: one line per kind. */
export function leftBehindLines(l: LeftBehind): string[] {
  return [
    l.changes > 0 && t("chat.restartChanges", { count: l.changes }),
    l.commands > 0 && t("chat.restartCommands", { count: l.commands }),
    l.commits > 0 && t("chat.restartCommits", { count: l.commits }),
  ].filter((x): x is string => typeof x === "string");
}
