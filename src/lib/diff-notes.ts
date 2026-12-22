import { t } from "@/i18n";
import type { DiffLine } from "@/lib/ipc";

/** A comment of the user on one line of a diff, given to the agent in a message. */
export interface DiffNote {
  path: string;
  line: DiffLine;
  text: string;
}

/** Same file and same line. */
export const sameLine = (a: Pick<DiffNote, "path" | "line">, b: Pick<DiffNote, "path" | "line">) =>
  a.path === b.path && a.line.kind === b.line.kind && a.line.old === b.line.old && a.line.new === b.line.new;

const SIGN: Record<DiffLine["kind"], string> = { add: "+", del: "-", context: " ", gap: "" };

/** The comments, in the order of the files and of their lines, as the text of a message. */
export function notesMessage(notes: DiffNote[]): string {
  const sorted = [...notes].sort(
    (a, b) => a.path.localeCompare(b.path) || (a.line.new ?? a.line.old ?? 0) - (b.line.new ?? b.line.old ?? 0),
  );
  const parts = sorted.map((n) => {
    const code = `${SIGN[n.line.kind]} ${n.line.text}`;
    // Longer than any run of backticks of the line, which would end the block.
    const fence = "`".repeat(Math.max(3, ...(code.match(/`+/g) ?? []).map((m) => m.length + 1)));
    const where =
      n.line.kind === "del"
        ? t("diffNotes.removedLine", { path: n.path, line: n.line.old ?? "?" })
        : t("diffNotes.line", { path: n.path, line: n.line.new ?? "?" });
    return `${where}\n${fence}diff\n${code}\n${fence}\n${n.text.trim()}`;
  });
  return `${t("diffNotes.intro")}\n\n${parts.join("\n\n")}`;
}
