import { LogOut } from "lucide-react";
import { useEffect, useState } from "react";
import { ChatgptLogo } from "@/components/ChatgptLogo";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { ManageUsage } from "@/features/sessions/ChatgptPlan";
import { t } from "@/i18n";
import { errorMessage, ipc, type ChatgptAccount, type ProviderConfig } from "@/lib/ipc";
import { useProviders } from "@/stores/providers";

/** The sign-in to ChatGPT, in the browser of the user: in place of an API key. */
export function ChatgptSection({ provider }: { provider: ProviderConfig }) {
  const { load, test, loadModels } = useProviders();
  const models = useProviders((s) => s.models[provider.id]);
  const [account, setAccount] = useState<ChatgptAccount | null>(null);
  const [waiting, setWaiting] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [welcome, setWelcome] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Again after the models: a sign-in that has ended is found when they are asked.
  useEffect(() => {
    ipc.chatgptAccount(provider.id).then(setAccount, (e) => setError(errorMessage(e)));
  }, [provider.id, models]);

  const changed = async () => {
    await load();
    void test(provider.id);
    void loadModels(provider.id);
  };

  const signIn = async () => {
    setWaiting(true);
    setError(null);
    setNotice(null);
    try {
      const a = await ipc.chatgptSignIn(provider.id, t("mcp.signInPage"));
      setWaiting(false);
      setAccount(a);
      setWelcome(a.first);
      await changed();
    } catch (e) {
      // Replaced by another attempt, which goes on, or given up by the user.
      if ((e as { message?: string }).message === "The sign-in was cancelled.") return;
      setError(errorMessage(e));
      setWaiting(false);
    }
  };

  const signOut = async () => {
    setLeaving(true);
    setWaiting(false);
    setError(null);
    try {
      const confirmed = await ipc.chatgptSignOut(provider.id);
      setNotice(confirmed ? null : t("chatgpt.notConfirmed"));
      setAccount(await ipc.chatgptAccount(provider.id));
      await changed();
    } catch (e) {
      setError(errorMessage(e));
    } finally {
      setLeaving(false);
    }
  };

  // Not disabled while the user signs in: another click opens the page again.
  const button = (
    <button
      type="button"
      data-oai-siwc-button
      onClick={() => void signIn()}
      className="flex h-9 w-fit items-center gap-2 rounded-full border border-white/20 bg-black px-4 text-sm font-medium text-white outline-none hover:bg-neutral-800 focus-visible:ring-2 focus-visible:ring-ring"
    >
      <ChatgptLogo className="size-5" /> {t("chatgpt.continue")}
    </button>
  );

  return (
    <div className="flex flex-col gap-2.5 border-t border-border px-3 py-3">
      {account?.signedIn && (
        <div className="flex flex-wrap items-center gap-3">
          <span className="select-text">{account.email ? t("chatgpt.signedInAs", { email: account.email }) : t("chatgpt.signedIn")}</span>
          {account.plan && <ManageUsage />}
          <Button type="button" size="sm" variant="outline" disabled={leaving} onClick={() => void signOut()}>
            <LogOut /> {t("mcp.signOut")}
          </Button>
        </div>
      )}
      {account && !account.plan && (
        <>
          <div>
            <p className="font-medium">{t("chatgpt.usePlan")}</p>
            <p className="text-xs text-muted-foreground">{t(account.signedIn ? "chatgpt.planOff" : "chatgpt.usePlanText")}</p>
          </div>
          {button}
        </>
      )}
      {waiting && (
        <p className="flex items-center gap-2 text-xs text-muted-foreground">
          {t("chatgpt.waiting")}
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={() => {
              setWaiting(false);
              void ipc.chatgptSignInStop();
            }}
          >
            {t("common.cancel")}
          </Button>
        </p>
      )}
      {notice && <p className="text-xs text-warn">{notice}</p>}
      {error && <p className="text-destructive select-text">{error}</p>}

      <AlertDialog open={welcome} onOpenChange={setWelcome}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("chatgpt.welcome")}</AlertDialogTitle>
            <AlertDialogDescription>{t("chatgpt.welcomeText")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <ManageUsage />
            <AlertDialogAction>{t("chatgpt.gotIt")}</AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  );
}
