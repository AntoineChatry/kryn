import { Bot, Bug, Code, FlaskConical, ListTodo, ScanSearch, Sparkles, Telescope, type LucideIcon } from "lucide-react";
import { t } from "@/i18n";
import type { AgentRole, AgentSpec, SessionAgent } from "@/lib/ipc";
import { cn } from "@/lib/utils";

const ICONS: Record<AgentRole, LucideIcon> = {
  planner: ListTodo,
  coder: Code,
  reviewer: ScanSearch,
  debugger: Bug,
  researcher: Telescope,
  tester: FlaskConical,
  custom: Sparkles,
};

export const ROLES = Object.keys(ICONS) as AgentRole[];

/** `null`: the general assistant. */
export const roleColor = (role: AgentRole | null) => (role ? `var(--role-${role})` : "var(--primary)");

/** Not translated: "Assistant" is a name, like those of the presets. */
export const agentName = (agent: Pick<SessionAgent, "name"> | null) => agent?.name ?? "Assistant";

export const agentDescription = (agent: Pick<AgentSpec, "description" | "role">) =>
  agent.description || t(`agents.roleDescription.${agent.role}`);

/** Square in the colour of the role with a white glyph (DESIGN §5.0). */
export function AgentTile({ role, className }: { role: AgentRole | null; className?: string }) {
  const Icon = role ? ICONS[role] : Bot;
  return (
    <span
      aria-hidden
      style={{ backgroundColor: roleColor(role) }}
      className={cn("flex size-8 shrink-0 items-center justify-center rounded-md text-white", className)}
    >
      <Icon className="size-3/5" strokeWidth={2} />
    </span>
  );
}
