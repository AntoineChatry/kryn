import { SlidersHorizontal } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { t } from "@/i18n";
import { formatContext } from "@/lib/format";
import { errorMessage, ipc, REASONING, type ModelInfo, type ProviderConfig } from "@/lib/ipc";
import { fieldsFor, fromForm, reasoningFor, type ParamsForm, toForm } from "@/lib/model-params";
import { useProviders } from "@/stores/providers";

/** Generation parameters of one model (DESIGN §4.5, §5.5). */
export function ModelParamsPanel({ provider, model }: { provider: ProviderConfig; model: ModelInfo }) {
  const loaded = useProviders((s) => s.runtime?.find((r) => r.id === provider.id)?.loaded?.find((m) => m.id === model.id));
  const [form, setForm] = useState<ParamsForm | null>(null);
  const [saved, setSaved] = useState<ParamsForm | null>(null);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    let stale = false;
    setForm(null);
    setStatus(null);
    ipc.modelParamsGet(provider.id, model.id).then(
      (p) => {
        if (stale) return;
        setForm(toForm(p));
        setSaved(toForm(p));
      },
      (e) => !stale && setStatus({ ok: false, text: errorMessage(e) }),
    );
    return () => {
      stale = true;
    };
  }, [provider.id, model.id]);

  const save = async (f: ParamsForm) => {
    const parsed = fromForm(f, provider.kind);
    if ("error" in parsed) return setStatus({ ok: false, text: parsed.error });
    try {
      const p = await ipc.modelParamsSet(provider.id, model.id, parsed.params);
      setForm(toForm(p));
      setSaved(toForm(p));
      useProviders.getState().toolsSettingChanged(provider.id, model.id, p.tools ?? null);
      setStatus({ ok: true, text: t("params.saved") });
    } catch (e) {
      setStatus({ ok: false, text: errorMessage(e) });
    }
  };

  const dirty = form !== null && saved !== null && JSON.stringify(form) !== JSON.stringify(saved);
  const fields = fieldsFor(provider.kind);
  const agy = provider.kind === "antigravity";

  return (
    <SectionCard icon={SlidersHorizontal} title={t("params.title", { model: model.id })}>
      {form === null ? (
        <p className="px-3 py-3 text-muted-foreground">{status?.text ?? t("common.loading")}</p>
      ) : (
        <form
          className="flex flex-col gap-3 px-3 py-3"
          onSubmit={(e) => {
            e.preventDefault();
            void save(form);
          }}
        >
          <p className="text-xs text-muted-foreground">
            {t(agy ? "antigravity.thinking" : provider.kind === "ollama" ? "params.emptyOllama" : "params.emptyOpenai")}
            {provider.kind === "anthropic" && ` ${t("params.anthropicSampling")}`}
          </p>
          <div className="grid grid-cols-[11.25rem_8.75rem_1fr] items-center gap-x-3 gap-y-2">
            {fields.map((f) => (
              <label key={f.key} className="contents">
                <span className="text-muted-foreground">{t(`params.${f.key}`)}</span>
                <Input
                  name={f.key}
                  value={form[f.key]}
                  placeholder={f.key === "timeoutSecs" ? "300" : t("params.serverValue")}
                  inputMode="decimal"
                  onChange={(e) => setForm({ ...form, [f.key]: e.target.value })}
                  className="h-7 text-xs"
                />
                <span className="text-[0.6875rem] text-muted-foreground">
                  {[
                    t(`params.${f.key}Hint`),
                    f.key === "numCtx" && model.contextLength !== null && t("params.numCtxMax", { size: formatContext(model.contextLength) }),
                    f.key === "numCtx" && loaded?.contextLength != null && t("params.numCtxLoaded", { size: formatContext(loaded.contextLength) }),
                  ]
                    .filter(Boolean)
                    .join(" ")}
                </span>
              </label>
            ))}
            <label className="contents">
              <span className="text-muted-foreground">{t("params.reasoning")}</span>
              <select
                name="reasoning"
                value={form.reasoning}
                onChange={(e) => setForm({ ...form, reasoning: e.target.value })}
                className="h-7 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
              >
                <option value="">{agy ? t("antigravity.thinkingDefault") : t("params.serverValue")}</option>
                {/* A level saved before the type of the provider changed stays visible. */}
                {REASONING.filter((r) => reasoningFor(provider.kind).includes(r) || r === saved?.reasoning).map((r) => (
                  <option key={r} value={r}>
                    {t(`params.reasoningLevel.${r}`)}
                  </option>
                ))}
              </select>
              <span className="text-[0.6875rem] text-muted-foreground">{!agy && t("params.reasoningHint")}</span>
            </label>
            {!agy && <label className="contents">
              <span className="text-muted-foreground">{t("params.tools")}</span>
              <select
                name="tools"
                value={form.tools}
                onChange={(e) => setForm({ ...form, tools: e.target.value })}
                className="h-7 rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring"
              >
                <option value="">{t("params.toolsAuto")}</option>
                <option value="on">{t("params.toolsOn")}</option>
                <option value="off">{t("params.toolsOff")}</option>
              </select>
              <span className="text-[0.6875rem] text-muted-foreground">
                {model.supportsTools === null
                  ? t("params.toolsUnknown")
                  : model.supportsTools
                    ? t("params.toolsDeclared")
                    : t("params.toolsNotDeclared")}{" "}
                {t("params.toolsPrivacy")}
              </span>
            </label>}
          </div>
          {provider.kind === "openai" && (
            <p className="text-xs text-muted-foreground">
              {loaded?.contextLength != null
                ? t("params.openaiContextLoaded", { size: formatContext(loaded.contextLength) })
                : t("params.openaiContext")}
            </p>
          )}
          <div className="flex items-center gap-2">
            <Button type="submit" size="sm" disabled={!dirty}>
              {t("common.save")}
            </Button>
            {!agy && <Button
              type="button"
              size="sm"
              variant="ghost"
              disabled={Object.values(saved ?? {}).every((v) => v === "") && Object.values(form).every((v) => v === "")}
              onClick={() => void save(toForm({}))}
            >
              {t("params.reset")}
            </Button>}
            {status && (
              <span className={status.ok ? "text-xs text-ok" : "text-xs text-destructive select-text"}>{status.text}</span>
            )}
          </div>
        </form>
      )}
    </SectionCard>
  );
}
