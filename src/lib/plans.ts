import type { Plan, PlanTask, TaskInput } from "@/lib/ipc";

// Pure rules of the Plans screen.

export const toInput = (t: PlanTask): TaskInput => ({
  title: t.title,
  instructions: t.instructions,
  agentId: t.agentId,
  providerId: t.providerId,
  model: t.model,
  dependsOn: t.dependsOn,
});

/** What a draft holds: changes made on another one have no meaning. */
export const content = (p: Plan) => JSON.stringify([p.title, p.tasks.map(toInput)]);

/** Changes not saved that still apply. Those of the plans of other projects are kept. */
export function keptEdits<D extends { base: string }>(edits: Partial<Record<number, D>>, plans: Plan[]): Partial<Record<number, D>> {
  const stale = (id: number, d?: D) => plans.some((p) => p.id === id && (p.status !== "draft" || content(p) !== d?.base));
  return Object.fromEntries(Object.entries(edits).filter(([id, d]) => !stale(Number(id), d)));
}

/** Tasks are numbered by their place: the dependencies follow. */
export function removeTask(tasks: TaskInput[], index: number): TaskInput[] {
  const gone = index + 1;
  return tasks
    .filter((_, i) => i !== index)
    .map((t) => ({ ...t, dependsOn: t.dependsOn.filter((n) => n !== gone).map((n) => (n > gone ? n - 1 : n)) }));
}

/** Whether task `from` needs `to`, directly or not: `to` then cannot need `from`. */
export function needs(tasks: Pick<TaskInput, "dependsOn">[], from: number, to: number, seen = new Set<number>()): boolean {
  if (seen.has(from)) return false;
  seen.add(from);
  return (tasks[from - 1]?.dependsOn ?? []).some((n) => n === to || needs(tasks, n, to, seen));
}

const FAILED: PlanTask["status"][] = ["error", "cancelled", "interrupted"];
export const hasFailed = (t: PlanTask) => FAILED.includes(t.status);

/** Tasks that did not succeed and that this one needs, directly or not. */
export function blockers(plan: Plan, task: PlanTask): number[] {
  return plan.tasks.filter((t) => hasFailed(t) && needs(plan.tasks, task.number, t.number)).map((t) => t.number);
}

/** Files changed by several tasks, with their numbers. */
export function sharedFiles(works: { number: number; files: { path: string; oldPath: string | null }[] }[]): Map<string, number[]> {
  const by = new Map<string, number[]>();
  for (const { number, files } of works) {
    for (const path of new Set(files.flatMap((f) => (f.oldPath ? [f.path, f.oldPath] : [f.path])))) {
      by.set(path, [...(by.get(path) ?? []), number]);
    }
  }
  return new Map([...by].filter(([, tasks]) => tasks.length > 1));
}

/** Tasks whose work comes with the chosen ones, which started from it. */
export function broughtAlong(plan: Pick<Plan, "tasks">, chosen: number[]): number[] {
  return plan.tasks
    .map((t) => t.number)
    .filter((n) => !chosen.includes(n) && chosen.some((c) => needs(plan.tasks, c, n)));
}

export type PlanState = "planning" | "empty" | "draft" | "running" | "blocked" | "stopped" | "refused" | "done";

export function planState(p: Plan): PlanState {
  if (p.status === "draft") return p.planning ? "planning" : p.tasks.length === 0 ? "empty" : "draft";
  if (p.status === "refused") return "refused";
  if (p.tasks.every((t) => t.status === "done")) return "done";
  if (p.status === "stopped") return "stopped";
  // Nothing more happens without the user.
  return p.tasks.some((t) => t.status === "running") || !p.tasks.some(hasFailed) ? "running" : "blocked";
}
