import { expect, test } from "vitest";
import { agentModel } from "@/lib/agent-model";
import { useProviders } from "@/stores/providers";
import { allowed, forAlone, preferredAllowed, preferredAlone, usualModel } from "./useChatModels";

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

test("a project that only uses local models is not proposed a remote one", () => {
  useProviders.setState({
    providers: [{ id: 1, kind: "openai", local: false }, { id: 2, kind: "ollama", local: true }] as never,
    models: { 2: { loading: false, data: [{ id: "here", remote: false }, { id: "big:cloud", remote: true }] } } as never,
  });
  const of = (providerId: number, model: string) => ({ model: { providerId, model }, source: "agent" as const });
  const locked = { preferredAgentId: null, preferredModel: { providerId: 1, model: "far" }, localOnly: true };
  for (const usable of [allowed, forAlone]) {
    expect(usable(of(1, "far"), locked)).toBeNull();
    expect(usable(of(2, "big:cloud"), locked)).toBeNull();
    expect(usable(of(2, "here"), locked)).toEqual(of(2, "here"));
    expect(usable(of(1, "far"), { ...locked, localOnly: false })).toEqual(of(1, "far"));
  }
  expect(preferredAllowed(locked)?.preferredModel).toBeNull();
  expect(usualModel(locked)).toBeNull();
  expect(usualModel({ ...locked, localOnly: false })?.source).toBe("project");
});
