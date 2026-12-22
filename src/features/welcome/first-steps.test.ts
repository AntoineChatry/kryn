import { describe, expect, it } from "vitest";
import type { ProviderModels } from "@/features/sessions/useChatModels";
import type { ModelInfo } from "@/lib/ipc";
import { isWelcome, proposedModel } from "./first-steps";

const group = (id: number, models: Partial<ModelInfo>[] | null) =>
  ({ provider: { id }, models, error: null }) as unknown as ProviderModels;

describe("first steps", () => {
  it("are shown until they are over, to those who have nothing yet", () => {
    expect(isWelcome(null, 0, 0)).toBe(true);
    expect(isWelcome(null, 1, 0)).toBe(true);
    // Someone who used Kryn before the first steps existed.
    expect(isWelcome(null, 1, 1)).toBe(false);
    // Closed before the first request.
    expect(isWelcome(true, 1, 1)).toBe(true);
    expect(isWelcome(false, 0, 0)).toBe(false);
  });

  it("propose a model only when there is a reason to", () => {
    const small = { id: "small", loaded: false, supportsTools: true };
    const other = { id: "other", loaded: false, supportsTools: true };
    expect(proposedModel([group(1, null)], null)).toBe(null);
    expect(proposedModel([group(1, []), group(2, [small])], null)).toEqual({ providerId: 2, model: "small" });
    expect(proposedModel([group(1, [small, other])], null)).toBe(null);
    expect(proposedModel([group(1, [small, other])], { providerId: 1, model: "other" })).toEqual({ providerId: 1, model: "other" });
    // The same name elsewhere is another model.
    expect(proposedModel([group(1, [small, other])], { providerId: 2, model: "other" })).toBe(null);
    const loaded = [small, { id: "deaf", loaded: true, supportsTools: false }, { id: "ready", loaded: true, supportsTools: true }];
    expect(proposedModel([group(1, loaded)], null)).toEqual({ providerId: 1, model: "ready" });
    expect(proposedModel([group(1, [small, { id: "set", loaded: true, supportsTools: null, toolsSetting: true }])], null)?.model).toBe("set");
  });
});
