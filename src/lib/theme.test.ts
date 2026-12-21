import { afterEach, describe, expect, it, vi } from "vitest";
import { isThemeChoice, resolveTheme } from "./theme";

const windowsDark = (dark: boolean) => vi.stubGlobal("window", { matchMedia: () => ({ matches: dark }) });

describe("theme", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("follows Windows only for the system choice", () => {
    windowsDark(false);
    expect(resolveTheme("system")).toBe("light");
    expect(resolveTheme("graphite")).toBe("graphite");
    windowsDark(true);
    expect(resolveTheme("system")).toBe("night");
    expect(resolveTheme("light")).toBe("light");
  });

  it("ignores a damaged stored setting", () => {
    for (const bad of [null, "dark", 3, {}]) expect(isThemeChoice(bad)).toBe(false);
    expect(isThemeChoice("night")).toBe(true);
  });
});
