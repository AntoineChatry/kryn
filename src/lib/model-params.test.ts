import { describe, expect, it } from "vitest";
import { fieldsFor, fromForm, reasoningFor, toForm } from "./model-params";

const empty = { temperature: "", topP: "", maxTokens: "", numCtx: "", timeoutSecs: "", tools: "", reasoning: "" };

describe("model params form", () => {
  it("empty fields are not sent", () => {
    expect(fromForm(empty, "ollama")).toEqual({ params: {} });
  });

  it("parses numbers, decimal comma included", () => {
    expect(fromForm({ ...empty, temperature: "0,2", maxTokens: " 512 ", numCtx: "8192" }, "ollama")).toEqual({
      params: { temperature: 0.2, maxTokens: 512, numCtx: 8192 },
    });
  });

  it("rejects text and non-integers where an integer is expected", () => {
    expect(fromForm({ ...empty, topP: "abc" }, "ollama")).toHaveProperty("error");
    expect(fromForm({ ...empty, maxTokens: "1.5" }, "ollama")).toHaveProperty("error");
  });

  it("num_ctx only exists for Ollama", () => {
    expect(fieldsFor("openai").map((f) => f.key)).not.toContain("numCtx");
    expect(fromForm({ ...empty, numCtx: "4096" }, "openai")).toEqual({ params: {} });
  });

  it("Ollama has no xhigh level", () => {
    expect(reasoningFor("openai")).toContain("xhigh");
    expect(reasoningFor("google")).toEqual(["low", "medium", "high"]);
    expect(fieldsFor("anthropic").map((f) => f.key)).toEqual(["maxTokens", "timeoutSecs"]);
    expect(reasoningFor("ollama")).not.toContain("xhigh");
    expect(fromForm({ ...empty, reasoning: "xhigh" }, "ollama")).toEqual({ params: {} });
  });

  it("ChatGPT takes neither sampling nor a limit", () => {
    expect(fieldsFor("chatgpt").map((f) => f.key)).toEqual(["timeoutSecs"]);
    expect(fromForm({ ...empty, temperature: "1", reasoning: "high" }, "chatgpt")).toEqual({ params: { reasoning: "high" } });
  });

  it("Antigravity only has a level of thinking", () => {
    expect(fieldsFor("antigravity")).toEqual([]);
    expect(reasoningFor("antigravity")).toEqual(["low", "medium", "high", "xhigh"]);
  });

  it("round-trips", () => {
    const p = { temperature: 0.7, topP: 0.9, timeoutSecs: 120 };
    expect(fromForm(toForm(p), "openai")).toEqual({ params: p });
    for (const tools of [true, false]) expect(fromForm(toForm({ tools }), "openai")).toEqual({ params: { tools } });
    for (const kind of ["ollama", "openai"] as const)
      for (const reasoning of reasoningFor(kind)) expect(fromForm(toForm({ reasoning }), kind)).toEqual({ params: { reasoning } });
  });
});
