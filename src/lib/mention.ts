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

/** What is written between an `@` and the caret, in lower case. */
function typed(text: string, caret: number): { start: number; name: string } | null {
  const before = text.slice(0, caret);
  const start = before.lastIndexOf("@");
  if (start === -1 || (start > 0 && !/[\s([{"'«“]/.test(before[start - 1]))) return null;
  return { start, name: before.slice(start + 1).toLowerCase() };
}

/** The name being written before the caret, and the agents it may be. */
export function suggestions<T extends Named>(text: string, caret: number, agents: T[], own: number | null): { start: number; agents: T[] } | null {
  const at = typed(text, caret);
  if (!at) return null;
  const { start, name } = at;
  const found = agents.filter((a) => a.id !== own && a.name.toLowerCase().startsWith(name));
  // Already written in full: Enter sends the message.
  if (found.length === 0 || (found.length === 1 && found[0].name.toLowerCase() === name)) return null;
  return { start, agents: found };
}

/** The part of the path of a file being written before the caret. Not the name of an agent in full: Enter sends the message. */
export function typedFile(text: string, caret: number, agents: Named[]): { start: number; name: string } | null {
  const at = typed(text, caret);
  if (!at || /\s/.test(at.name) || agents.some((a) => a.name.toLowerCase() === at.name)) return null;
  return { start: at.start, name: at.name.replaceAll("\\", "/") };
}

/** The folders of these files, with a `/` at the end. */
export function foldersOf(files: string[]): string[] {
  const found = new Set<string>();
  for (const f of files) for (let at = f.indexOf("/"); at !== -1; at = f.indexOf("/", at + 1)) found.add(f.slice(0, at + 1));
  return [...found];
}

/** The files and folders whose path holds `part`: first those whose name starts with it, then holds it; the closest to the root first. */
export function filesNamed(files: string[], part: string, max = 20): string[] {
  const found: { file: string; rank: number; depth: number }[] = [];
  for (const file of files) {
    const path = file.toLowerCase();
    const at = path.lastIndexOf("/", path.length - 2) + 1;
    const name = path.slice(at);
    const rank = name.startsWith(part) ? 0 : name.includes(part) ? 1 : path.includes(part) ? 2 : 3;
    if (rank < 3) found.push({ file, rank, depth: path.slice(0, at).split("/").length });
  }
  found.sort((a, b) => a.rank - b.rank || a.depth - b.depth || a.file.length - b.file.length);
  return found.slice(0, max).map((f) => f.file);
}
