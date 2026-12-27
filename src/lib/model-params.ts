import { t } from "@/i18n";
import { REASONING, type ModelParams, type ProviderKind, type Reasoning } from "@/lib/ipc";

/** Form fields, as typed. Empty = server default. */
export type ParamsForm = Record<keyof ModelParams, string>;

type Field = Exclude<keyof ModelParams, "tools" | "reasoning">;

export const FIELDS: { key: Field; integer: boolean }[] = [
  { key: "temperature", integer: false },
  { key: "topP", integer: false },
  { key: "maxTokens", integer: true },
  { key: "numCtx", integer: true },
  { key: "timeoutSecs", integer: true },
];

/** Fields that apply to a provider kind: num_ctx only exists in Ollama, Anthropic refuses the sampling ones, ChatGPT these and the limit of the answer. */
export function fieldsFor(kind: ProviderKind) {
  if (kind === "antigravity") return [];
  const without = { ollama: [], openai: ["numCtx"], responses: ["numCtx"], google: ["numCtx"], chatgpt: ["numCtx", "temperature", "topP", "maxTokens"], anthropic: ["numCtx", "temperature", "topP"] }[kind] as Field[];
  return FIELDS.filter((f) => !without.includes(f.key));
}

/** Reasoning levels of a provider kind: Ollama refuses a request with "xhigh" (HTTP 400), Google only has these three in common with the others. */
export function reasoningFor(kind: ProviderKind) {
  if (kind === "antigravity") return REASONING.filter((r) => r !== "none" && r !== "max");
  if (kind === "google") return REASONING.filter((r) => r === "low" || r === "medium" || r === "high");
  return REASONING.filter((r) => kind !== "ollama" || r !== "xhigh");
}

export function toForm(p: ModelParams): ParamsForm {
  const s = (v: number | undefined) => (v === undefined ? "" : String(v));
  return {
    temperature: s(p.temperature),
    topP: s(p.topP),
    maxTokens: s(p.maxTokens),
    numCtx: s(p.numCtx),
    timeoutSecs: s(p.timeoutSecs),
    tools: p.tools === undefined ? "" : p.tools ? "on" : "off",
    reasoning: p.reasoning ?? "",
  };
}

/**
 * Parses the form. Accepts a decimal comma. Ranges are checked by the backend (single
 * source of truth); here only "is it a number" and "is it an integer".
 */
export function fromForm(form: ParamsForm, kind: ProviderKind): { params: ModelParams } | { error: string } {
  const params: ModelParams = {};
  for (const f of fieldsFor(kind)) {
    const raw = form[f.key].trim().replace(",", ".");
    if (raw === "") continue;
    const n = Number(raw);
    if (!Number.isFinite(n)) return { error: t("params.notANumber", { field: t(`params.${f.key}`), value: form[f.key] }) };
    if (f.integer && !Number.isInteger(n)) return { error: t("params.notAnInteger", { field: t(`params.${f.key}`) }) };
    params[f.key] = n;
  }
  if (form.tools !== "") params.tools = form.tools === "on";
  if (reasoningFor(kind).includes(form.reasoning as Reasoning)) params.reasoning = form.reasoning as Reasoning;
  return { params };
}
