/** A text written by others, in a block that it cannot close: the fence is longer than any run of backticks inside. */
export function quoted(content: string): string {
  const fence = "`".repeat(Math.max(3, ...(content.match(/`+/g) ?? []).map((m) => m.length + 1)));
  return `${fence}text\n${content}\n${fence}\n`;
}
