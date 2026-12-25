import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import type { Message, Session, ToolUpdate } from "@/lib/ipc";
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

/** The updates told to the model with the message `m`, above it; without `m`, those that wait for the next one. */
export function ToolUpdates({ updates, messages, m, readonly }: { updates: ToolUpdate[] | undefined; messages: Message[] | undefined; m?: Message; readonly?: boolean }) {
  if (m && m.role !== "user") return null;
  const here = updates?.filter((u) => messages?.find((x) => x.role === "user" && x.id > u.after)?.id === m?.id);
  return here?.map((u) => (
    <p key={u.id} data-tool-update={u.id} className="mb-3 flex flex-wrap items-center gap-x-2 px-3 text-xs text-muted-foreground">
      <RefreshCw className="size-3.5 shrink-0" />
      <span>{t("chat.toolsUpdated")}</span>
      <span className="font-mono break-all">{[...u.added.map((n) => `+ ${n}`), ...u.removed.map((n) => `− ${n}`)].join(", ")}</span>
      {!m && !readonly && <span>{t("chat.toolsUpdatedPending")}</span>}
    </p>
  ));
}
