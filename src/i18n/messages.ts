// Messages of the Rust side are in English, for the model and the history too. The ones
// shown in the interface are recognised and translated here; the others stay in English.
// To translate them: copy fr.messages.json, its keys are the texts of the Rust sources.
import i18next from "i18next";
import es from "./es.messages.json";
import fr from "./fr.messages.json";
import pt from "./pt.messages.json";

export const MESSAGES: Record<string, Record<string, string>> = { fr, es, pt };

const VARIABLE = /\{\w*\}/g;

interface Pattern {
  regex: RegExp;
  translation: string;
}
const compiled = new Map<string, Pattern[]>();

function patterns(language: string): Pattern[] {
  let list = compiled.get(language);
  if (!list) {
    const fixed = (s: string) => s.replace(VARIABLE, "").length;
    list = Object.entries(MESSAGES[language] ?? {})
      // The most precise first.
      .sort(([a], [b]) => fixed(b) - fixed(a))
      .map(([text, translation]) => {
        const parts = text.split(VARIABLE).map((p) => p.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
        return { regex: new RegExp(`^${parts.join("([^]*?)")}$`), translation };
      });
    compiled.set(language, list);
  }
  return list;
}

/** Variables are in the same order in both languages. */
export function translateMessage(text: string, language = i18next.language): string {
  for (const { regex, translation } of patterns(language)) {
    const found = regex.exec(text);
    if (found) {
      let i = 0;
      return translation.replace(VARIABLE, () => found[++i]);
    }
  }
  return text;
}
