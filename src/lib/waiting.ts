/**
 * The messages still waiting once a message of the user was stored: the turn takes all
 * those waiting at once, joined. Null if this message is not made of them.
 */
export function taken(waiting: string[], content: string): string[] | null {
  let rest = content;
  let n = 0;
  while (n < waiting.length && rest.startsWith(waiting[n])) {
    rest = rest.slice(waiting[n].length).replace(/^\n\n/, "");
    n++;
  }
  return n > 0 && rest === "" ? waiting.slice(n) : null;
}
