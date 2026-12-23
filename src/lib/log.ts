import { formatNumber, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { describeEvent } from "./format";
import type { LogEntry, LogPosition } from "./ipc";
import { changedPaths, commandLine, parseCommand, parseCommit, parseExternal, parsePage, visibleText } from "./tool-calls";

/** Same order as the log: later first, then by source and number. */
const older = (a: LogPosition, b: LogPosition) =>
  a.ts !== b.ts ? a.ts < b.ts : a.source !== b.source ? a.source < b.source : a.id < b.id;

/** The first page read again, followed by the older entries already shown, unless some are missing in between. */
export function refreshed(page: LogEntry[], shown: LogEntry[]): LogEntry[] {
  const last = page.at(-1);
  if (!last || shown.length === 0 || older(shown[0], last)) return page;
  return [...page, ...shown.filter((e) => older(e, last))];
}

/** What an entry is about, and its details. */
export function describeEntry(e: LogEntry): { name: string; detail: string | null } {
  switch (e.source) {
    case "event":
      return { name: describeEvent({ kind: e.name, payload: e.payload }), detail: null };
    case "answer": {
      const tokens = e.input !== null && e.output !== null ? t("logs.tokens", { in: formatNumber(e.input), out: formatNumber(e.output) }) : null;
      return { name: [e.name, e.provider].filter(Boolean).join(" · "), detail: tokens };
    }
    case "tool": {
      const call = { tool: e.name, target: e.target };
      const external = parseExternal(call);
      if (external) return { name: `${external.server} · ${external.tool}`, detail: null };
      const command = parseCommand(call);
      const commit = parseCommit(call);
      const page = parsePage(call);
      if (page) return { name: e.name, detail: visibleText(page.address ?? page.site) };
      const detail = command ? commandLine(command) : commit ? visibleText(commit.message.split("\n")[0]) : e.target && visibleText(changedPaths(call).join(" → "));
      return { name: e.name, detail };
    }
  }
}

/** Only the errors of the answers are written by Kryn for the user: those of the tools are for the model. */
export const entryError = (e: LogEntry) => e.error && (e.source === "answer" ? translateMessage(e.error) : visibleText(e.error));

export function entryStatus(e: LogEntry): string | null {
  if (e.status === null) return null;
  return e.source === "answer" && e.status === "cancelled" ? t("sessions.status.cancelled") : t(`tools.status.${e.status}`);
}
