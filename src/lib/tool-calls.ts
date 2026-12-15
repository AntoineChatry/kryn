/** Tool arguments on one line: the values alone, or the raw text if it was not an object. */
export function summarizeArgs(args: unknown): string {
  if (typeof args === "string") return args;
  if (args === null || typeof args !== "object") return JSON.stringify(args);
  return Object.values(args)
    .map((v) => (typeof v === "string" ? v : JSON.stringify(v)))
    .join(" ");
}

const INVISIBLE =
  /[\u0000-\u0008\u000a-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb\u{e0000}-\u{e007f}]/gu;

/** Shows the characters that are not seen or change the reading order, so that a text is read as it is written. */
export function visibleText(text: string): string {
  return text.replace(INVISIBLE, (c) => `⟨U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}⟩`);
}
