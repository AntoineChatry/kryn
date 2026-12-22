import { expect, it } from "vitest";
import { highlight, highlightParts } from "./highlight";
import { languageOf } from "./language";

const all = async (parts: string[], lang: string) => {
  const out: string[] = [];
  for await (const p of highlightParts(parts, lang)) out.push(p);
  return out;
};
/** The colour of each character, spaces apart. */
const seen = (html: string) =>
  [...html.matchAll(/--shiki-light:(#\w+)[^>]*>([^<]*)/g)].flatMap(([, colour, text]) =>
    [...text.replace(/&lt;|&#x3C;/g, "<").replace(/&amp;|&#x26;/g, "&").replace(/\s/g, "")].map((c) => `${c} ${colour}`),
  );

it("a text coloured in parts has the colours of the whole", async () => {
  const lines = ["/* a comment", "on <two> parts & more */", "const a = `x${1}", "y`;"];
  // Without the colour of the block itself.
  const whole = seen((await highlight(lines.join("\n"), "ts"))!.replace(/^<pre[^>]*>/, ""));
  const parts = await all([lines[0], lines.slice(1, 3).join("\n"), lines[3]], "ts");
  expect(seen(parts.join("\n"))).toEqual(whole);
  expect(new Set(whole.map((c) => c.split(" ")[1])).size).toBeGreaterThan(2);
  expect(parts[1]).toContain("on &lt;two> parts &amp; more */");
});

it("an unknown language has no colours", async () => {
  expect(await all(["a"], "nothing")).toEqual([]);
  expect(await highlight("a", "nothing")).toBeNull();
});

it("the language of a file is found by its name", async () => {
  const of = { "src/a.rs": "rs", "a/Dockerfile": "docker", "x.H": "c", ".env.example": "dotenv", "Cargo.lock": "toml", LICENSE: "", ".gitignore": "gitignore" };
  for (const [file, lang] of Object.entries(of)) expect(languageOf(file), file).toBe(lang);
  for (const lang of ["docker", "make", "cmake", "xml", "python", "c", "cpp", "powershell", "elixir", "ocaml", "perl", "ini", "diff", "groovy", "solidity", "dotenv", "toml"]) expect(await all(["a"], lang), lang).toHaveLength(1);
});
