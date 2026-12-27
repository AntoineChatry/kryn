import { Keyboard } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { bindingLabel, bindingOf, describeShortcut, record, SHORTCUTS, useShortcutKeys } from "@/lib/shortcuts";
import { cn } from "@/lib/utils";

/** The shortcuts, each changed by pressing the new keys. */
export function ShortcutsSection() {
  const { overrides, change, reset } = useShortcutKeys();
  const [recording, setRecording] = useState<string | null>(null);
  const [error, setError] = useState<{ id: string; text: string } | null>(null);

  useEffect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      // Before the shortcuts of the application and the fields.
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.type !== "keydown") return;
      const r = record(e, recording, useShortcutKeys.getState().overrides);
      if (r.kind === "wait") return;
      if (r.kind === "error") return setError({ id: recording, text: r.error });
      if (r.kind === "ok") change(recording, r.binding);
      setError(null);
      setRecording(null);
    };
    const stop = () => setRecording(null);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("keyup", onKey, true);
    window.addEventListener("blur", stop);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("keyup", onKey, true);
      window.removeEventListener("blur", stop);
    };
  }, [recording, change]);

  return (
    <SectionCard icon={Keyboard} title={t("settings.shortcuts")}>
      <div className="flex flex-col gap-2 px-3 py-3">
        <table className="w-full text-left">
          <tbody>
            {SHORTCUTS.map((s) => {
              const b = bindingOf(s, overrides);
              const changed = s.id in overrides;
              const now = recording === s.id;
              return (
                <tr key={s.id} className="group">
                  <td className="w-[12.5rem] py-0.5">
                    <kbd
                      className={cn(
                        "rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[0.6875rem]",
                        now && "border-primary text-primary",
                        !b && !now && "text-muted-foreground",
                      )}
                    >
                      {now ? t("shortcuts.press") : b ? bindingLabel(b) : t("shortcuts.none")}
                    </kbd>
                  </td>
                  <td className="py-0.5 text-muted-foreground">
                    {describeShortcut(s.action)}
                    {error?.id === s.id && <span className="ml-2 text-xs text-destructive">{error.text}</span>}
                  </td>
                  <td className="py-0.5 text-right whitespace-nowrap">
                    <Button
                      variant="ghost"
                      size="xs"
                      onClick={() => {
                        setError(null);
                        setRecording(now ? null : s.id);
                      }}
                    >
                      {now ? t("common.cancel") : t("shortcuts.change")}
                    </Button>
                    {b && (
                      <Button variant="ghost" size="xs" onClick={() => change(s.id, null)}>
                        {t("shortcuts.remove")}
                      </Button>
                    )}
                    {changed && (
                      <Button variant="ghost" size="xs" onClick={() => change(s.id, undefined)}>
                        {t("shortcuts.reset")}
                      </Button>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
        <div className="flex items-center gap-3">
          <p className="flex-1 text-xs text-muted-foreground">{t("shortcuts.hint")}</p>
          <Button variant="outline" size="sm" disabled={Object.keys(overrides).length === 0} onClick={() => reset()}>
            {t("shortcuts.resetAll")}
          </Button>
        </div>
      </div>
    </SectionCard>
  );
}
