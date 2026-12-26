import type { ContextUse } from "./context";
import type { Message, Summary } from "./ipc";

/** Share of the context from which a summary is proposed, in percent: before Kryn leaves out old results (`FULL` in `history.rs`). */
const PROPOSED = 70;
/** Once refused, or right after a summary, the conversation must have grown by this much. */
const GROWN = 1.25;

/** `full`: only when the context fills up. A number: from this many tokens too. */
export type SummaryAt = "never" | "full" | number;
export const SUMMARY_SIZES = [50_000, 100_000, 200_000];
export const DEFAULT_SUMMARY_AT: SummaryAt = 100_000;

export function readSummaryAt(v: unknown): SummaryAt {
  return v === "never" || v === "full" || (typeof v === "number" && v > 0) ? v : DEFAULT_SUMMARY_AT;
}

/** Size of the conversation when the user last answered the proposal, and the summary in use then. */
export interface SummaryAnswered {
  used: number;
  size: number | null;
  summary: number | undefined;
}

/** What follows `/compact`: the instruction ends at the first empty line, so that a message written after it is not taken for a part of it. */
export function summaryInstruction(args: string): { instruction: string; rest: string } {
  const [instruction, ...rest] = args.split(/\r?\n[ \t]*\r?\n/);
  return { instruction: instruction.trim(), rest: rest.join("\n\n").trim() };
}

/** Whether to propose a summary. `start`: size sent right after the current summary, `null` without one. */
export function proposesSummary(use: ContextUse | null, at: SummaryAt, start: number | null, answered?: SummaryAnswered, summary?: number): boolean {
  if (!use || at === "never") return false;
  if (!((use.percent ?? 0) >= PROPOSED || (at !== "full" && use.used >= at))) return false;
  // Another context, or a conversation started again from an old message: not what was answered.
  const same = answered?.summary === summary && (!use.size || !answered?.size || use.size === answered.size);
  if (answered && same && use.used >= answered.used / GROWN && use.used < answered.used * GROWN) return false;
  // With a small context, what is left after a summary may already be over the limit.
  return start === null || use.used >= start * GROWN;
}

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
