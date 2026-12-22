// Estimated cost of the answers, from the prices the user gives (Settings). Kryn knows no price.
import type { Message, Metrics } from "@/lib/ipc";

/** Per million tokens. Without a cache price, those tokens cost the price of the input. */
export interface Price {
  model: string;
  /** `null`: at every provider, unless another price names it. */
  providerId: number | null;
  input: number;
  output: number;
  cacheRead: number | null;
  cacheWrite: number | null;
}

export interface Costs {
  enabled: boolean;
  /** Shown after the amount, e.g. "$" or "€". */
  currency: string;
  prices: Price[];
}

export const NO_COSTS: Costs = { enabled: false, currency: "$", prices: [] };

/**
 * The price of a model (same name, case ignored) at a provider: the one given for that
 * provider, otherwise the one for every provider. `providerId`: `null` if it is unknown.
 */
export function priceOf(prices: Price[], model: string | null, providerId: number | null): Price | undefined {
  if (model === null) return undefined;
  const same = prices.filter((p) => p.model.trim().toLowerCase() === model.trim().toLowerCase());
  return same.find((p) => p.providerId !== null && p.providerId === providerId) ?? same.find((p) => p.providerId === null);
}

/** The provider of an answer, found by the name it had: `null` if none has it now. */
export const providerOf = (providers: { id: number; name: string }[], name: string | null) =>
  providers.find((p) => p.name === name)?.id ?? null;

/** `null`: no price for the model, or the server did not give the tokens. */
export function answerCost(m: Pick<Metrics, "promptTokens" | "completionTokens" | "cachedTokens" | "cacheWriteTokens">, price: Price | undefined): number | null {
  if (!price || m.promptTokens === null || m.completionTokens === null) return null;
  const read = m.cachedTokens ?? 0;
  const written = m.cacheWriteTokens ?? 0;
  const plain = Math.max(m.promptTokens - read - written, 0);
  const total =
    plain * price.input + read * (price.cacheRead ?? price.input) + written * (price.cacheWrite ?? price.input) + m.completionTokens * price.output;
  return total / 1_000_000;
}

/** Sum of the answers; `missing`: answers whose cost is unknown, left out of the sum. */
export function totalCost(answers: Pick<Message, "providerName" | "model" | "metrics">[], prices: Price[], providers: { id: number; name: string }[]): { total: number; missing: number } {
  let total = 0;
  let missing = 0;
  for (const m of answers) {
    if (!m.metrics) continue;
    const c = answerCost(m.metrics, priceOf(prices, m.model, providerOf(providers, m.providerName)));
    if (c === null) missing++;
    else total += c;
  }
  return { total, missing };
}

/** Enough figures to see a small amount: 0.0042, 0.13, 12.40. */
export function formatCost(amount: number, currency: string, format: (n: number, digits: number) => string): string {
  const digits = amount === 0 || amount >= 1 ? 2 : amount >= 0.01 ? 3 : 4;
  return `${format(amount, digits)} ${currency}`.trim();
}

/** A stored value from an older version or damaged: what can be read of it. */
export function readCosts(x: unknown): Costs {
  if (typeof x !== "object" || x === null) return NO_COSTS;
  const o = x as Record<string, unknown>;
  const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : null);
  const prices = (Array.isArray(o.prices) ? o.prices : []).flatMap((p): Price[] => {
    if (typeof p !== "object" || p === null) return [];
    const q = p as Record<string, unknown>;
    const input = num(q.input);
    const output = num(q.output);
    if (typeof q.model !== "string" || input === null || output === null) return [];
    const providerId = typeof q.providerId === "number" && Number.isInteger(q.providerId) ? q.providerId : null;
    return [{ model: q.model, providerId, input, output, cacheRead: num(q.cacheRead), cacheWrite: num(q.cacheWrite) }];
  });
  return {
    enabled: o.enabled === true,
    currency: typeof o.currency === "string" ? o.currency.slice(0, 8) : NO_COSTS.currency,
    prices,
  };
}
