import { t } from "@/i18n";
import type { ModelParams, ProviderKind } from "@/lib/ipc";

/** Form fields, as typed. Empty = server default. */
export type ParamsForm = Record<keyof ModelParams, string>;

type Field = Exclude<keyof ModelParams, "tools">;

export const FIELDS: { key: Field; integer: boolean }[] = [
  { key: "temperature", integer: false },
  { key: "topP", integer: false },
  { key: "maxTokens", integer: true },
  { key: "numCtx", integer: true },
  { key: "timeoutSecs", integer: true },
];

/** Fields that apply to a provider kind: num_ctx has no OpenAI-compatible equivalent. */
export function fieldsFor(kind: ProviderKind) {
  return FIELDS.filter((f) => kind === "ollama" || f.key !== "numCtx");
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
  return { params };
}
