import { describe, expect, it } from "vitest";
import type { CheckRun } from "@/lib/ipc";
import { failureMessage, shownOutput } from "./ProjectCheck";

const run = (output: string, extra: Partial<CheckRun> = {}): CheckRun => ({
  command: "npm test",
  passed: false,
  ending: "exited",
  exitCode: 1,
  durationMs: 1200,
  output,
  ...extra,
});

describe("failure given to the agent", () => {
  it("names the command and the exit code, with the output in a block", () => {
    expect(failureMessage(run("\nFAIL math\n"))).toBe(
      "The check `npm test` failed (exit code 1). Here is its output:\n\n```\nFAIL math\n```\n\nFind the cause and fix it.",
    );
    expect(failureMessage(run("x", { ending: "timedOut", exitCode: null }))).toContain("failed (time limit reached)");
  });

  it("uses a fence longer than the backticks of the output", () => {
    const m = failureMessage(run("expected ```` here"));
    expect(m).toContain("\n`````\nexpected ```` here\n`````\n");
  });
});

describe("output shown", () => {
  it("puts the note about .kryn/project.toml in the language of the interface", () => {
    const note = "Note: the environment of .kryn/project.toml was not applied: the user has not approved this version of the file in Kryn.";
    expect(shownOutput(`${note}\nC:\\Python27\\python.exe`)).toBe(
      "The environment of .kryn/project.toml was not applied: the user has not approved this version of the file in Kryn.\nC:\\Python27\\python.exe",
    );
    expect(shownOutput("plain")).toBe("plain");
  });
});
