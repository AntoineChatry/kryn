import { ChatgptLogo } from "@/components/ChatgptLogo";
import { t } from "@/i18n";
import { ipc } from "@/lib/ipc";

/** Kryn cannot read what is left of the plan: only OpenAI shows it. */
export function ManageUsage() {
  return (
    <button
      type="button"
      className="text-xs whitespace-nowrap text-primary hover:underline"
      onClick={() => void ipc.openExternal("https://chatgpt.com/settings/usage")}
    >
      {t("chatgpt.manageUsage")}
    </button>
  );
}

/** Next to the message box: these messages use the plan of the user. */
export function ChatgptPlan() {
  return (
    <span className="flex items-center gap-1.5 text-[0.6875rem] whitespace-nowrap text-muted-foreground" title={t("chatgpt.rules")}>
      <ChatgptLogo className="size-3.5" /> {t("chatgpt.using")} <ManageUsage />
    </span>
  );
}
