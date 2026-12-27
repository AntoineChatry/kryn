import type { Agent, Project, Route } from "@/lib/ipc";
import type { LastModel } from "@/stores/sessions";

/** Where the model proposed for an agent comes from. */
export type ModelSource = "agent" | "role" | "project" | "default" | "last";

export interface Proposed {
  model: LastModel;
  source: ModelSource;
}

/** What the user prefers in a project, and whether it only uses local models. */
export type Preferred = Pick<Project, "preferredAgentId" | "preferredModel"> & Partial<Pick<Project, "localOnly">>;

/**
 * Model of the agent, or of its type of task. Same rule as `routing::model_of`, except for the
 * agent preferred in the project: the model preferred with it comes first.
 */
export function agentModel(
  agent: Pick<Agent, "id" | "providerId" | "model" | "role"> | null,
  routes: Route[],
  project?: Preferred | null,
): Proposed | null {
  if (!agent) return null;
  if (project?.preferredModel && project.preferredAgentId === agent.id) return { model: project.preferredModel, source: "project" };
  if (agent.providerId !== null && agent.model !== null) {
    return { model: { providerId: agent.providerId, model: agent.model }, source: "agent" };
  }
  const route = routes.find((r) => r.role === agent.role);
  return route ? { model: { providerId: route.providerId, model: route.model }, source: "role" } : null;
}
