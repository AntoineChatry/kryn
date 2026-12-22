// Slash commands of the message box: `/name` puts a message template in the box, or runs
// an action of Kryn. The templates come with Kryn or from `.kryn/commands/<name>.md`.
import type { Template } from "./ipc";

/** Where the arguments go in a template; without it, they are added at the end. */
export const ARGUMENTS = "$ARGUMENTS";

export interface SlashCommand {
  name: string;
  description: string;
  /** `null`: an action of Kryn, not a text. */
  text: string | null;
  fromProject: boolean;
}

/** Those of the project first: one of them may take the name of one of Kryn. */
export function allCommands(builtIn: SlashCommand[], project: Template[]): SlashCommand[] {
  const own = project.map((p) => ({ ...p, fromProject: true }));
  return [...own, ...builtIn.filter((b) => !own.some((p) => p.name === b.name))].sort((a, b) =>
    a.name.localeCompare(b.name),
  );
}

/** The name being written: the text starts with `/` and the caret is still in its first word. */
export function typedName(text: string, caret: number): string | null {
  if (!text.startsWith("/") || caret < 1) return null;
  const before = text.slice(1, caret);
  return /\s/.test(before) ? null : before;
}

/** The commands that start with `name`, then those that hold it. */
export function matching(name: string, commands: SlashCommand[]): SlashCommand[] {
  const n = name.toLowerCase();
  return [
    ...commands.filter((c) => c.name.startsWith(n)),
    ...commands.filter((c) => !c.name.startsWith(n) && c.name.includes(n)),
  ];
}

/** `/name arguments` as written in full, if `name` is a command. */
export function written(text: string, commands: SlashCommand[]): { command: SlashCommand; args: string } | null {
  const m = /^\/([a-z0-9][a-z0-9_-]*)(?:\s+([\s\S]*))?$/.exec(text.trim());
  const command = m && commands.find((c) => c.name === m[1]);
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
