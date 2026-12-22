import { t } from "@/i18n";
import type { PageErrors } from "@/lib/ipc";
import { quoted } from "@/lib/quoted";
import { visibleLines, visibleText } from "@/lib/tool-calls";

/**
 * The address meant by what the user typed: "5173" is a server of this computer, and a name
 * without a scheme is `https`, except on this computer. `null`: not a web address.
 */
export function webAddress(typed: string): string | null {
  const s = typed.trim();
  if (!s || /\s/.test(s)) return null;
  const local = /^(?:localhost|127(?:\.\d+){3}|\[::1\]|[\w-]+\.localhost)(?=[:/?#]|$)/i;
  const full = /^\d{2,5}(?=[/?#]|$)/.test(s) ? `http://localhost:${s}` : /^[a-z][a-z\d+.-]*:\/\//i.test(s) ? s : `${local.test(s) ? "http" : "https"}://${s}`;
  try {
    const url = new URL(full);
    return (url.protocol === "http:" || url.protocol === "https:") && url.hostname ? url.href : null;
  } catch {
    return null;
  }
}

/** An element chosen in the page. */
export interface PickedElement {
  url: string;
  selector: string;
  /** File where it is written, if a development build says it. */
  source: string;
  /** Components around it, the closest first. */
  components: string[];
  text: string;
  html: string;
  size: string;
  viewport: string;
  styles: [string, string][];
}

/** What the page answered can be anything: only short texts are kept. */
export function readElement(x: unknown): PickedElement | null {
  if (typeof x !== "object" || x === null) return null;
  const o = x as Record<string, unknown>;
  const text = (v: unknown, max: number) => (typeof v === "string" ? v.slice(0, max) : "");
  const n = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? Math.round(v) : 0);
  const html = text(o.html, 4001);
  if (!html) return null;
  const styles = typeof o.styles === "object" && o.styles !== null ? Object.entries(o.styles) : [];
  return {
    url: text(o.url, 501),
    selector: text(o.selector, 401),
    source: text(o.source, 401),
    components: (Array.isArray(o.components) ? o.components : []).slice(0, 8).map((c) => text(c, 61)).filter(Boolean),
    text: text(o.text, 401),
    html,
    size: `${n(o.width)} x ${n(o.height)}`,
    viewport: text(o.viewport, 30),
    styles: styles.slice(0, 12).map(([k, v]) => [k.slice(0, 40), text(v, 100)]),
  };
}

/** The element, as the text of a message: the page wrote it, not the user. */
export function elementMessage(e: PickedElement): string {
  const line = (name: string, value: string) => (value ? [`${name}: ${visibleText(value)}`] : []);
  const content = [
    ...line("Page", e.url),
    ...line("Selector", e.selector),
    ...line("Source", e.source),
    ...line("Components", e.components.join(" < ")),
    ...line("Size", `${e.size} px (window ${e.viewport})`),
    ...line("Style", e.styles.map(([k, v]) => `${k}: ${v}`).join("; ")),
    ...line("Text", e.text.replace(/\s+/g, " ")),
    "HTML:",
    visibleLines(e.html),
  ].join("\n");
  return `${t("preview.elementIntro")}\n\n${quoted(content)}`;
}

/** The errors of the console, as the text of a message: the page wrote them. */
export function errorsMessage(url: string, { errors, more }: PageErrors): string {
  const list = errors.map(({ text, place, times }) => {
    const lines = visibleLines(text) + (place ? `\n    at ${visibleText(place)}` : "");
    return `- ${times > 1 ? `(${times} times) ` : ""}${lines}`;
  });
  const content = [`Page: ${visibleText(url)}`, ...list, ...(more > 0 ? [`- ${more} more`] : [])].join("\n");
  return `${t("preview.errorsIntro")}\n\n${quoted(content)}`;
}

/** Goes with the capture. `width`: of the page, in pixels. */
export function captureMessage(url: string, width: number): string {
  return `${t("preview.captureIntro")}\n\n${quoted(`Page: ${visibleText(url)}\nWidth: ${width} px`)}`;
}
