import { describe, expect, it } from "vitest";
import type { Message } from "@/lib/ipc";
import { answerCost, formatCost, priceOf, providerOf, readCosts, totalCost, type Price } from "./cost";

const price: Price = { model: "Big-1", providerId: null, input: 3, output: 15, cacheRead: 0.3, cacheWrite: 3.75 };
const providers = [{ id: 1, name: "Direct" }, { id: 2, name: "Router" }];
const m = (promptTokens: number | null, completionTokens: number | null, extra = {}) => ({ promptTokens, completionTokens, ...extra });

describe("cost", () => {
  it("counts each kind of token at its price", () => {
    expect(answerCost(m(1_000_000, 0), price)).toBe(3);
    expect(answerCost(m(0, 1_000_000), price)).toBe(15);
    // 600k read from the cache, 100k written to it, 300k plain.
    expect(answerCost(m(1_000_000, 0, { cachedTokens: 600_000, cacheWriteTokens: 100_000 }), price)).toBeCloseTo(0.9 + 0.18 + 0.375);
    expect(answerCost(m(1_000_000, 0, { cachedTokens: 1_000_000 }), { ...price, cacheRead: null })).toBe(3);
  });

  it("does not guess", () => {
    expect(answerCost(m(null, 10), price)).toBeNull();
    expect(answerCost(m(10, null), price)).toBeNull();
    expect(answerCost(m(10, 10), undefined)).toBeNull();
    expect(priceOf([price], " big-1 ", null)).toBe(price);
    expect(priceOf([price], "big-2", 1)).toBeUndefined();
    expect(priceOf([price], null, 1)).toBeUndefined();
  });

  it("prefers the price given for the provider", () => {
    const router = { ...price, providerId: 2, input: 4 };
    expect(priceOf([router, price], "Big-1", 2)).toBe(router);
    expect(priceOf([router, price], "Big-1", 1)).toBe(price);
    expect(priceOf([router, price], "Big-1", null)).toBe(price);
    expect(priceOf([router], "Big-1", 1)).toBeUndefined();
    expect(providerOf(providers, "Router")).toBe(2);
    expect(providerOf(providers, "Renamed")).toBeNull();
  });

  it("sums the answers and counts those left out", () => {
    const msg = (role: string, model: string | null, metrics: unknown, providerName = "Direct") =>
      ({ role, model, metrics, providerName }) as unknown as Message;
    const all = [msg("user", null, null), msg("assistant", "Big-1", m(1_000_000, 0)), msg("assistant", "other", m(5, 5)), msg("assistant", "Big-1", null)];
    expect(totalCost(all, [price], providers)).toEqual({ total: 3, missing: 1 });
    const routed = [msg("assistant", "Big-1", m(1_000_000, 0), "Router")];
    expect(totalCost(routed, [price, { ...price, providerId: 2, input: 4 }], providers).total).toBe(4);
  });

  it("shows small amounts", () => {
    const f = (n: number, d: number) => n.toFixed(d);
    expect(formatCost(0.00423, "$", f)).toBe("0.0042 $");
    expect(formatCost(0.131, "€", f)).toBe("0.131 €");
    expect(formatCost(12.4, "", f)).toBe("12.40");
  });

  it("reads what it can of a stored value", () => {
    expect(readCosts(null).enabled).toBe(false);
    const c = readCosts({ enabled: true, currency: "€", prices: [{ model: "a", input: 1, output: 2 }, { model: "b", input: -1, output: 2 }, 3, { model: "c", providerId: 4, input: 0, output: 0 }] });
    expect(c).toEqual({
      enabled: true,
      currency: "€",
      prices: [
        { model: "a", providerId: null, input: 1, output: 2, cacheRead: null, cacheWrite: null },
        { model: "c", providerId: 4, input: 0, output: 0, cacheRead: null, cacheWrite: null },
      ],
    });
  });
});
