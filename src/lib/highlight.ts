// Syntax highlighting with Shiki (docs/DESIGN.md §4.3).
// Fine-grained core + JavaScript regex engine: no WebAssembly, so the CSP needs no
// 'wasm-unsafe-eval'. Languages are loaded on first use (one chunk per language).
import type { HighlighterCore } from "shiki/core";

const THEME = "github-dark-default";
let highlighter: Promise<HighlighterCore> | null = null;

async function getHighlighter(): Promise<HighlighterCore> {
  highlighter ??= (async () => {
    const [{ createHighlighterCore }, { createJavaScriptRegexEngine }, { bundledThemes }] = await Promise.all([
      import("shiki/core"),
      import("shiki/engine/javascript"),
      import("shiki/themes"),
    ]);
    return createHighlighterCore({
      themes: [bundledThemes[THEME]()],
      langs: [],
      engine: createJavaScriptRegexEngine(),
    });
  })();
  return highlighter;
}

/**
 * HTML for a code block, or `null` when the language is unknown (shown as plain text).
 * Shiki escapes the code: the result is safe to insert.
 */
export async function highlight(code: string, lang: string): Promise<string | null> {
  const { bundledLanguages, bundledLanguagesAlias } = await import("shiki/langs");
  const key = lang.toLowerCase();
  const loader =
    (bundledLanguages as Record<string, (typeof bundledLanguages)[keyof typeof bundledLanguages]>)[key] ??
    (bundledLanguagesAlias as Record<string, (typeof bundledLanguages)[keyof typeof bundledLanguages]>)[key];
  if (!loader) return null;
  const h = await getHighlighter();
  const loaded = h.getLoadedLanguages();
  if (!loaded.includes(key)) await h.loadLanguage(loader());
  return h.codeToHtml(code, { lang: key, theme: THEME });
}
