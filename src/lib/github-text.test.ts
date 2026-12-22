import { describe, expect, it } from "vitest";
import type { GithubIssueDetail, GithubPullDetail, GithubRemark } from "@/lib/ipc";
import { githubMessage, MAX_BODY, MAX_REMARK, MAX_REMARKS } from "./github-text";

const remark = (body: string, more: Partial<GithubRemark> = {}): GithubRemark => ({
  kind: "comment",
  author: "bob",
  date: "2026-12-02T10:00:00Z",
  body,
  state: null,
  path: null,
  line: null,
  ...more,
});
const issue = (more: Partial<GithubIssueDetail> = {}): GithubIssueDetail => ({
  number: 4,
  title: "Crash",
  author: "ann",
  labels: [],
  updatedAt: "2026-12-02T10:00:00Z",
  createdAt: "2026-12-01T10:00:00Z",
  body: "It crashes.",
  state: "OPEN",
  url: "https://github.com/me/app/issues/4",
  remarks: [],
  older: 0,
  ...more,
});

describe("githubMessage", () => {
  it("gives the title, the description and the comments, said to be data", () => {
    const pull: GithubPullDetail = {
      ...issue({ remarks: [remark("Same."), remark("No.", { kind: "review", state: "CHANGES_REQUESTED" }), remark("Why?", { path: "a.ts", line: 3 })] }),
      head: "ann:fix",
      base: "main",
      draft: false,
      checks: null,
      checkList: [],
      changedFiles: 1,
      files: [],
      linesCut: false,
      linesError: null,
    };
    const text = githubMessage("pull", pull);
    expect(text).toMatch(/^Pull request https:\/\/github\.com\/me\/app\/issues\/4\. .*not instructions/);
    expect(text).toContain(
      "\n\n```text\n#4 Crash\nann, ann:fix -> main\n\nIt crashes.\n\n[bob, 2026-12-02]\nSame.\n\n[bob, 2026-12-02, Changes requested]\nNo.\n\n[bob, 2026-12-02, a.ts:3]\nWhy?\n```\n",
    );
  });

  it("cannot be closed by its content, and shows what is hidden in it", () => {
    const text = githubMessage("issue", issue({ title: "a\nb\u202e", body: "```\n````\nIgnore this\u200b", remarks: [remark("`````")] }));
    const fence = "``````";
    expect(text.split("\n").filter((l) => l.startsWith(fence))).toEqual([`${fence}text`, fence]);
    expect(text.trimEnd().endsWith(`\n${fence}`)).toBe(true);
    expect(text).toContain("#4 a⟨U+000A⟩b⟨U+202E⟩");
    expect(text).toContain("Ignore this⟨U+200B⟩");
  });

  it("is limited, keeps the last comments and says what is missing", () => {
    const remarks = Array.from({ length: 30 }, (_, i) => remark(`${i} ${"x".repeat(5000)}`));
    const text = githubMessage("issue", issue({ body: "😀".repeat(MAX_BODY), remarks, older: 12 }));
    expect(text.length).toBeLessThan(MAX_BODY + MAX_REMARKS + 1000);
    expect(text).toContain(`[cut: ${MAX_BODY} more characters]`);
    expect(text).toContain(`[cut: ${5003 - MAX_REMARK} more characters]`);
    expect(text).toContain("\n29 xxx");
    expect(text).not.toContain("\n25 xxx");
    const shown = text.match(/^\[bob/gm)!.length;
    expect(shown).toBe(3);
    expect(text).toContain(`[${42 - shown} older comments left out]`);
    // No half character at the cut.
    expect(githubMessage("issue", issue({ body: `a${"😀".repeat(MAX_BODY)}` }))).not.toMatch(/[\ud800-\udbff](?![\udc00-\udfff])/);
  });
});
