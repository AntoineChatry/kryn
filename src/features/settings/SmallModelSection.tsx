import { Sparkles, X } from "lucide-react";
import { useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { t } from "@/i18n";
import { KEYS, settings } from "@/lib/settings";

/** `kryn_core::assist::SmallModel`. */
export interface SmallModel {
  providerId: number;
  model: string;
  titles: boolean;
  commits: boolean;
  /** Answers for the commands at the Auto level. */
  review: boolean;
}

/** `null`: none chosen, or a value that is not one. */
export function readSmallModel(v: unknown): SmallModel | null {
  if (typeof v !== "object" || v === null) return null;
  const o = v as Record<string, unknown>;
  if (typeof o.providerId !== "number" || typeof o.model !== "string" || !o.model.trim()) return null;
  return { providerId: o.providerId, model: o.model, titles: o.titles === true, commits: o.commits === true, review: o.review === true };
}

/** A second model, for the titles of the sessions and the messages of commits and the commands of the Auto level. Off by default. */
export function SmallModelSection() {
  const [small, setSmall] = useState(() => readSmallModel(settings.get<unknown>(KEYS.smallModel, null)));
  const change = (next: SmallModel | null) => {
    setSmall(next);
    if (next) settings.set(KEYS.smallModel, next);
    else void settings.remove(KEYS.smallModel);
  };
  return (
    <SectionCard icon={Sparkles} title={t("smallModel.title")}>
      <div className="flex flex-col gap-3 px-3 py-3">
        <p className="text-xs text-muted-foreground">{t("smallModel.intro")}</p>
        <div className="flex items-center gap-4">
          <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("smallModel.model")}</span>
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <ModelPicker
              value={small}
              onChange={(v) => change({ titles: true, commits: true, review: false, ...small, ...v })}
              agy="alone"
            />
            {small && (
              <Button variant="ghost" size="icon-sm" onClick={() => change(null)} title={t("smallModel.none")} aria-label={t("smallModel.none")}>
                <X />
              </Button>
            )}
          </div>
        </div>
        {small && (
          <>
            <div className="flex items-center gap-4">
              <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("smallModel.titles")}</span>
              <Switch checked={small.titles} onChange={(titles) => change({ ...small, titles })} label={t("smallModel.titles")} />
            </div>
            <div className="flex items-center gap-4">
              <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("smallModel.commits")}</span>
              <Switch checked={small.commits} onChange={(commits) => change({ ...small, commits })} label={t("smallModel.commits")} />
            </div>
            <div className="flex items-center gap-4">
              <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("smallModel.review")}</span>
              <Switch checked={small.review} onChange={(review) => change({ ...small, review })} label={t("smallModel.review")} />
            </div>
            <p className="text-xs text-muted-foreground">{t("smallModel.hint")}</p>
            <p className="text-xs text-muted-foreground">{t("smallModel.reviewHint")}</p>
          </>
        )}
      </div>
    </SectionCard>
  );
}
