// Syntax highlighting with Shiki (docs/DESIGN.md §4.3).
// Fine-grained core + JavaScript regex engine: no WebAssembly, so the CSP needs no
// 'wasm-unsafe-eval'. Languages are loaded on first use (one chunk per language).
import type { GrammarState, HighlighterCore, ThemedToken } from "shiki/core";

/** Both are in each block; globals.css shows that of the theme of the interface. */
const THEMES = { light: "github-light-default", dark: "github-dark-default" } as const;
let highlighter: Promise<HighlighterCore> | null = null;

async function getHighlighter(): Promise<HighlighterCore> {
  highlighter ??= (async () => {
    const [{ createHighlighterCore }, { createJavaScriptRegexEngine }, { bundledThemes }] = await Promise.all([
      import("shiki/core"),
      import("shiki/engine/javascript"),
      import("shiki/themes"),
    ]);
    return createHighlighterCore({
      themes: [bundledThemes[THEMES.light](), bundledThemes[THEMES.dark]()],
      langs: [],
      engine: createJavaScriptRegexEngine(),
    });
  })();
  return highlighter;
}

/** The highlighter with this language, `null` if it does not know it. */
async function forLanguage(lang: string): Promise<{ h: HighlighterCore; key: string } | null> {
  const { bundledLanguages, bundledLanguagesAlias } = await import("shiki/langs");
  const key = lang.toLowerCase();
  const loader =
    (bundledLanguages as Record<string, (typeof bundledLanguages)[keyof typeof bundledLanguages]>)[key] ??
    (bundledLanguagesAlias as Record<string, (typeof bundledLanguages)[keyof typeof bundledLanguages]>)[key];
  if (!loader) return null;
  const h = await getHighlighter();
  const loaded = h.getLoadedLanguages();
  if (!loaded.includes(key)) await h.loadLanguage(loader());
  return { h, key };
}

/**
 * HTML for a code block, or `null` when the language is unknown (shown as plain text).
 * Shiki escapes the code: the result is safe to insert.
 */
export async function highlight(code: string, lang: string): Promise<string | null> {
  const known = await forLanguage(lang);
  return known && known.h.codeToHtml(code, { lang: known.key, themes: THEMES, defaultColor: false });
}

/** Longer lines (minified files) stay without colours. */
const MAX_LINE = 5000;

const escaped = (s: string) => s.replaceAll("&", "&amp;").replaceAll("<", "&lt;");
const span = (k: ThemedToken) =>
  `<span style="${Object.entries(k.htmlStyle ?? {}).map(([name, value]) => `${name}:${value}`).join(";")}">${escaped(k.content)}</span>`;

/**
 * HTML for each part of a long text cut between two lines, nothing when the language is
 * unknown. The colours are those of the whole text. The window can answer between two parts.
 */
export async function* highlightParts(parts: string[], lang: string): AsyncGenerator<string> {
  const known = await forLanguage(lang);
  if (!known) return;
  let grammarState: GrammarState | undefined;
  for (const part of parts) {
    const r = known.h.codeToTokens(part, { lang: known.key, themes: THEMES, defaultColor: false, grammarState, tokenizeMaxLineLength: MAX_LINE });
    grammarState = r.grammarState;
    yield r.tokens.map((line) => line.map(span).join("")).join("\n");
    await new Promise((done) => setTimeout(done));
  }
}
