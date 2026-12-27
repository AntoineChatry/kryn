import { CloudDownload } from "lucide-react";
import { useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { t } from "@/i18n";
import { KEYS, settings } from "@/lib/settings";
import { useUi } from "@/stores/ui";
import { useUpdates } from "@/stores/updates";

export function UpdatesSection() {
  const { supported, found, latest, checking, error, open, check, setOpen } = useUpdates();
  const version = useUi((s) => s.status?.version);
  const [auto, setAuto] = useState(() => settings.get(KEYS.updates, true));
  return (
    <SectionCard icon={CloudDownload} title={t("updates.section")}>
      <div className="flex flex-col gap-3 px-3 py-3">
        <div className="flex items-center gap-4">
          <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("settings.version")}</span>
          <code className="font-mono text-xs">{version}</code>
          {supported && (
            <Button variant="outline" size="sm" disabled={checking} onClick={() => void check()}>
              {t(checking ? "updates.checking" : "updates.check")}
            </Button>
          )}
          {found && (
            <Button size="sm" onClick={() => setOpen(true)}>
              {t("updates.see", { version: found.version })}
            </Button>
          )}
          {latest && <span className="text-xs text-muted-foreground">{t("updates.latest")}</span>}
        </div>
        {error && !open && <p className="text-xs text-destructive select-text">{error}</p>}
        {supported === false && <p className="text-xs text-muted-foreground">{t("updates.unsupported")}</p>}
        {supported && (
          <div className="flex items-center gap-4">
            <span className="w-[12.5rem] shrink-0 text-muted-foreground">{t("updates.auto")}</span>
            <Switch
              checked={auto}
              label={t("updates.auto")}
              onChange={(on) => {
                setAuto(on);
                if (on) void settings.remove(KEYS.updates);
                else settings.set(KEYS.updates, false);
              }}
            />
            <span className="text-xs text-muted-foreground">{t("updates.autoHint")}</span>
          </div>
        )}
      </div>
    </SectionCard>
  );
}
