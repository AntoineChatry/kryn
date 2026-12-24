import type { Message, ProviderRuntime } from "@/lib/ipc";

/** Share of the context from which the user is warned, in percent. */
export const NEARLY_FULL = 80;

export interface ContextUse {
  /** Tokens counted by the server for the last answer: what was sent, then what was generated. */
  used: number;
  /** Context the model has, `null` if nobody says. */
  size: number | null;
  /** `null` without a size. May be over 100: some servers go on generating. */
  percent: number | null;
  /** The server was sent less than before although the history only grows: it left the beginning out. */
  cut: boolean;
  /** An answer failed or was stopped since: what was sent for it is not counted. */
  uncounted: boolean;
}

/**
 * What the conversation takes in the context of the model; `null` until a server has counted it.
 *
 * `maximum`: what the model can have. Only taken for the context when the server does not say what it
 * has loaded (remote APIs): a local server usually loads much less. `summary`: id of the one
 * that the requests start from; what was counted with another one, or without, says nothing.
 */
export function contextUse(
  messages: Message[],
  model: string,
  runtime: ProviderRuntime | undefined,
  maximum: number | null,
  summary?: number,
): ContextUse | null {
  const counted = messages.filter((m) => m.role === "assistant" && m.metrics?.promptTokens != null && m.metrics.summary === summary);
  const last = counted.at(-1);
  const metrics = last?.metrics;
  if (!last || metrics?.promptTokens == null) return null;
  const used = metrics.promptTokens + (metrics.completionTokens ?? 0);
  const numCtx = last.model === model ? metrics.params?.numCtx : undefined;
  // Ollama loads no more than the maximum.
  const asked = numCtx && maximum ? Math.min(numCtx, maximum) : numCtx;
  const size = !runtime?.reachable
    ? null
    : runtime.loaded
      ? (runtime.loaded.find((m) => m.id === model)?.contextLength ?? asked ?? null)
      : maximum;
  // Kryn also makes room, by no longer sending old results: only compared since then.
  // Another agent has other tools.
  const removed = messages.flatMap((m) => m.toolCalls.map((c) => c.removedAt ?? "")).reduce((a, b) => (a > b ? a : b), "");
  const same = counted.filter((m) => m.model === last.model && m.agent?.id === last.agent?.id && m.createdAt >= removed);
  const most = Math.max(...same.map((m) => m.metrics?.promptTokens ?? 0));
  return {
    used,
    size,
    percent: size ? Math.round((used / size) * 100) : null,
    // A little less is normal: the tools or the level may have changed.
    cut: !!runtime?.loaded && metrics.promptTokens < most * 0.9,
    uncounted: messages.slice(messages.indexOf(last) + 1).some((m) => m.role === "assistant" && m.status !== "streaming" && m.metrics?.promptTokens == null),
  };
}
