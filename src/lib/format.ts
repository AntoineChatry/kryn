import { formatNumber, t } from "@/i18n";
import type { EventRecord, GitStatus } from "@/lib/ipc";

/** Human-readable label of a journal event. Unknown kinds are shown as-is. */
export function describeEvent(ev: Pick<EventRecord, "kind" | "payload">): string {
  const p = (ev.payload ?? {}) as Record<string, unknown>;
  const name = typeof p.name === "string" ? p.name : "?";
  switch (ev.kind) {
    case "project.added":
      return t("events.projectAdded", { name });
    case "project.removed":
      return t("events.projectRemoved", { name });
    case "project.opened":
      return t("events.projectOpened", { name });
    case "session.created":
      return t("events.sessionCreated", { model: typeof p.model === "string" ? p.model : "?" });
    case "session.deleted":
      return t("events.sessionDeleted", { title: typeof p.title === "string" ? sessionTitle(p.title) : "?" });
    case "git.committed":
      return t("events.gitCommitted", { name, head: typeof p.head === "string" ? p.head : "?" });
    case "git.merged":
      return t("events.gitMerged", {
        name,
        head: typeof p.head === "string" ? p.head : "?",
        branch: typeof p.branch === "string" ? p.branch : "?",
      });
    case "git.pushed":
    case "git.pulled":
      return t(ev.kind === "git.pushed" ? "events.gitPushed" : "events.gitPulled", {
        name,
        count: typeof p.commits === "number" ? p.commits : 0,
        upstream: typeof p.upstream === "string" ? p.upstream : "?",
      });
    case "worktree.removed":
      return t("events.worktreeRemoved", { path: typeof p.path === "string" ? p.path : "?" });
    case "mcp.failed":
      return t("events.mcpFailed", { name });
    case "session.restarted":
      return t("events.sessionRestarted", { count: typeof p.messages === "number" ? p.messages : 0 });
    case "check.ran":
      return t(p.passed === true ? "events.checkPassed" : "events.checkFailed", { command: typeof p.command === "string" ? p.command : "?" });
    case "project.check_set": {
      const check = p.check as { command?: unknown } | null | undefined;
      return typeof check?.command === "string" ? t("events.checkSet", { command: check.command }) : t("events.checkRemoved");
    }
    case "project.commands_set": {
      const commands = Array.isArray(p.commands) ? p.commands.filter((c) => typeof c === "string") : [];
      return commands.length > 0 ? t("events.commandsSet", { commands: commands.join(", ") }) : t("events.commandsRemoved");
    }
    case "page_test.kept":
      return t("events.pageTestKept", { name: typeof p.name === "string" ? p.name : "?" });
    case "page_test.removed":
      return t("events.pageTestRemoved");
    default:
      return ev.kind;
  }
}

/** "5 min ago"-style relative time. `now` is injectable for tests. */
export function relativeTime(iso: string | null, now: number = Date.now()): string {
  if (!iso) return t("common.never");
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return iso;
  const s = Math.max(0, Math.round((now - then) / 1000));
  if (s < 60) return t("format.now");
  const m = Math.round(s / 60);
  if (m < 60) return t("format.minutesAgo", { n: m });
  const h = Math.round(m / 60);
  if (h < 24) return t("format.hoursAgo", { n: h });
  const d = Math.round(h / 24);
  return t("format.daysAgo", { n: d });
}

/** Short git summary: branch (or detached head) and change counts. */
export function gitSummary(g: GitStatus): string {
  switch (g.state) {
    case "unavailable":
      return t("git.unavailable");
    case "notARepo":
      return t("git.notARepo");
    case "repo": {
      const ref = g.branch ?? (g.head ? t("git.detachedAt", { head: g.head }) : t("git.detached"));
      const parts = [ref];
      if (g.changed) parts.push(t("git.changed", { count: g.changed }));
      if (g.untracked) parts.push(t("git.untracked", { count: g.untracked }));
      if (g.conflicted) parts.push(t("git.conflicted", { count: g.conflicted }));
      return parts.join(" · ");
    }
  }
}

/** Byte size in decimal units, as model servers report them ("4.7 GB"). */
export function formatBytes(n: number | null): string {
  if (n === null) return "—";
  const units = ["B", "kB", "MB", "GB", "TB"] as const;
  let v = n;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  const digits = i === 0 || v >= 100 ? 0 : 1;
  return `${formatNumber(v, digits)} ${t(`format.units.${units[i]}`)}`;
}

/** Memory of the computer, counted as the Task Manager does (1 GB = 1024³ bytes). */
export const formatMemory = (n: number) => `${formatNumber(n / 1024 ** 3, 1)} ${t("format.units.GB")}`;

/** Context length in tokens: "32k", "128k", "512". */
export function formatContext(n: number | null): string {
  if (n === null) return "—";
  return n >= 1024 ? `${Math.round(n / 1024)}k` : String(n);
}

/** "9,800 (95%)": part of the input tokens. */
export function formatShare(part: number, total: number | null): string {
  const count = formatNumber(part);
  return total ? t("format.share", { n: count, percent: formatNumber((part / total) * 100) }) : count;
}

/** Elapsed time as "01:42" or "1:02:03" (negative clamped to 0). */
export function formatElapsed(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const two = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${two(m)}:${two(s)}` : `${two(m)}:${two(s)}`;
}

/** `DEFAULT_TITLE` of sessions.rs, until the first message gives a title. */
export const sessionTitle = (title: string) => (title === "New session" ? t("sessions.new") : title);
