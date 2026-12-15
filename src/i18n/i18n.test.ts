import { describe, expect, it } from "vitest";
import { LANGUAGES, systemLanguage, t } from ".";

const flatten = (o: object, prefix = ""): [string, string][] =>
  Object.entries(o).flatMap(([k, v]): [string, string][] =>
    typeof v === "string" ? [[prefix + k, v]] : flatten(v, `${prefix}${k}.`),
  );
const marks = (s: string) => [...s.matchAll(/\{\{\w+\}\}|\[\[\w+\]\]/g)].map((m) => m[0]).sort();
// Languages do not all have the same plural forms.
const base = (k: string) => k.replace(/_(zero|one|two|few|many|other)$/, "");

const en = new Map(flatten(LANGUAGES.en.texts).map(([k, v]) => [base(k), marks(v)]));

describe("translations", () => {
  for (const [code, { texts }] of Object.entries(LANGUAGES)) {
    const entries = flatten(texts);
    it(`${code} has every text, with the same variables`, () => {
      expect([...new Set(entries.map(([k]) => base(k)))].sort()).toEqual([...en.keys()].sort());
      for (const [k, v] of entries) {
        expect(v.trim(), k).not.toBe("");
        expect(marks(v), k).toEqual(en.get(base(k)));
      }
    });
    it(`${code} has every plural form it needs`, () => {
      const keys = entries.map(([k]) => k);
      const plural = new Set(keys.filter((k) => k !== base(k)).map(base));
      // "many" (a million and more in French) falls back to "other".
      const forms = new Intl.PluralRules(code).resolvedOptions().pluralCategories.filter((f) => f !== "many");
      for (const k of plural) for (const f of forms) expect(keys).toContain(`${k}_${f}`);
    });
  }

  it("shows names as they are, even with the syntax of i18next", () => {
    for (const name of ["$t(nav.dashboard)", "{{name}}", "<b>&", "a $& b"])
      expect(t("events.projectAdded", { name })).toBe(`Project added: ${name}`);
  });

  it("follows the system language when it exists", () => {
    expect(systemLanguage(["fr-CA", "en"])).toBe("fr");
    expect(systemLanguage(["de-DE", "fr"])).toBe("fr");
    expect(systemLanguage(["ja"])).toBe("en");
  });
});
