import { CircleDollarSign, Plus, Trash2 } from "lucide-react";
import { useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { t } from "@/i18n";
import type { Price } from "@/lib/cost";
import { cn } from "@/lib/utils";
import { useCosts } from "@/stores/costs";
import { useProviders } from "@/stores/providers";
import { useSessions } from "@/stores/sessions";

type Draft = Record<"model" | "provider" | "input" | "output" | "cacheRead" | "cacheWrite", string>;

const text = (n: number | null) => (n === null ? "" : String(n));
const toDraft = (p: Price): Draft => ({ model: p.model, provider: p.providerId === null ? "" : String(p.providerId), input: text(p.input), output: text(p.output), cacheRead: text(p.cacheRead), cacheWrite: text(p.cacheWrite) });
/** `undefined`: not a price. */
const amount = (s: string) => {
  const n = Number(s.trim().replace(",", "."));
  return s.trim() !== "" && Number.isFinite(n) && n >= 0 ? n : undefined;
};
/** `null`: not complete yet, kept on screen only. */
function toPrice(d: Draft): Price | null {
  const input = amount(d.input);
  const output = amount(d.output);
  const cache = (s: string) => (s.trim() === "" ? null : amount(s));
  const cacheRead = cache(d.cacheRead);
  const cacheWrite = cache(d.cacheWrite);
  if (!d.model.trim() || input === undefined || output === undefined || cacheRead === undefined || cacheWrite === undefined) return null;
  return { model: d.model.trim(), providerId: d.provider ? Number(d.provider) : null, input, output, cacheRead, cacheWrite };
}

const FIELDS = ["input", "output", "cacheRead", "cacheWrite"] as const;

/** Estimated cost: off by default; prices given by the user, Kryn knows none. */
export function CostSection() {
  const { costs, change } = useCosts();
  const [rows, setRows] = useState<Draft[]>(() => costs.prices.map(toDraft));
  const models = [...new Set(useSessions((s) => s.sessions).map((s) => s.model))];
  const providers = useProviders((s) => s.providers);

  const edit = (next: Draft[]) => {
    setRows(next);
    change({ ...costs, prices: next.map(toPrice).filter((p): p is Price => p !== null) });
  };
  const input = "h-7 w-full rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring";

  return (
    <SectionCard icon={CircleDollarSign} title={t("costs.title")}>
      <div className="flex flex-col gap-3 px-3 py-3">
        <div className="flex items-center gap-4">
          <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("costs.show")}</span>
          <Switch checked={costs.enabled} onChange={(enabled) => change({ ...costs, enabled })} label={t("costs.show")} />
        </div>
        {costs.enabled && (
          <>
            <div className="flex items-center gap-4">
              <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("costs.currency")}</span>
              <input
                name="currency"
                value={costs.currency}
                maxLength={8}
                onChange={(e) => change({ ...costs, currency: e.target.value })}
                className={cn(input, "w-16")}
              />
            </div>
            <p className="text-xs text-muted-foreground">{t("costs.hint")}</p>
            {rows.length > 0 && (
              <table className="w-full text-left text-xs">
                <thead className="text-muted-foreground">
                  <tr>
                    <th className="pb-1 font-normal">{t("costs.model")}</th>
                    <th className="w-36 pb-1 pl-2 font-normal">{t("costs.provider")}</th>
                    {FIELDS.map((f) => (
                      <th key={f} className="w-28 pb-1 pl-2 font-normal whitespace-nowrap">
                        {t(`costs.${f}`)}
                      </th>
                    ))}
                    <th className="w-8" />
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r, i) => {
                    const set = (k: keyof Draft, v: string) => edit(rows.map((x, j) => (j === i ? { ...x, [k]: v } : x)));
                    const wrong = (k: (typeof FIELDS)[number]) =>
                      r[k].trim() !== "" && amount(r[k]) === undefined;
                    return (
                      <tr key={i}>
                        <td className="py-0.5">
                          <input
                            name="model"
                            list="cost-models"
                            value={r.model}
                            placeholder={t("costs.modelPlaceholder")}
                            onChange={(e) => set("model", e.target.value)}
                            className={input}
                          />
                        </td>
                        <td className="py-0.5 pl-2">
                          <select name="provider" value={r.provider} onChange={(e) => set("provider", e.target.value)} className={input}>
                            <option value="">{t("costs.anyProvider")}</option>
                            {providers.map((p) => (
                              <option key={p.id} value={p.id}>
                                {p.name}
                              </option>
                            ))}
                            {r.provider && !providers.some((p) => String(p.id) === r.provider) && (
                              <option value={r.provider}>{t("costs.removedProvider")}</option>
                            )}
                          </select>
                        </td>
                        {FIELDS.map((f) => (
                          <td key={f} className="py-0.5 pl-2">
                            <input
                              name={f}
                              inputMode="decimal"
                              value={r[f]}
                              placeholder={f === "input" || f === "output" ? "0" : "—"}
                              onChange={(e) => set(f, e.target.value)}
                              aria-invalid={wrong(f)}
                              className={cn(input, wrong(f) && "border-destructive")}
                            />
                          </td>
                        ))}
                        <td className="py-0.5 pl-1">
                          <Button size="icon-sm" variant="ghost" title={t("common.remove")} onClick={() => edit(rows.filter((_, j) => j !== i))}>
                            <Trash2 />
                          </Button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            )}
            <datalist id="cost-models">
              {models.map((m) => (
                <option key={m} value={m} />
              ))}
            </datalist>
            <div>
              <Button size="sm" variant="outline" onClick={() => setRows([...rows, { model: "", provider: "", input: "", output: "", cacheRead: "", cacheWrite: "" }])}>
                <Plus /> {t("costs.add")}
              </Button>
            </div>
          </>
        )}
      </div>
    </SectionCard>
  );
}
