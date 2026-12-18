import { describe, expect, it } from "vitest";
import { mentioned, suggestions } from "./mention";

const agents = [
  { id: 1, name: "Code" },
  { id: 2, name: "Code Reviewer" },
  { id: 3, name: "Équipe" },
];
const who = (text: string, own: number | null = null) => mentioned(text, agents, own)?.id ?? null;

describe("agent named in a message", () => {
  it("is found anywhere, whatever the case", () => {
    expect(who("@code look")).toBe(1);
    expect(who("look at this, @Code Reviewer: is it right?")).toBe(2);
    expect(who("a\n@équipe")).toBe(3);
    expect(who("(@Code)")).toBe(1);
    expect(who("ask @Code.")).toBe(1);
    expect(who("@nobody then @Code and @Équipe")).toBe(1);
  });

  it("is not an address, a package or a longer word", () => {
    for (const text of ["me@code", "@code/ui", "@coder", "@code-x", "@code.org", "code", "@", ""]) expect(who(text)).toBeNull();
  });

  it("is nobody else when it is that of the session", () => {
    expect(who("@Code look", 1)).toBeNull();
  });

  it("is proposed while its name is written", () => {
    const names = (text: string, own: number | null = null) => suggestions(text, text.length, agents, own)?.agents.map((a) => a.id);
    expect(names("hi @")).toEqual([1, 2, 3]);
    expect(names("hi @", 1)).toEqual([2, 3]);
    expect(names("@code r")).toEqual([2]);
    expect(names("@code")).toEqual([1, 2]);
    for (const text of ["@Code Reviewer", "@Code Reviewer look", "me@co", "@x", "hi"]) expect(names(text)).toBeUndefined();
    expect(suggestions("a @co b", 5, agents, null)?.start).toBe(2);
  });
});
