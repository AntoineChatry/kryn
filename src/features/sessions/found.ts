import { type RefObject, useEffect } from "react";
import { create } from "zustand";

/** Where a result of the search leads: the conversation goes there once its messages are loaded. */
export const useFound = create<{ place: { sessionId: number; messageId: number; terms: string[] } | null }>(() => ({ place: null }));

const SHOWN_MS = 6000;
/** Name of the highlight in `globals.css`. */
const NAME = "search";
let hiding = 0;

/** Same length as `text`, or the places would be wrong: `null`. Without case or accents, as the backend. */
export function plain(text: string): string | null {
  const s = [...text].map((c) => c.normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase()).join("").replace(/\u2019/g, "'").replace(/\s/g, " ");
  return s.length === text.length ? s : null;
}

/** Places of the terms in `text`. */
export function places(text: string, terms: string[]): [number, number][] {
  const s = plain(text);
  const out: [number, number][] = [];
  for (const term of s === null ? [] : terms) {
    for (let at = s!.indexOf(term); at >= 0; at = s!.indexOf(term, at + term.length)) out.push([at, at + term.length]);
  }
  return out;
}

function ranges(message: Element, terms: string[]): Range[] {
  const out: Range[] = [];
  const walker = document.createTreeWalker(message, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    // What is folded has no place on the screen.
    if (!node.parentElement?.checkVisibility()) continue;
    for (const [from, to] of places(node.nodeValue ?? "", terms)) {
      const range = document.createRange();
      range.setStart(node, from);
      range.setEnd(node, to);
      out.push(range);
    }
  }
  return out;
}

export function useFoundPlace(sessionId: number, loaded: boolean, scroller: RefObject<HTMLElement | null>, stick: RefObject<boolean>) {
  const place = useFound((s) => (s.place?.sessionId === sessionId ? s.place : null));
  useEffect(() => {
    if (!place || !loaded) return;
    const show = () => {
      const message = scroller.current?.querySelector(`[data-message="${place.messageId}"]`);
      if (!message) return;
      const found = ranges(message, place.terms);
      stick.current = false;
      CSS.highlights.set(NAME, new Highlight(...found));
      (found[0]?.startContainer.parentElement ?? message).scrollIntoView({ block: found[0] ? "center" : "start" });
    };
    show();
    // Again once code and diagrams are drawn: they change the heights and the texts.
    const again = window.setTimeout(() => {
      show();
      useFound.setState({ place: null });
    }, 400);
    window.clearTimeout(hiding);
    hiding = window.setTimeout(() => CSS.highlights.delete(NAME), SHOWN_MS);
    return () => window.clearTimeout(again);
  }, [place, loaded, scroller, stick]);
}
