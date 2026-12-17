// Translations. To add a language: copy en.json, translate it, add it to LANGUAGES.
// i18n.test.ts checks that every file has the same texts and variables.
import i18next, { t } from "i18next";
import en from "./en.json";
import es from "./es.json";
import fr from "./fr.json";
import pt from "./pt.json";

export const LANGUAGES = {
  en: { name: "English", texts: en },
  fr: { name: "Français", texts: fr },
  es: { name: "Español", texts: es },
  pt: { name: "Português", texts: pt },
};
export type Language = keyof typeof LANGUAGES;

declare module "i18next" {
  interface CustomTypeOptions {
    resources: { translation: typeof en };
  }
}

export const isLanguage = (v: unknown): v is Language => typeof v === "string" && Object.hasOwn(LANGUAGES, v);

/** Language of the system if it is available, English otherwise. */
export function systemLanguage(preferred: readonly string[] = navigator.languages): Language {
  return preferred.map((l) => l.split("-")[0].toLowerCase()).find(isLanguage) ?? "en";
}

/** Texts are bundled: the change is immediate. Components read them when they render, see App.tsx. */
export function setLanguage(l: Language) {
  void i18next.changeLanguage(l);
  if (typeof document !== "undefined") document.documentElement.lang = l;
}

void i18next.init({
  lng: "en",
  fallbackLng: "en",
  initAsync: false,
  interpolation: { escapeValue: false }, // React escapes
  resources: Object.fromEntries(Object.entries(LANGUAGES).map(([k, v]) => [k, { translation: v.texts }])),
});

/** Number in the current language. */
export const formatNumber = (n: number, maximumFractionDigits = 0) =>
  n.toLocaleString(i18next.language, { maximumFractionDigits });

/** "12%", or "12 %" in French. */
export const formatPercent = (n: number) => (n / 100).toLocaleString(i18next.language, { style: "percent" });

// Dates are only figures: they keep the format of the system.
export const formatTime = (iso: string) =>
  new Date(iso).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });

export const formatDateTime = (iso: string) => new Date(iso).toLocaleString();

export { t };
