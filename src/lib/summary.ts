import type { Message, Summary } from "./ipc";

/** The summary that the requests to this server start from (`sessions::summary` in the backend). */
export function currentSummary(summaries: Summary[] | undefined, destination: string | undefined): Summary | undefined {
  return summaries?.filter((s) => s.destination === destination).at(-1);
}

/** Whether starting again from this message erases a summary: it may tell of what is hidden then. */
export function erasesSummary(summaries: Summary[] | undefined, message: number): boolean {
  return !!summaries?.some((s) => s.readTo >= message);
}

/** Tokens sent for the first answer counted since the summary, `null` until there is one. */
export function sizeAfter(messages: Message[], summary: Summary): number | null {
  const next = messages.find((m) => m.metrics?.summary === summary.id && m.metrics.promptTokens != null);
  return next?.metrics?.promptTokens ?? null;
}
