import { describe, expect, it } from "vitest";
import { LANGUAGES } from ".";
import { MESSAGES, translateMessage } from "./messages";

const files = import.meta.glob<string>(["../../crates/*/src/**/*.rs", "../../src-tauri/src/**/*.rs"], {
  query: "?raw",
  import: "default",
  eager: true,
});
// Read by the model: the interface shows them as they were sent.
const FOR_THE_MODEL = /\/tools\/|\/(paths|delegation)\.rs$/;
const sources = Object.entries(files)
  .filter(([f]) => !FOR_THE_MODEL.test(f))
  .map(([, text]) => text.split(/#\[cfg\(test\)\]\r?\nmod tests/)[0])
  .join("\n");

const variables = (s: string) => s.match(/\{\w*\}/g) ?? [];

describe("messages of the Rust side", () => {
  const shown = [
    ...sources.matchAll(
      /(?:CoreError::(?:InvalidInput|AlreadyExists|NotFound|Provider)\(|\bbad\(|\bask\(|reason: )\s*(?:format!\(\s*)?"((?:[^"\\]|\\.)+)"/g,
    ),
  ].map((m) => m[1]);

  it("are found in the sources", () => expect(shown.length).toBeGreaterThan(40));

  for (const language of Object.keys(LANGUAGES).filter((l) => l !== "en")) {
    it(`are all translated (${language})`, () => {
      const known = MESSAGES[language] ?? {};
      expect([...new Set(shown)].filter((m) => !(m in known))).toEqual([]);
    });
    it(`have no outdated translation (${language})`, () => {
      for (const [text, translation] of Object.entries(MESSAGES[language] ?? {})) {
        expect(sources.includes(`"${text}"`), text).toBe(true);
        expect(variables(translation), text).toEqual(variables(text));
      }
    });
  }

  it("are translated with their variables", () => {
    expect(translateMessage("Project 4 not found.", "fr")).toBe("Projet 4 introuvable.");
    expect(translateMessage("Folder not found: C:\\a $& (b) (os error 2)", "fr")).toBe(
      "Dossier introuvable : C:\\a $& (b) (os error 2)",
    );
    const http = "http://x:1/v1/models answered HTTP 401";
    expect(translateMessage(`${http} (API key missing or refused): no: key\nx`, "fr")).toBe(
      "http://x:1/v1/models a répondu HTTP 401 (clé API absente ou refusée) : no: key\nx",
    );
    expect(translateMessage(`${http}: {}`, "fr")).toBe("http://x:1/v1/models a répondu HTTP 401 : {}");
  });

  it("stay in English when they are unknown or the language is English", () => {
    expect(translateMessage("database error: x", "fr")).toBe("database error: x");
    expect(translateMessage("Project 4 not found.", "en")).toBe("Project 4 not found.");
  });
});
