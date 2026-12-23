import { expect, it, vi } from "vitest";
import { usePreview } from "./preview";

const kept = vi.hoisted(() => new Map<string, unknown>());
vi.mock("@/lib/settings", () => ({
  KEYS: { previewUrls: "urls" },
  settings: { get: (key: string, absent: unknown) => kept.get(key) ?? absent, set: (key: string, value: unknown) => kept.set(key, value) },
}));

it("opens the whole address, and stores only what is asked", () => {
  const { visit } = usePreview.getState();
  visit(1, "http://localhost:1/");
  visit(2, "http://localhost:2/lab?token=abc", "http://localhost:2/lab");
  expect(usePreview.getState()).toMatchObject({ open: true, visits: 2, urls: { 2: "http://localhost:2/lab?token=abc" } });
  // The same one again, then another project: the token is still not stored.
  visit(2, "http://localhost:2/lab?token=abc", null);
  visit(1, "http://localhost:1/a");
  expect(kept.get("urls")).toEqual({ 1: "http://localhost:1/a", 2: "http://localhost:2/lab" });
  usePreview.getState().load();
  expect(usePreview.getState().urls).toEqual(kept.get("urls"));
});
