// Slash commands of the message box: `/name` puts a message template in the box, or runs
// an action of Kryn. The templates come with Kryn or from `.kryn/commands/<name>.md`; the name
// of a skill puts a request to use it.
import type { Template } from "./ipc";

/** Where the arguments go in a template; without it, they are added at the end. */
export const ARGUMENTS = "$ARGUMENTS";

export interface SlashCommand {
  name: string;
  description: string;
  /** `null`: an action of Kryn, not a text. */
  text: string | null;
  from: "kryn" | "project" | "skill";
}

/** Those of the project first: one of them may take the name of one of Kryn. A skill takes the name of none. */
export function allCommands(builtIn: SlashCommand[], project: Template[], skills: SlashCommand[] = []): SlashCommand[] {
  const all: SlashCommand[] = [];
  for (const c of [...project.map((p) => ({ ...p, from: "project" as const })), ...builtIn, ...skills]) {
    if (!all.some((a) => a.name.toLowerCase() === c.name.toLowerCase())) all.push(c);
  }
  return all.sort((a, b) => a.name.localeCompare(b.name));
}

/** The name being written: the text starts with `/` and the caret is still in its first word. */
export function typedName(text: string, caret: number): string | null {
  if (!text.startsWith("/") || caret < 1) return null;
  const before = text.slice(1, caret);
  return /\s/.test(before) ? null : before;
}

/** What follows the name being written, without the end of the name when the caret is inside it. */
export function afterName(text: string, caret: number, chosen: string): string {
  const after = text.slice(caret);
  const end = /^\S*/.exec(after)?.[0] ?? "";
  return (end && chosen.toLowerCase().includes(end.toLowerCase()) ? after.slice(end.length) : after).trim();
}

/** The commands that start with `name`, then those that hold it. */
export function matching(name: string, commands: SlashCommand[]): SlashCommand[] {
  const n = name.toLowerCase();
  const at = (c: SlashCommand) => c.name.toLowerCase().indexOf(n);
  return [...commands.filter((c) => at(c) === 0), ...commands.filter((c) => at(c) > 0)];
}

/** `/name arguments` as written in full, if `name` is a command. */
export function written(text: string, commands: SlashCommand[]): { command: SlashCommand; args: string } | null {
  const m = /^\/([a-z0-9][a-z0-9_-]*)(?:\s+([\s\S]*))?$/i.exec(text.trim());
  const command = m && commands.find((c) => c.name.toLowerCase() === m[1].toLowerCase());
  return command ? { command, args: (m[2] ?? "").trim() } : null;
}

/** The text of a template with its arguments, and where the caret goes. */
export function expand(template: string, args: string): { text: string; caret: number } {
  const at = template.indexOf(ARGUMENTS);
  if (at === -1) {
    const text = args ? `${template}\n\n${args}` : template;
    return { text, caret: text.length };
  }
  const text = template.split(ARGUMENTS).join(args);
  return { text, caret: at + args.length };
}
