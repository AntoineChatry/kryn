import { expect, test } from "vitest";
import { agentModel } from "@/lib/agent-model";
import { useProviders } from "@/stores/providers";
import { preferredAlone, usualModel } from "./useChatModels";

test("a preferred model of ChatGPT leaves the others for what starts by itself", () => {
  useProviders.setState({ providers: [{ id: 1, kind: "chatgpt" }, { id: 2, kind: "ollama" }] as never });
  const agent = { id: 7, providerId: 2, model: "own", role: "coder" as const };
  const chatgpt = { preferredAgentId: 7, preferredModel: { providerId: 1, model: "gpt" } };
  const local = { preferredAgentId: 7, preferredModel: { providerId: 2, model: "local" } };
  expect(agentModel(agent, [], chatgpt)?.model.model).toBe("gpt");
  expect(agentModel(agent, [], preferredAlone(chatgpt))?.model.model).toBe("own");
  expect(usualModel(preferredAlone(chatgpt))).toBeNull();
  expect(preferredAlone(local)).toBe(local);
  expect(usualModel(preferredAlone(local))).toEqual({ model: local.preferredModel, source: "project" });
  expect(preferredAlone(undefined)).toBeNull();
});
