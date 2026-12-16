import { describe, expect, it } from "vitest";
import type { Plan, PlanTask, TaskInput } from "./ipc";
import { blockers, content, keptEdits, needs, planState, removeTask } from "./plans";

const input = (...dependsOn: number[]): TaskInput => ({ title: "", instructions: "", agentId: 1, providerId: 1, model: "m", dependsOn });

const plan = (tasks: [PlanTask["status"], ...number[]][], rest: Partial<Plan> = {}) =>
  ({
    status: "approved",
    planning: false,
    tasks: tasks.map(([status, ...dependsOn], i) => ({ number: i + 1, status, dependsOn })),
    ...rest,
  }) as unknown as Plan;

describe("plans", () => {
  it("renumbers the dependencies when a task is removed", () => {
    expect(removeTask([input(), input(1), input(1, 2), input(3)], 1).map((t) => t.dependsOn)).toEqual([[], [1], [2]]);
  });

  it("keeps the changes of a draft until its plan changes", () => {
    const one = plan([["waiting"]], { id: 1, status: "draft" });
    const edits = { 1: { base: content(one) }, 2: { base: "of another project" } };
    expect(keptEdits(edits, [one])).toEqual(edits);
    expect(keptEdits(edits, [{ ...one, planning: true }])).toEqual(edits);
    expect(keptEdits(edits, [{ ...one, title: "new proposal" }])).toEqual({ 2: edits[2] });
    expect(keptEdits(edits, [{ ...one, status: "approved" }])).toEqual({ 2: edits[2] });
  });

  it("follows the dependencies", () => {
    const tasks = [input(), input(1), input(2)];
    expect(needs(tasks, 3, 1)).toBe(true);
    expect(needs(tasks, 1, 3)).toBe(false);
    expect(needs([input(2), input(1)], 1, 3)).toBe(false); // does not loop
  });

  it("tells what blocks a task", () => {
    const p = plan([["error"], ["done"], ["waiting", 1], ["waiting", 3], ["waiting", 2]]);
    expect(p.tasks.map((t) => blockers(p, t))).toEqual([[], [], [1], [1], []]);
  });

  it("gives the state of a plan", () => {
    expect(planState(plan([], { status: "draft", planning: true }))).toBe("planning");
    expect(planState(plan([["waiting"]], { status: "draft" }))).toBe("draft");
    expect(planState(plan([["error"], ["running"]]))).toBe("running");
    expect(planState(plan([["done"], ["waiting", 1]]))).toBe("running");
    expect(planState(plan([["error"], ["waiting", 1]]))).toBe("blocked");
    expect(planState(plan([["done"]], { status: "stopped" }))).toBe("done");
    expect(planState(plan([["done"], ["cancelled"]], { status: "stopped" }))).toBe("stopped");
  });
});
