import { describe, expect, it } from "vitest";
import { commandLine, exitCode, hasDiff, parseAgy, parseCommand, pageText, parseExternal, parsePage, summarizeArgs, visibleText, sessionFiles } from "./tool-calls";

describe("parseExternal", () => {
  it("only reads the calls to MCP servers", () => {
    expect(parseExternal({ tool: "a__b", target: '{"server":"a","id":1,"tool":"b"}' })).toMatchObject({ server: "a", tool: "b" });
    expect(parseExternal({ tool: "a__b", target: null })).toBeNull();
    expect(parseExternal({ tool: "read_file", target: "a__b" })).toBeNull();
  });
});

describe("parseAgy", () => {
  it("holds with whatever Antigravity said", () => {
    expect(parseAgy({ tool: "agy:write_file", args: { title: "Edit", input: { a: 1 }, changes: [{ path: "a.txt" }], cut: true } })).toEqual({
      name: "write_file", title: "Edit", input: { a: 1 }, changes: ["a.txt"], cut: true, special: false, lasting: false, asked: false,
    });
    expect(parseAgy({ tool: "agy:other", args: {} })).toEqual({ name: "other", title: null, input: undefined, changes: [], cut: false, special: false, lasting: false, asked: false });
  });
});

describe("parsePage", () => {
  it("only reads the calls about a page, with their address on the web", () => {
    expect(parsePage({ tool: "web_preview", target: '{"site":"http://localhost:5173"}' })).toEqual({ site: "http://localhost:5173" });
    expect(parsePage({ tool: "read_web_page", target: '{"address":"https://a.example/b?c=1","site":"https://a.example"}' })?.address).toBe("https://a.example/b?c=1");
    expect(parsePage({ tool: "read_web_page", target: null })).toBeNull();
    const act = (a: object) => pageText(parsePage({ tool: "web_preview_act", target: JSON.stringify({ site: "http://localhost:5173", ...a }) })!);
    expect(act({ action: "fill", element: 'text field "Name"', value: "Ada" })).toBe('fill text field "Name" "Ada"');
    expect(act({ action: "fill", element: 'text field "Name"', value: "" })).toBe('fill text field "Name" ""');
    expect(act({ action: "click", element: 'button "Buy"', value: null })).toBe('click button "Buy"');
    const search = parsePage({ tool: "search_web", target: '{"query":"rust","site":"https://mcp.parallel.ai"}' });
    expect(search && [search.site, pageText(search)]).toEqual(["https://mcp.parallel.ai", "rust"]);
    expect(parsePage({ tool: "read_file", target: "{}" })).toBeNull();
  });
});

describe("summarizeArgs", () => {
  it("shows the values of an object", () => {
    expect(summarizeArgs({ path: "src", depth: 2 })).toBe("src 2");
    expect(summarizeArgs({})).toBe("");
  });

  it("shows invalid arguments as the model wrote them", () => {
    expect(summarizeArgs('{"path": "sr')).toBe('{"path": "sr');
    expect(summarizeArgs([1, 2])).toBe("1 2");
    expect(summarizeArgs(null)).toBe("null");
  });
});

describe("commands", () => {
  const call = (target: string | null, result: string | null = null, status = "done") => ({ tool: "run_command", target, result, status });

  it("are shown with their arguments clearly separated", () => {
    const target = JSON.stringify({ program: "C:\\Node\\npm.cmd", args: ["run", "a b", "", 'x"y', "--p=1", "\u202e"], cwd: ".", timeout: 120 });
    expect(commandLine(parseCommand(call(target))!)).toBe('npm run "a b" "" "x\\"y" --p=1 "⟨U+202E⟩"');
    expect(parseCommand(call(null))).toBeNull();
    expect(parseCommand({ tool: "read_file", target: "a.txt" })).toBeNull();
  });

  it("have an exit code when they ended by themselves", () => {
    expect(exitCode(call(null, "Exit code: 0 (1.2 s)\nok"))).toBe(0);
    expect(exitCode(call(null, "Exit code: -1073741510 (1.2 s)\n"))).toBe(-1073741510);
    expect(exitCode(call(null, "Exit code: 0 (1 s)", "cancelled"))).toBeNull();
    expect(exitCode(call(null, "Output\nExit code: 0 (1 s)"))).toBeNull();
  });
});

describe("visibleText", () => {
  it("shows invisible and reordering characters, and leaves the rest", () => {
    expect(visibleText("run\u202etxt.bat\u200b\ufeff\r")).toBe("run⟨U+202E⟩txt.bat⟨U+200B⟩⟨U+FEFF⟩⟨U+000D⟩");
    expect(visibleText("a\ufe0f\u{e0101}\u3164 ❤\ufe0f 1\ufe0f\u20e3")).toBe("a⟨U+FE0F⟩⟨U+E0101⟩⟨U+3164⟩ ❤\ufe0f 1\ufe0f\u20e3");
    expect(visibleText("\tété = 'à'; // 日本 😀")).toBe("\tété = 'à'; // 日本 😀");
  });
});

describe("hasDiff", () => {
  it("is false for a move and a deletion that was not done", () => {
    const gone = [{ path: "a", kind: "deleted" as const, kept: true }];
    expect(hasDiff({ tool: "delete_file", files: gone })).toBe(true);
    expect(hasDiff({ tool: "delete_file", files: [] })).toBe(false);
    expect(hasDiff({ tool: "move_file", files: gone })).toBe(false);
    expect(hasDiff({ tool: "write_file", files: [] })).toBe(true);
  });
});

describe("sessionFiles", () => {
  const call = (tool: string, target: string | null, status: "done" | "denied" | "interrupted" = "done", undoneAt: string | null = null, undoable = false) => ({ tool, target, status, undoneAt, undoable });
  it("lists each file once, without refused nor undone changes", () => {
    const files = sessionFiles([
      call("read_file", "b.ts"),
      call("read_file", "b.ts"),
      call("read_file", ".env", "denied"),
      call("edit_file", "b.ts"),
      call("edit_file", "a.ts"),
      call("edit_file", "a.ts", "done", "2026-12-16"),
      call("write_file", "new.ts", "done", "2026-12-16"),
      call("write_file", "no.ts", "denied"),
      call("write_file", "maybe.ts", "interrupted", null, true),
      call("delete_file", "gone.ts"),
      call("move_file", '{"from":"old.ts","to":"src/new.ts"}'),
      call("move_file", null, "denied"),
      call("search_code", "."),
    ]);
    expect(files).toEqual({ read: ["b.ts"], changed: ["a.ts", "b.ts", "gone.ts", "maybe.ts", "old.ts", "src/new.ts"] });
  });
});
