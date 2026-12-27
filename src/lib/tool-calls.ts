import type { GitChange, Message, Session, ToolCall } from "./ipc";

/** Tool arguments on one line: the values alone, or the raw text if it was not an object. */
export function summarizeArgs(args: unknown): string {
  if (typeof args === "string") return args;
  if (args === null || typeof args !== "object") return JSON.stringify(args);
  return Object.values(args)
    .map((v) => (typeof v === "string" ? v : JSON.stringify(v)))
    .join(" ");
}

export interface Command {
  /** Full path of the file that runs. */
  program: string;
  args: string[];
  /** Relative to the project. */
  cwd: string;
  /** Time limit in seconds. */
  timeout: number;
}

export const isChange = (call: { tool: string }) => ["edit_file", "write_file", "move_file", "delete_file"].includes(call.tool);

/** `null`: another tool, or the call was invalid. */
export function parseMove(call: { tool: string; target: string | null }): { from: string; to: string } | null {
  return call.tool === "move_file" && call.target !== null ? (JSON.parse(call.target) as { from: string; to: string }) : null;
}

/** Whether there is a content to show: not for a move, nor for a deletion that was not done. */
export const hasDiff = (call: Pick<ToolCall, "tool" | "files">) => call.tool !== "move_file" && (call.tool !== "delete_file" || call.files.length > 0);

/** Files that a change is about: both paths of a move. */
export function changedPaths(call: { tool: string; target: string | null }): string[] {
  const move = parseMove(call);
  return move ? [move.from, move.to] : call.target === null ? [] : [call.target];
}

/** Files that the agent has read, and those it has changed and that were not all undone. */
export function sessionFiles(calls: Pick<ToolCall, "tool" | "status" | "target" | "undoneAt" | "undoable">[]) {
  const paths = (keep: (c: (typeof calls)[number]) => boolean) =>
    [...new Set(calls.filter(keep).flatMap(changedPaths))].sort();
  return {
    read: paths((c) => c.tool === "read_file" && c.status === "done"),
    // Interrupted while writing (`undoable`): it may have been changed.
    changed: paths((c) => isChange(c) && c.undoneAt === null && (c.status === "done" || c.undoable)),
  };
}

export const isCommand = (call: { tool: string }) => call.tool === "run_command";

/** `null`: the call was invalid, there is no command. */
export function parseCommand(call: { tool: string; target: string | null }): Command | null {
  return isCommand(call) && call.target !== null ? (JSON.parse(call.target) as Command) : null;
}

/** Tool of Antigravity, which has its own. */
export const isAgy = (call: { tool: string }) => call.tool.startsWith("agy:");

/** What Antigravity said of a call: nothing is certain to be there. */
export function parseAgy(call: { tool: string; args: unknown }): { name: string; title: string | null; input: unknown; changes: string[]; cut: boolean; special: boolean; lasting: boolean; asked: boolean } {
  const a = (call.args ?? {}) as { title?: unknown; input?: unknown; changes?: { path: string }[]; cut?: boolean; special?: boolean; lasting?: boolean; asked?: boolean };
  return {
    name: call.tool.slice("agy:".length),
    title: typeof a.title === "string" && a.title ? a.title : null,
    input: a.input,
    changes: (a.changes ?? []).map((c) => c.path),
    cut: a.cut ?? false,
    special: a.special ?? false,
    lasting: a.lasting ?? false,
    asked: a.asked ?? false,
  };
}

/** Tool of an MCP server (`server__tool`). */
export const isExternal = (tool: string) => tool.includes("__");

/** `null`: another tool, or the call was invalid. */
export function parseExternal(call: { tool: string; target: string | null }): { server: string; at?: string | null; tool: string } | null {
  return isExternal(call.tool) && call.target !== null ? (JSON.parse(call.target) as { server: string; at?: string | null; tool: string }) : null;
}

/** Not given to the assistant unless chosen: another search may be preferred. */
export const SEARCH_WEB = "search_web";

export interface PageTarget {
  site: string;
  /** Page read on the web. */
  address?: string;
  /** Search sent to the service at `site`. */
  query?: string;
  /** Done in the page of the web preview; `element` is described by the page. */
  action?: "click" | "fill" | "press" | "scroll" | "accept" | "dismiss" | "file";
  element?: string | null;
  value?: string | null;
}

/** Page that the agent looks at or acts in, in the web preview, or what it reads or searches on the web; `null`: another tool, or the call was invalid. */
export function parsePage(call: { tool: string; target: string | null }): PageTarget | null {
  return ["web_preview", "web_preview_act", "read_web_page", SEARCH_WEB].includes(call.tool) && call.target !== null ? (JSON.parse(call.target) as PageTarget) : null;
}

export const pageText = (p: PageTarget) => p.address ?? p.query ?? (p.action ? [p.action, p.element, p.value != null && JSON.stringify(p.value)].filter(Boolean).join(" ") : p.site);

/** Whether the agent of the session can load skills, once some are on. */
export const hasSkills = (session: Session) => !session.antigravity && (session.agent === null || session.agent.tools.includes("use_skill"));

/** Reads nothing by itself, but the agent it asks may do more. */
export const ASK_AGENT = "ask_agent";
export const isAsk = (call: { tool: string }) => call.tool === ASK_AGENT;

/** Agent that gets the task of a call; `null`: another tool, or the call was invalid. */
export function parseAsk(call: { tool: string; target: string | null }): { agent: string; model: string; address: string } | null {
  return isAsk(call) && call.target !== null ? (JSON.parse(call.target) as { agent: string; model: string; address: string }) : null;
}

export function askedTask(call: { args: unknown }): string {
  const task = (call.args as { task?: unknown } | null)?.task;
  return typeof task === "string" ? task : summarizeArgs(call.args);
}

/** Messages of a session, then those of the agents it asked, and of those they asked. `missing`: not loaded yet. */
export function withAsked(all: Record<number, Message[]>, sessionId: number): { messages: Message[]; missing: number[] } {
  const ids = [sessionId];
  const messages: Message[] = [];
  const missing: number[] = [];
  // The list grows while it is read.
  for (const id of ids) {
    const own = all[id];
    if (own === undefined) {
      if (id !== sessionId) missing.push(id);
      continue;
    }
    messages.push(...own);
    ids.push(...own.flatMap((m) => m.toolCalls).flatMap((c) => c.askedSession ?? []));
  }
  return { messages, missing };
}

/** A commit proposed by the agent. */
export interface ProposedCommit {
  message: string;
  /** `null`: on no branch. */
  branch: string | null;
  files: GitChange[];
}

/** `null`: another tool, or the call was invalid. */
export function parseCommit(call: { tool: string; target: string | null }): ProposedCommit | null {
  return call.tool === "git_commit" && call.target !== null ? (JSON.parse(call.target) as ProposedCommit) : null;
}

/** For reading only: an argument with anything else than usual characters is shown in quotes. */
export function commandLine({ program, args }: Pick<Command, "program" | "args">): string {
  const name = program.split("\\").pop()!.replace(/\.(exe|com|bat|cmd)$/i, "");
  const quote = (a: string) => (/^[\w./:=@%+,~^\\-]+$/.test(a) ? a : JSON.stringify(a));
  return visibleText([name, ...args].map(quote).join(" "));
}

/** Exit code of a command that ended by itself. */
export function exitCode(call: { tool: string; status: string; result: string | null }): number | null {
  const found = isCommand(call) && call.status === "done" ? /^Exit code: (-?\d+) /.exec(call.result ?? "") : null;
  return found ? Number(found[1]) : null;
}

/** The last part: selectors of the look of an emoji, when they follow none. */
export const INVISIBLE =
  /[\u0000-\u0008\u000a-\u001f\u007f-\u009f\u00ad\u061c\u180e\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb\u034f\u115f\u1160\u3164\uffa0\ufe00-\ufe0d\u{e0000}-\u{e007f}\u{e0100}-\u{e01ef}]|(?<![\p{Extended_Pictographic}#*0-9])[\ufe0e\ufe0f]/gu;

/** Shows the characters that are not seen or change the reading order, so that a text is read as it is written. */
export function visibleText(text: string): string {
  return text.replace(INVISIBLE, (c) => `⟨U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}⟩`);
}

/** Same, for a text whose lines are kept. */
export const visibleLines = (text: string) => text.split(/\r?\n/).map(visibleText).join("\n");
