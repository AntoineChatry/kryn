import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import { transformWithOxc } from "vite";

const code = readFileSync("src-tauri/src/commands/preview_sources.js", "utf8").replace(/^\/\/.*\n/gm, "");
const sources = (0, eval)(`(${code})`) as (texts: string[]) => Promise<string[]>;
const at = "http://localhost:5173";

/** A server with these files, whose page is shown. */
function serve(files: Record<string, string>) {
  const asked: string[] = [];
  vi.stubGlobal("location", new URL(`${at}/`));
  vi.stubGlobal("fetch", async (url: string | URL) => {
    asked.push(String(url));
    const file = files[new URL(url).pathname];
    if (file === undefined) throw new TypeError("Failed to fetch");
    return new Response(file);
  });
  return asked;
}
afterEach(() => vi.unstubAllGlobals());

describe("places in the source files", () => {
  const source = "interface A { b: number }\n\n// a comment\nexport function total(a?: A) {\n  return a!.b;\n}\n";

  it("are read in the map of the server", async () => {
    const { code: js, map } = await transformWithOxc(source, "total.ts", { sourcemap: true });
    const lines = js.split("\n");
    const line = lines.findIndex((l) => l.includes("a.b"));
    const place = `${at}/src/total.ts?t=12:${line + 1}:${lines[line].indexOf("a.b") + 1}`;
    expect(line).not.toBe(4);
    serve({ "/src/total.ts": `${js}\n//# sourceMappingURL=total.ts.map`, "/src/total.ts.map": JSON.stringify({ ...map, sources: ["total.ts"] }) });
    expect(await sources([`TypeError: x\n    at total (${place})\n    at ${place}`, place, ""])).toEqual([
      "TypeError: x\n    at total (src/total.ts:5:10)\n    at src/total.ts:5:10",
      "src/total.ts:5:10",
      "",
    ]);
  });

  it("are read in the parts of a map, whatever the name of the source", async () => {
    // One segment: column 0 of the line, first line of the source, column 2.
    const part = (name: string) => ({ version: 3, sources: [name], mappings: "AAAE" });
    const sections = ["webpack://app/./src/a.ts", "turbopack:///[project]/src/b.ts", "F:/app/src/c.ts"].map((n, line) => ({ offset: { line, column: 0 }, map: part(n) }));
    serve({ "/a.js": "1\n//# sourceMappingURL=/a.js.map", "/a.js.map": JSON.stringify({ version: 3, sections }) });
    expect(await sources([1, 2, 3].map((n) => `${at}/a.js:${n}:4`))).toEqual(["src/a.ts:1:3", "src/b.ts:1:3", "F:/app/src/c.ts:1:3"]);
  });

  it("stay as they are without a map that can be read", async () => {
    const asked = serve({ "/no.js": "1", "/lost.js": "//# sourceMappingURL=lost.js.map", "/bad.js": "//# sourceMappingURL=bad.map", "/bad.map": "{}", "/cdn.js": "//# sourceMappingURL=http://cdn/a.map" });
    const texts = ["no", "lost", "bad", "cdn", "gone"].map((n) => `${at}/${n}.js:1:1`).concat(`${at}/:3:4`, "http://cdn/a.js:1:1", `${at}/node_modules/x.js:1:1`, "no place", `${at}/x.png`);
    expect(await sources(texts)).toEqual(texts);
    // Nothing asked to another site, nor twice.
    expect(asked.filter((u) => !u.startsWith(at))).toEqual([]);
    expect(new Set(asked).size).toBe(asked.length);
  });
});
