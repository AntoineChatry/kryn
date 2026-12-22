import { describe, expect, it } from "vitest";
import { filesNamed, foldersOf, mentioned, suggestions, typedFile } from "./mention";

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

describe("file named in a message", () => {
  const part = (text: string) => typedFile(text, text.length, agents)?.name;

  it("is looked for while a part of its path is written", () => {
    expect(part("see @")).toBe("");
    expect(part("see @Src\\Lib")).toBe("src/lib");
    expect(part("(@men")).toBe("men");
    for (const text of ["me@co", "@men tion", "see", "@code", "@Équipe"]) expect(part(text)).toBeUndefined();
    expect(typedFile("a @me b", 5, agents)).toEqual({ start: 2, name: "me" });
  });

  it("is proposed by its name first, then by its folders", () => {
    const files = ["docs/mention/notes.md", "src/a/Mention.tsx", "src/mention.ts", "src/old-mention.ts", "README.md"];
    expect(filesNamed(files, "mention")).toEqual(["src/mention.ts", "src/a/Mention.tsx", "src/old-mention.ts", "docs/mention/notes.md"]);
    expect(filesNamed(files, "a/men")).toEqual(["src/a/Mention.tsx"]);
    expect(filesNamed(files, "")[0]).toBe("README.md");
    expect(filesNamed(files, "", 2)).toHaveLength(2);
    expect(filesNamed(files, "absent")).toEqual([]);
  });

  it("may be a folder", () => {
    const folders = foldersOf(["docs/mention/notes.md", "docs/a.md", "README.md"]);
    expect(folders).toEqual(["docs/", "docs/mention/"]);
    expect(filesNamed([...folders, "docs/mention/notes.md", "mention.md"], "mention")).toEqual(["mention.md", "docs/mention/", "docs/mention/notes.md"]);
    expect(filesNamed(folders, "docs/")).toEqual(["docs/", "docs/mention/"]);
  });
});
