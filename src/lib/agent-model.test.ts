import { expect, test } from "vitest";
import { agentModel } from "./agent-model";

test("the model of an agent comes before the one of its type of task", () => {
  const routes = [{ role: "coder" as const, providerId: 1, model: "code" }];
  const none = { providerId: null, model: null };
  expect(agentModel({ ...none, role: "coder" }, routes)).toEqual({ model: { providerId: 1, model: "code" }, source: "role" });
  expect(agentModel({ providerId: 2, model: "own", role: "coder" }, routes)).toEqual({
    model: { providerId: 2, model: "own" },
    source: "agent",
  });
  expect(agentModel({ ...none, role: "reviewer" }, routes)).toBeNull();
  expect(agentModel(null, routes)).toBeNull();
});
