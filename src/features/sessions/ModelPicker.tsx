import { t } from "@/i18n";
import type { ModelSource } from "@/lib/agent-model";
import type { AgentRole } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { modelKey, parseModelKey, useChatModels, type WithAgy } from "./useChatModels";

/** Why this model is proposed. `null`: the user picked it here. */
export function ModelOrigin({ source, role }: { source: ModelSource | null; role?: AgentRole }) {
  return (
    <span className="text-xs text-muted-foreground">
      {source === "role" && role
        ? t("routing.source.role", { role: t(`agents.roleName.${role}`) })
        : t(`routing.source.${source ?? "picked"}`)}
    </span>
  );
}

/**
 * Native select grouped by provider. The current value stays selectable even if the
 * provider no longer lists it (shown as unavailable).
 */
export function ModelPicker({
  value,
  onChange,
  disabled,
  className,
  agy,
  localOnly,
  none,
}: {
  value: { providerId: number; model: string } | null;
  onChange(v: { providerId: number; model: string }): void;
  disabled?: boolean;
  className?: string;
  agy?: WithAgy;
  /** For a project that only uses local models. */
  localOnly?: boolean;
  /** First choice of the list: no model. */
  none?: { label: string; choose(): void };
}) {
  const groups = useChatModels(agy, localOnly);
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
        else none?.choose();
      }}
      className={cn(
        "h-7 max-w-[20rem] min-w-0 truncate rounded-md border border-input bg-input/30 px-2 text-xs outline-none focus-visible:border-ring disabled:opacity-60",
        className,
      )}
    >
      {none && <option value="">{none.label}</option>}
      {!value && !none && <option value="">{loading ? t("picker.loading") : t("picker.choose")}</option>}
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
