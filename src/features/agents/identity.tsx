import {
  BookOpen,
  Bot,
  Brain,
  Bug,
  Code,
  Database,
  FlaskConical,
  Globe,
  ListTodo,
  MessageCircle,
  Palette,
  PenTool,
  Rocket,
  ScanSearch,
  Shield,
  Sparkles,
  Telescope,
  Terminal,
  Wrench,
  Zap,
  type LucideIcon,
} from "lucide-react";
import { t } from "@/i18n";
import type { AgentLook, AgentRole, AgentSpec, Session, SessionAgent } from "@/lib/ipc";
import { cn } from "@/lib/utils";

/** The icons that can be chosen: same names as `ICONS` in `agents.rs`. */
export const AGENT_ICONS: Record<string, LucideIcon> = {
  "list-todo": ListTodo,
  code: Code,
  "scan-search": ScanSearch,
  bug: Bug,
  telescope: Telescope,
  "flask-conical": FlaskConical,
  sparkles: Sparkles,
  bot: Bot,
  brain: Brain,
  rocket: Rocket,
  shield: Shield,
  "book-open": BookOpen,
  "pen-tool": PenTool,
  database: Database,
  globe: Globe,
  terminal: Terminal,
  palette: Palette,
  wrench: Wrench,
  "message-circle": MessageCircle,
  zap: Zap,
};

const ROLE_ICONS: Record<AgentRole, string> = {
  planner: "list-todo",
  coder: "code",
  reviewer: "scan-search",
  debugger: "bug",
  researcher: "telescope",
  tester: "flask-conical",
  custom: "sparkles",
};

export const ROLES = Object.keys(ROLE_ICONS) as AgentRole[];

/** Colours offered, white glyphs stay readable on each (DESIGN §5.0). */
export const AGENT_COLORS = [
  "#5458c3",
  "#23b27a",
  "#7c5ce0",
  "#e0506a",
  "#22b8cf",
  "#e58a2e",
  "#5f7191",
  "#c2417f",
  "#2f7fd6",
  "#8a6d3b",
];

/** `null`: the general assistant. */
export const roleColor = (role: AgentRole | null) => (role ? `var(--role-${role})` : "var(--primary)");

/** The colour chosen for the agent, otherwise that of its role. */
export const agentColor = (role: AgentRole | null, look?: Partial<AgentLook> | null) => look?.color ?? roleColor(role);

/** Not translated: "Assistant" is a name, like those of the presets. */
export const agentName = (agent: Pick<SessionAgent, "name"> | null) => agent?.name ?? "Assistant";

/** Who answers in a session, unless another agent is asked. */
export const answers = (s: Pick<Session, "agent" | "antigravity">) => (s.antigravity ? "Antigravity" : agentName(s.agent));

export const agentDescription = (agent: Pick<AgentSpec, "description" | "role">) =>
  agent.description || t(`agents.roleDescription.${agent.role}`);

/** Square in the colour of the agent with a white glyph (DESIGN §5.0), or its image. */
export function AgentTile({
  role,
  look,
  className,
}: {
  role: AgentRole | null;
  look?: Partial<AgentLook> | null;
  className?: string;
}) {
  if (look?.image)
    return (
      <img aria-hidden alt="" src={look.image} className={cn("size-8 shrink-0 rounded-md object-cover", className)} />
    );
  const Icon = (look?.icon && AGENT_ICONS[look.icon]) || (role ? AGENT_ICONS[ROLE_ICONS[role]] : Bot);
  return (
    <span
      aria-hidden
      style={{ backgroundColor: agentColor(role, look) }}
      className={cn("flex size-8 shrink-0 items-center justify-center rounded-md text-white", className)}
    >
      <Icon className="size-3/5" strokeWidth={2} />
    </span>
  );
}
