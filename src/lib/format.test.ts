import { afterEach, describe, expect, it } from "vitest";
import { setLanguage } from "@/i18n";
import { describeEvent, formatBytes, formatContext, formatShare, gitSummary, relativeTime, formatElapsed } from "./format";

afterEach(() => setLanguage("en"));

describe("describeEvent", () => {
  it("labels known project events", () => {
    expect(describeEvent({ kind: "project.added", payload: { name: "app" } })).toBe(
      "Project added: app",
    );
    expect(describeEvent({ kind: "project.removed", payload: { name: "app" } })).toBe(
      "Project removed from the list: app",
    );
  });

  it("labels session events", () => {
    expect(describeEvent({ kind: "session.created", payload: { id: 1, model: "qwen2.5:3b" } })).toBe(
      "Session created (qwen2.5:3b)",
    );
    expect(describeEvent({ kind: "session.deleted", payload: { id: 1, title: "Try" } })).toBe(
      "Session deleted: Try",
    );
  });
  it("labels checks of the project", () => {
    expect(describeEvent({ kind: "check.ran", payload: { command: "npm test", passed: true } })).toBe("Check passed: npm test");
    expect(describeEvent({ kind: "check.ran", payload: { command: "npm test", passed: false } })).toBe("Check failed: npm test");
    expect(describeEvent({ kind: "project.check_set", payload: { id: 1, check: { command: "cargo test", timeoutS: 600 } } })).toBe(
      "Check command of the project: cargo test",
    );
    expect(describeEvent({ kind: "project.check_set", payload: { id: 1, check: null } })).toBe("Check command of the project removed");
  });
  it("labels exchanges with the server", () => {
    expect(describeEvent({ kind: "git.pushed", payload: { name: "app", upstream: "origin/main", commits: 2 } })).toBe(
      "2 commits of app sent to origin/main",
    );
    expect(describeEvent({ kind: "git.pulled", payload: { name: "app", upstream: "origin/main", commits: 1 } })).toBe(
      "1 commit brought into app from origin/main",
    );
  });
  it("falls back to the raw kind", () => {
    expect(describeEvent({ kind: "something.new", payload: {} })).toBe("something.new");
    expect(describeEvent({ kind: "project.opened", payload: null })).toBe("Project opened: ?");
  });
});

describe("relativeTime", () => {
  const now = Date.parse("2026-12-15T12:00:00Z");
  it("formats ranges", () => {
    expect(relativeTime(null, now)).toBe("never");
    expect(relativeTime("2026-12-15T11:59:30Z", now)).toBe("just now");
    expect(relativeTime("2026-12-15T11:55:00Z", now)).toBe("5 min ago");
    expect(relativeTime("2026-12-15T09:00:00Z", now)).toBe("3 h ago");
    expect(relativeTime("2026-12-13T12:00:00Z", now)).toBe("2 d ago");
  });
  it("never shows negative durations", () => {
    expect(relativeTime("2026-12-15T12:05:00Z", now)).toBe("just now");
  });
});

describe("gitSummary", () => {
  const base = {
    state: "repo" as const,
    toplevel: "C:\\p",
    branch: "main",
    head: "abc1234",
    upstream: null,
    ahead: null,
    behind: null,
    changed: 0,
    conflicted: 0,
    untracked: 0,
  };
  it("shows branch and only non-zero counts", () => {
    expect(gitSummary(base)).toBe("main");
    expect(gitSummary({ ...base, changed: 2, untracked: 1 })).toBe(
      "main · 2 changed · 1 untracked",
    );
    setLanguage("fr");
    expect(gitSummary({ ...base, changed: 2, untracked: 1 })).toBe("main · 2 modifiés · 1 non suivi");
  });
  it("handles detached head and non-repos", () => {
    expect(gitSummary({ ...base, branch: null })).toBe("detached @ abc1234");
    expect(gitSummary({ state: "notARepo" })).toBe("not a git repository");
    expect(gitSummary({ state: "unavailable", reason: "x" })).toBe("git unavailable");
  });
});

describe("formatBytes / formatContext", () => {
  it("uses decimal units, written as in the language", () => {
    expect(formatBytes(null)).toBe("—");
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(84106624)).toBe("84.1 MB");
    expect(formatBytes(4683087332)).toBe("4.7 GB");
    expect(formatBytes(274302450)).toBe("274 MB");
    setLanguage("fr");
    expect(formatBytes(84106624)).toBe("84,1 Mo");
  });
  it("shows contexts in k tokens", () => {
    expect(formatContext(null)).toBe("—");
    expect(formatContext(32768)).toBe("32k");
    expect(formatContext(131072)).toBe("128k");
    expect(formatContext(512)).toBe("512");
  });
});

describe("formatShare", () => {
  it("gives the part of the total", () => {
    expect(formatShare(10318, 10339)).toBe("10,318 (100%)");
    expect(formatShare(0, 1200)).toBe("0 (0%)");
    expect(formatShare(300, null)).toBe("300");
    setLanguage("fr");
    expect(formatShare(300, 1200)).toBe("300 (25 %)");
  });
});

describe("formatElapsed", () => {
  it("formats minutes and hours", () => {
    expect(formatElapsed(0)).toBe("00:00");
    expect(formatElapsed(102_400)).toBe("01:42");
    expect(formatElapsed(3_723_000)).toBe("1:02:03");
    expect(formatElapsed(-5)).toBe("00:00");
  });
});
