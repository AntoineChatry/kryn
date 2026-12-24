import { type RefObject, useLayoutEffect, useRef, useState } from "react";
import type { Message } from "@/lib/ipc";

/** Messages drawn at first. A long conversation drawn whole makes the window slow. */
export const DRAWN = 60;
/** Distance to the top from which older messages are drawn, in pixels. */
const NEAR = 800;

/**
 * First message to draw. With the last one in sight (`atEnd`) the older ones go, by steps, not at
 * each message. Fewer than `DRAWN` are left when the conversation starts again from a message.
 */
export function firstDrawn(start: number, total: number, atEnd: boolean): number {
  const drawn = total - start;
  return drawn < DRAWN || (atEnd && drawn > 2 * DRAWN) ? Math.max(0, total - DRAWN) : start;
}

/** First message to draw when the user goes up: twice as many each time, the beginning is never far. */
export function firstBefore(start: number, total: number): number {
  return Math.max(0, start - Math.max(DRAWN, total - start));
}

/** Text selected there would be copied without the messages taken away. */
function selecting(el: HTMLElement | null): boolean {
  const selection = window.getSelection();
  return !!el && !!selection && !selection.isCollapsed && selection.containsNode(el, true);
}

/**
 * The end of a conversation, more of it when the user goes up or when `sought`, the id of a message,
 * is before. The messages in sight do not move.
 */
export function useShownMessages(messages: Message[] | undefined, sought: number | null, scroller: RefObject<HTMLElement | null>, stick: RefObject<boolean>) {
  const total = messages?.length ?? 0;
  const [asked, setStart] = useState(Infinity);
  const place = sought === null ? -1 : (messages?.findIndex((m) => m.id === sought) ?? -1);
  let start = firstDrawn(asked, total, stick.current && !selecting(scroller.current));
  if (place >= 0 && place < start) start = Math.max(0, place - 5);
  // Kept: the message sought is forgotten once shown.
  if (messages && start !== asked) setStart(start);

  const kept = useRef<{ row: Element; top: number } | null>(null);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && kept.current?.row.isConnected) el.scrollTop += kept.current.row.getBoundingClientRect().top - kept.current.top;
    kept.current = null;
  }, [start, scroller]);

  /** To call when the conversation scrolls. */
  const scrolled = () => {
    const el = scroller.current;
    if (!el || start === 0 || el.scrollTop > NEAR || stick.current) return;
    const row = el.querySelector("[data-message]");
    if (!row) return;
    kept.current = { row, top: row.getBoundingClientRect().top };
    setStart(firstBefore(start, total));
  };
  return { shown: messages?.slice(start), scrolled };
}
