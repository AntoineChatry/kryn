import { t } from "@/i18n";
import { cn } from "@/lib/utils";
import { modelKey, parseModelKey, useChatModels } from "./useChatModels";

/**
 * Native select grouped by provider. The current value stays selectable even if the
 * provider no longer lists it (shown as unavailable).
 */
export function ModelPicker({
  value,
  onChange,
  disabled,
  className,
}: {
  value: { providerId: number; model: string } | null;
  onChange(v: { providerId: number; model: string }): void;
  disabled?: boolean;
  className?: string;
}) {
  const groups = useChatModels();
  const current = value ? modelKey(value.providerId, value.model) : "";
  const listed = groups.some((g) => g.models?.some((m) => modelKey(g.provider.id, m.id) === current));
  const loading = groups.some((g) => g.models === null);

  return (
    <select
      value={current}
      disabled={disabled}
      onChange={(e) => {
        const v = parseModelKey(e.target.value);
        if (v) onChange(v);
      }}
      className={cn(
        "h-7 max-w-[320px] min-w-0 truncate rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring disabled:opacity-60",
        className,
      )}
    >
      {!value && <option value="">{loading ? t("picker.loading") : t("picker.choose")}</option>}
      {value && !listed && (
        <option value={current}>
          {value.model} {loading ? "" : t("picker.unavailable")}
        </option>
      )}
      {groups.map((g) => (
        <optgroup
          key={g.provider.id}
          label={
            g.error
              ? t("picker.unreachableGroup", { name: g.provider.name })
              : g.models === null
                ? t("picker.loadingGroup", { name: g.provider.name })
                : g.provider.name
          }
        >
          {(g.models ?? []).map((m) => (
            <option key={m.id} value={modelKey(g.provider.id, m.id)}>
              {m.id}
              {m.loaded ? ` ${t("picker.loaded")}` : ""}
            </option>
          ))}
        </optgroup>
      ))}
    </select>
  );
}
