import { describe, expect, it } from "vitest";
import { outputForAgent } from "./checks";

describe("output of a check given to the agent", () => {
  it("is kept whole when short", () => {
    expect(outputForAgent("a\nb\n\n")).toBe("a\nb");
  });

  it("keeps the end, from the start of a line", () => {
    const lines = Array.from({ length: 50 }, (_, i) => `line ${i}`).join("\n");
    const cut = outputForAgent(lines, 40);
    expect(cut.startsWith("[…]\n")).toBe(true);
    expect(cut.endsWith("line 49")).toBe(true);
    expect(cut.split("\n")[1]).toMatch(/^line \d+$/);
    expect(cut.length).toBeLessThanOrEqual(40 + 4);
  });

  it("cuts in a line when it has no end of line near the cut", () => {
    const cut = outputForAgent("x".repeat(500), 300);
    expect(cut).toBe(`[…]\n${"x".repeat(300)}`);
  });
});
