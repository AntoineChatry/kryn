import { Waypoints, X } from "lucide-react";
import { useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import { Button } from "@/components/ui/button";
import { ModelPicker } from "@/features/sessions/ModelPicker";
import { t } from "@/i18n";
import { errorMessage, type AgentRole, type Route } from "@/lib/ipc";
import { useAgents } from "@/stores/agents";
import { AgentTile, ROLES } from "./identity";

/** Model proposed for each type of task. Saved at once. */
export function RoutingCard() {
  const { agents, routes, setRoute } = useAgents();
  const [error, setError] = useState<string | null>(null);
  const change = (role: AgentRole, model: Omit<Route, "role"> | null) =>
    setRoute(role, model).then(
      () => setError(null),
      (e) => setError(errorMessage(e)),
    );
  return (
    <SectionCard icon={Waypoints} title={t("routing.title")}>
      <p className="px-3 pt-3 text-muted-foreground">{t("routing.intro")}</p>
      <ul className="divide-y divide-border">
        {ROLES.filter((r) => r !== "custom").map((role) => {
          const route = routes.find((r) => r.role === role) ?? null;
          const own = agents.filter((a) => a.role === role && a.model !== null).map((a) => a.name);
          return (
            <li key={role} className="flex items-center gap-3 px-3 py-2.5">
              <AgentTile role={role} className="size-7" />
              <div className="flex min-w-0 flex-1 flex-col">
                <span className="font-medium">{t(`agents.roleName.${role}`)}</span>
                {own.length > 0 && (
                  <span className="text-xs text-muted-foreground">{t("routing.own", { names: own.join(", ") })}</span>
                )}
              </div>
              {route ? (
                <Button size="icon-sm" variant="ghost" title={t("routing.clear")} onClick={() => void change(role, null)}>
                  <X />
                </Button>
              ) : (
                <span className="text-xs text-muted-foreground">{t("routing.none")}</span>
              )}
              <ModelPicker value={route} onChange={(v) => void change(role, v)} />
            </li>
          );
        })}
      </ul>
      {error && <p className="px-3 pb-3 text-destructive select-text">{error}</p>}
      <p className="border-t border-border px-3 py-2.5 text-xs text-muted-foreground">{t("routing.order")}</p>
    </SectionCard>
  );
}
