import { t } from "@/i18n";
import type { GithubIssueDetail, GithubPullDetail, GithubRemark } from "@/lib/ipc";
import { visibleLines, visibleText } from "@/lib/tool-calls";

/** What an agent is given of an issue or a pull request, in characters. */
export const MAX_BODY = 8000;
export const MAX_REMARK = 3000;
export const MAX_REMARKS = 12000;

/** The beginning of a text, which says how much is left out. Cut between two characters. */
function cut(text: string, max: number): string {
  if (text.length <= max) return text;
  const kept = text.slice(0, max).replace(/[\ud800-\udbff]$/, "");
  return `${kept}\n${t("github.cut", { n: text.length - kept.length })}`;
}

/** "Changes requested", for the reviews. */
export const reviewState = (state: string) =>
  state === "APPROVED" || state === "CHANGES_REQUESTED" || state === "DISMISSED" ? t(`github.review.${state}`) : null;

const heading = (r: GithubRemark) =>
  [
    visibleText(r.author),
    r.date.slice(0, 10),
    r.state && reviewState(r.state),
    r.path && `${visibleText(r.path)}${r.line === null ? "" : `:${r.line}`}`,
  ]
    .filter(Boolean)
    .join(", ");

/** An issue or a pull request, as the text of a message. Anyone may have written it: it is given in
 *  a block that its content cannot close, after a sentence that says so. */
export function githubMessage(kind: "issue" | "pull", item: GithubIssueDetail | GithubPullDetail): string {
  // The last ones first, as long as there is room.
  const kept: string[] = [];
  let left = MAX_REMARKS;
  for (const r of [...item.remarks].reverse()) {
    const text = `[${heading(r)}]\n${cut(visibleLines(r.body).trim(), MAX_REMARK)}`.trimEnd();
    if (text.length > left) break;
    left -= text.length;
    kept.unshift(text);
  }
  const missing = item.older + item.remarks.length - kept.length;
  const content = [
    `#${item.number} ${visibleText(item.title)}`,
    [visibleText(item.author), "head" in item && `${visibleText(item.head)} -> ${visibleText(item.base)}`].filter(Boolean).join(", "),
    "",
    cut(visibleLines(item.body).trim(), MAX_BODY) || t("github.noBody"),
    ...(missing > 0 ? ["", t("github.remarksLeftOut", { count: missing })] : []),
    ...kept.flatMap((k) => ["", k]),
  ].join("\n");
  // Longer than any run of backticks inside, which would end the block.
  const fence = "`".repeat(Math.max(3, ...(content.match(/`+/g) ?? []).map((m) => m.length + 1)));
  return `${t(kind === "issue" ? "github.issueIntro" : "github.pullIntro", { url: item.url })}\n\n${fence}text\n${content}\n${fence}\n`;
}
