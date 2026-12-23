import { afterEach, expect, it } from "vitest";
import { lines } from "@/features/monitoring/History";
import { setLanguage } from "@/i18n";
import type { LogEntry } from "./ipc";
import { describeEntry, entryError, entryStatus, refreshed } from "./log";
import { findShortcut } from "./shortcuts";

afterEach(() => setLanguage("en"));

const entry = (e: Partial<LogEntry>): LogEntry => ({
  ts: "2026-12-17T01:00:00.000Z", source: "tool", id: 1, problem: false, name: "read_file", provider: null, session: null,
  status: "done", error: null, target: null, durationMs: null, input: null, output: null, payload: null, ...e,
});

it("describes each kind of entry", () => {
  expect(describeEntry(entry({ target: "src/a.rs" }))).toEqual({ name: "read_file", detail: "src/a.rs" });
  // A call that was invalid.
  expect(describeEntry(entry({ name: "run_command" }))).toEqual({ name: "run_command", detail: null });
  const command = JSON.stringify({ program: "C:\\bin\\cargo.exe", args: ["test"], cwd: ".", timeout: 60 });
  expect(describeEntry(entry({ name: "run_command", target: command })).detail).toBe("cargo test");
  const move = JSON.stringify({ from: "a.ts", to: "src/b.ts" });
  expect(describeEntry(entry({ name: "move_file", target: move })).detail).toBe("a.ts → src/b.ts");
  const page = JSON.stringify({ site: "https://a.example", address: "https://a.example/x?y=1" });
  expect(describeEntry(entry({ name: "read_web_page", target: page })).detail).toBe("https://a.example/x?y=1");
  const external = JSON.stringify({ server: "Files", tool: "read" });
  expect(describeEntry(entry({ name: "files__read", target: external })).name).toBe("Files · read");
  const answer = entry({ source: "answer", name: "qwen", provider: "Ollama", input: 1200, output: 30 });
  expect(describeEntry(answer)).toEqual({ name: "qwen · Ollama", detail: "1,200 → 30 tokens" });
  expect(describeEntry({ ...answer, output: null }).detail).toBeNull();
  expect(describeEntry(entry({ source: "event", name: "mcp.failed", payload: { name: "Files" } })).name).toBe(
    "MCP server in error: Files",
  );
});

it("keeps the older entries when the first page is read again", () => {
  const at = (id: number) => entry({ id, ts: `2026-12-17T01:00:0${id}.000Z` });
  const ids = (l: LogEntry[]) => l.map((e) => e.id);
  expect(ids(refreshed([at(7), at(6), at(5)], [at(6), at(5), at(4), at(3)]))).toEqual([7, 6, 5, 4, 3]);
  // Same instant: the number decides.
  const same = (id: number) => entry({ id });
  expect(ids(refreshed([same(3), same(2)], [same(2), same(1)]))).toEqual([3, 2, 1]);
  // Entries are missing in between: the list starts again.
  expect(ids(refreshed([at(9), at(8)], [at(5), at(4)]))).toEqual([9, 8]);
  expect(refreshed([], [])).toEqual([]);
});

it("finds the digits on a French keyboard", () => {
  const press = (key: string, code: string) =>
    findShortcut({ key, code, ctrlKey: true, altKey: false, shiftKey: false, metaKey: false } as KeyboardEvent, {})?.id;
  expect(press("&", "Digit1")).toBe("go.dashboard");
  expect(press("à", "Digit0")).toBe("go.logs");
  expect(press("9", "Numpad9")).toBe("go.monitoring");
});

it("translates the errors and the states", () => {
  setLanguage("fr");
  expect(entryError(entry({ source: "answer", error: "Empty message." }))).toBe("Message vide.");
  expect(entryError(entry({ error: "a\u202eb" }))).not.toContain("\u202e");
  expect(entryError(entry({}))).toBeNull();
  expect(entryStatus(entry({ source: "event", status: null }))).toBeNull();
  expect(entryStatus(entry({ status: "denied" }))).toBe("refusé");
});

it("cuts the curve where nothing was measured", () => {
  const p = (at: number, value: number | null) => ({ at, value });
  expect(lines([])).toEqual([]);
  expect(lines([p(0, null), p(60_000, 0), p(62_000, 100), p(90_000, 50), p(120_000, 150)])).toEqual([
    [[50, 100], [expect.closeTo(51.67, 1), 0]],
    [[75, 50]],
    [[100, 0]],
  ]);
});
