import { describe, expect, it } from "vitest";
import type { DiffLine } from "@/lib/ipc";
import { notesMessage, sameLine, type DiffNote } from "./diff-notes";

const line = (kind: DiffLine["kind"], old: number | null, now: number | null, text: string): DiffLine => ({
  kind,
  old,
  new: now,
  text,
  ending: "lf",
});

describe("notesMessage", () => {
  it("gives each comment with its file, line and code, files and lines in order", () => {
    const notes: DiffNote[] = [
      { path: "src/b.ts", line: line("add", null, 9, "let x = 1;"), text: " Use const. " },
      { path: "src/a.ts", line: line("context", 4, 5, "run();"), text: "Why here?" },
      { path: "src/b.ts", line: line("del", 3, null, "check();"), text: "Keep the check." },
    ];
    expect(notesMessage(notes)).toBe(
      [
        "My comments on the changes:",
        "",
        "src/a.ts, line 5:\n```diff\n  run();\n```\nWhy here?",
        "",
        "src/b.ts, removed line 3:\n```diff\n- check();\n```\nKeep the check.",
        "",
        "src/b.ts, line 9:\n```diff\n+ let x = 1;\n```\nUse const.",
      ].join("\n"),
    );
  });

  it("uses a fence longer than the backticks of the line", () => {
    const text = notesMessage([{ path: "a.md", line: line("add", null, 1, "```js"), text: "Close it." }]);
    expect(text).toContain("````diff\n+ ```js\n````\n");
  });
});

describe("sameLine", () => {
  it("tells a removed line from an added one with the same number", () => {
    const del = { path: "a", line: line("del", 3, null, "x") };
    const add = { path: "a", line: line("add", null, 3, "x") };
    expect(sameLine(del, add)).toBe(false);
    expect(sameLine(del, { path: "a", line: line("del", 3, null, "y") })).toBe(true);
    expect(sameLine(del, { path: "b", line: line("del", 3, null, "x") })).toBe(false);
  });
});
