import type { ProviderInput } from "@/lib/ipc";

export interface Preset {
  label: string | null;
  input: Omit<ProviderInput, "id" | "enabled" | "maxParallel">;
}

/** Usual addresses. They only fill the form: nothing is created automatically. */
export const PRESETS: Preset[] = [
  { label: "Ollama", input: { kind: "ollama", name: "Ollama", baseUrl: "http://127.0.0.1:11434" } },
  { label: "LM Studio", input: { kind: "openai", name: "LM Studio", baseUrl: "http://127.0.0.1:1234/v1" } },
  { label: "OpenAI", input: { kind: "responses", name: "OpenAI", baseUrl: "https://api.openai.com/v1" } },
  { label: "Anthropic", input: { kind: "anthropic", name: "Anthropic", baseUrl: "https://api.anthropic.com" } },
  { label: "Google", input: { kind: "google", name: "Google", baseUrl: "https://generativelanguage.googleapis.com/v1beta" } },
  { label: "OpenRouter", input: { kind: "openai", name: "OpenRouter", baseUrl: "https://openrouter.ai/api/v1" } },
  { label: "DeepSeek", input: { kind: "openai", name: "DeepSeek", baseUrl: "https://api.deepseek.com" } },
  { label: "DeepInfra", input: { kind: "openai", name: "DeepInfra", baseUrl: "https://api.deepinfra.com/v1/openai" } },
  { label: "Refuseless", input: { kind: "openai", name: "Refuseless", baseUrl: "https://api.refuseless.com/v1" } },
  { label: "ChatGPT", input: { kind: "chatgpt", name: "ChatGPT", baseUrl: "" } },
  { label: "Antigravity", input: { kind: "antigravity", name: "Antigravity", baseUrl: "" } },
  { label: null, input: { kind: "openai", name: "", baseUrl: "" } },
];

/** Those that need an API key, then any other one. */
export const ONLINE = PRESETS.filter((p) => p.label === null || p.input.baseUrl.startsWith("https://"));

/** Servers of this computer, at their usual address. */
export const LOCAL = PRESETS.filter((p) => p.input.baseUrl.startsWith("http://"));
