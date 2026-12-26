import { expect, it } from "vitest";
import { afterName, allCommands, expand, matching, typedName, written, type SlashCommand } from "./slash";

const kryn = (name: string, text: string | null = `Do ${name}`): SlashCommand => ({ name, description: name, text, from: "kryn" });
const builtIn = [kryn("review"), kryn("check", null), kryn("explain")];

it("puts the templates of the project first when they take a name of Kryn", () => {
  const all = allCommands(builtIn, [{ name: "review", description: "Ours", text: "Our review" }, { name: "deploy", description: "D", text: "D" }]);
  expect(all.map((c) => [c.name, c.from])).toEqual([["check", "kryn"], ["deploy", "project"], ["explain", "kryn"], ["review", "project"]]);
  expect(all.find((c) => c.name === "review")?.text).toBe("Our review");
});

it("adds the skills, which take the name of no command", () => {
  const skill = (name: string): SlashCommand => ({ ...kryn(name), from: "skill" });
  const all = allCommands(builtIn, [], [skill("Review"), skill("PdfTools")]);
  expect(all.map((c) => [c.name, c.from])).toEqual([["check", "kryn"], ["explain", "kryn"], ["PdfTools", "skill"], ["review", "kryn"]]);
  expect(matching("pdf", all).map((c) => c.name)).toEqual(["PdfTools"]);
  expect(written("/pdftools count a.pdf", all)?.args).toBe("count a.pdf");
});

it("follows the name while it is written at the start of the message", () => {
  expect(typedName("/rev", 4)).toBe("rev");
  expect(typedName("/", 1)).toBe("");
  expect(typedName("/review src", 11)).toBeNull();
  expect(typedName("/review src", 3)).toBe("re");
  expect(typedName("a /review", 9)).toBeNull();
  expect(typedName("/x", 0)).toBeNull();
  expect(matching("e", builtIn).map((c) => c.name)).toEqual(["explain", "review", "check"]);
});

it("reads a command written in full, with its arguments", () => {
  expect(written("/review src/a.ts and b", builtIn)).toEqual({ command: builtIn[0], args: "src/a.ts and b" });
  expect(written("  /check\n", builtIn)?.command.name).toBe("check");
  expect(written("/unknown x", builtIn)).toBeNull();
  expect(written("/reviewer", builtIn)).toBeNull();
  expect(written("see /review", builtIn)).toBeNull();
});

it("places the arguments", () => {
  expect(expand("Test $ARGUMENTS well.", "a.ts")).toEqual({ text: "Test a.ts well.", caret: 9 });
  expect(expand("Test $ARGUMENTS well.", "")).toEqual({ text: "Test  well.", caret: 5 });
  expect(expand("Review.", "src")).toEqual({ text: "Review.\n\nsrc", caret: 12 });
  expect(expand("Review.", "")).toEqual({ text: "Review.", caret: 7 });
});

it("keeps what follows the name of an action", () => {
  expect(afterName("/comp", 5, "compact")).toBe("");
  expect(afterName("/compct keep X", 5, "compact")).toBe("keep X");
  expect(afterName("/comp keep X", 3, "compact")).toBe("keep X");
  expect(afterName("/compacthello world", 8, "compact")).toBe("hello world");
});
