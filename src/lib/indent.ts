/** What one level of indentation is in a text: a tab, or some spaces. Two spaces when nothing shows it. */
export function indentOf(text: string): string {
  const steps = new Map<number, number>();
  let tabs = 0;
  let before = 0;
  for (const line of text.split("\n", 5000)) {
    if (!line.trim()) continue;
    if (line.startsWith("\t")) {
      tabs++;
      continue;
    }
    const spaces = line.length - line.trimStart().length;
    // One space only: the " *" of a comment.
    if (spaces - before > 1) steps.set(spaces - before, (steps.get(spaces - before) ?? 0) + 1);
    before = spaces;
  }
  const [step, times] = [...steps].sort((a, b) => b[1] - a[1])[0] ?? [2, 0];
  return tabs > times ? "\t" : " ".repeat(Math.min(step, 8));
}
