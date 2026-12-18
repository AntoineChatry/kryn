import type { Agent } from "./ipc";

type Named = Pick<Agent, "id" | "name">;

/** The agent asked to answer a message: the first `@Name` of its text. */
export function named<T extends Named>(text: string, agents: T[]): T | null {
  const lower = text.toLowerCase();
  // “@Code Reviewer” is not “@Code”.
  const longest = [...agents].sort((a, b) => b.name.length - a.name.length);
  for (let at = lower.indexOf("@"); at !== -1; at = lower.indexOf("@", at + 1)) {
    // Not an address nor a package (`me@code`, `@coder/ui`).
    if (at > 0 && !/[\s([{"'«“]/.test(lower[at - 1])) continue;
    const found = longest.find((a) => {
      const end = at + 1 + a.name.length;
      return lower.startsWith(a.name.toLowerCase(), at + 1) && !/^(?:[\p{L}\p{N}_/@-]|\.[\p{L}\p{N}])/u.test(lower.slice(end));
    });
    if (found) return found;
  }
  return null;
}

/** Same; `null` also when it is that of the session (`own`), which answers without a name. */
export function mentioned<T extends Named>(text: string, agents: T[], own: number | null): T | null {
  const found = named(text, agents);
  return found?.id === own ? null : found;
}

/** The name being written before the caret, and the agents it may be. */
export function suggestions<T extends Named>(text: string, caret: number, agents: T[], own: number | null): { start: number; agents: T[] } | null {
  const before = text.slice(0, caret);
  const start = before.lastIndexOf("@");
  if (start === -1 || (start > 0 && !/[\s([{"'«“]/.test(before[start - 1]))) return null;
  const name = before.slice(start + 1).toLowerCase();
  const found = agents.filter((a) => a.id !== own && a.name.toLowerCase().startsWith(name));
  // Already written in full: Enter sends the message.
  if (found.length === 0 || (found.length === 1 && found[0].name.toLowerCase() === name)) return null;
  return { start, agents: found };
}
