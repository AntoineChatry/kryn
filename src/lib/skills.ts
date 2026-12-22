import type { SkillInfo } from "./ipc";

/** What Kryn adds around the list: the tool and the sentence of the prompt. */
const AROUND = 900;

/** Tokens that the active skills add to each request, at about 4 characters each. One that waits to be named is not told. */
export function listTokens(active: Pick<SkillInfo, "name" | "description" | "manual">[]): number {
  const listed = active.filter((s) => !s.manual).reduce((n, s) => n + s.name.length + s.description.length + 5, 0);
  return Math.round((AROUND + listed) / 4 / 10) * 10;
}
