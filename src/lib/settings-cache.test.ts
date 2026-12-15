import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSettingsCache, type SettingsBackend } from "./settings-cache";

function fakeBackend(initial: Record<string, unknown> = {}) {
  const store = new Map(Object.entries(initial));
  const backend: SettingsBackend & { store: Map<string, unknown> } = {
    store,
    list: vi.fn(async (prefix: string) =>
      Object.fromEntries([...store].filter(([k]) => k.startsWith(prefix))),
    ),
    set: vi.fn(async (k: string, v: unknown) => void store.set(k, v)),
    delete: vi.fn(async (k: string) => store.delete(k)),
  };
  return backend;
}

describe("settings cache", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it("loads by prefix and returns fallback for missing keys", async () => {
    const b = fakeBackend({ "ui.density": "comfortable", other: 1 });
    const c = createSettingsCache(b, vi.fn());
    await c.load("ui.");
    expect(c.get("ui.density", "compact")).toBe("comfortable");
    expect(c.get("other", 0)).toBe(0); // not loaded: outside prefix
    expect(c.get("ui.missing", 42)).toBe(42);
  });

  it("updates synchronously and coalesces writes per key", async () => {
    const b = fakeBackend();
    const c = createSettingsCache(b, vi.fn(), 300);
    c.set("ui.layout.main", { sidebar: 10 });
    c.set("ui.layout.main", { sidebar: 20 });
    c.set("ui.density", "compact");
    expect(c.get("ui.layout.main", null)).toEqual({ sidebar: 20 });
    expect(b.set).not.toHaveBeenCalled();

    await vi.advanceTimersByTimeAsync(300);
    expect(b.set).toHaveBeenCalledTimes(2);
    expect(b.store.get("ui.layout.main")).toEqual({ sidebar: 20 });
    expect(b.store.get("ui.density")).toBe("compact");
  });

  it("flush sends pending writes immediately", async () => {
    const b = fakeBackend();
    const c = createSettingsCache(b, vi.fn(), 10_000);
    c.set("k", 1);
    await c.flush();
    expect(b.store.get("k")).toBe(1);
    await vi.advanceTimersByTimeAsync(10_000);
    expect(b.set).toHaveBeenCalledTimes(1); // timer was cancelled
  });

  it("remove cancels a pending write and deletes the key", async () => {
    const b = fakeBackend({ k: 0 });
    const c = createSettingsCache(b, vi.fn(), 300);
    await c.load("");
    c.set("k", 5);
    await c.remove("k");
    await vi.advanceTimersByTimeAsync(300);
    expect(b.set).not.toHaveBeenCalled();
    expect(b.store.has("k")).toBe(false);
    expect(c.get("k", "fallback")).toBe("fallback");
  });

  it("reports backend write errors instead of swallowing them", async () => {
    const b = fakeBackend();
    b.set = vi.fn(async () => {
      throw { code: "db", message: "disk full" };
    });
    const onError = vi.fn();
    const c = createSettingsCache(b, onError, 0);
    c.set("k", 1);
    await vi.advanceTimersByTimeAsync(0);
    expect(onError).toHaveBeenCalledWith("k", { code: "db", message: "disk full" });
  });
});
