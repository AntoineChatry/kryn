import { expect, test } from "vitest";
import { agentModel } from "./agent-model";

test("the model of an agent comes before the one of its type of task", () => {
  const routes = [{ role: "coder" as const, providerId: 1, model: "code" }];
  const none = { id: 1, providerId: null, model: null };
  expect(agentModel({ ...none, role: "coder" }, routes)).toEqual({ model: { providerId: 1, model: "code" }, source: "role" });
  expect(agentModel({ id: 1, providerId: 2, model: "own", role: "coder" }, routes)).toEqual({
    model: { providerId: 2, model: "own" },
    source: "agent",
  });
  expect(agentModel({ ...none, role: "reviewer" }, routes)).toBeNull();
  expect(agentModel(null, routes)).toBeNull();
});

test("the model preferred in a project comes first only for the agent preferred with it", () => {
  const own = { id: 1, providerId: 2, model: "own", role: "coder" as const };
  const preferredModel = { providerId: 3, model: "local" };
  expect(agentModel(own, [], { preferredAgentId: 1, preferredModel })).toEqual({ model: preferredModel, source: "project" });
  for (const p of [{ preferredAgentId: 5, preferredModel }, { preferredAgentId: null, preferredModel }, { preferredAgentId: 1, preferredModel: null }, null])
    expect(agentModel(own, [], p)?.source).toBe("agent");
});
