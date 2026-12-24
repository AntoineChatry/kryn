import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import type { Session } from "@/lib/ipc";
import { useAgents } from "@/stores/agents";
import { useSessions } from "@/stores/sessions";

/** A session keeps the tools chosen for the assistant when it was created: shown once they are no longer the same. */
export function UpdateTools({ session }: { session: Session }) {
  const chosen = useAgents((s) => s.assistantTools);
  const updateTools = useSessions((s) => s.updateTools);
  const sending = useSessions((s) => s.sending.has(session.id));
  if (session.agent || session.rootId !== null || !chosen) return null;
  const added = chosen.filter((n) => !session.mcpTools.includes(n));
  const removed = session.mcpTools.filter((n) => !chosen.includes(n));
  if (added.length + removed.length === 0) return null;
  const changes = [...added.map((n) => `+ ${n}`), ...removed.map((n) => `− ${n}`)];
  return (
    <Button
      type="button"
      size="sm"
      variant="ghost"
      disabled={session.status === "running" || sending}
      title={`${t("chat.updateToolsHint")}\n${changes.join("\n")}${session.permissionLevel === "readonly" ? `\n${t("chat.updateToolsReadonly")}` : ""}`}
      onClick={() => void updateTools(session.id)}
    >
      <RefreshCw /> {t("chat.updateTools")}
    </Button>
  );
}
