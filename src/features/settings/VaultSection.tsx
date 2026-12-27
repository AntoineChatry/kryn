import { LockKeyhole, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { SectionCard } from "@/components/layout/SectionCard";
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { Button } from "@/components/ui/button";
import { formatDateTime, t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { errorMessage, ipc, type VaultItem, type VaultStatus } from "@/lib/ipc";
import { useProviders } from "@/stores/providers";

type Question = { kind: "file" } | { kind: "startOver" } | { kind: "remove"; reference: string };

function usedBy({ usedBy: u, reference }: VaultItem) {
  if (!u) return t("vault.unused", { reference });
  if (u.kind === "provider") return t("vault.apiKey", { name: u.name });
  return u.kind === "signIn" ? t("vault.signIn", { name: u.name }) : t("vault.value", { name: u.name, value: u.value });
}

/** Secrets kept by Kryn: what they are for, never their value. */
export function VaultSection() {
  const [status, setStatus] = useState<VaultStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [question, setQuestion] = useState<Question | null>(null);
  const [busy, setBusy] = useState(false);

  const load = () => ipc.vaultStatus().then(setStatus, (e) => setError(errorMessage(e)));
  useEffect(() => void load(), []);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorMessage(e));
    }
    await load();
    setBusy(false);
  };

  const answer = (q: Question) =>
    run(async () => {
      if (q.kind === "file") return ipc.vaultMoveKey("file");
      if (q.kind === "remove") {
        if (!(await ipc.vaultRemove(q.reference))) throw new Error(t("chatgpt.notConfirmed"));
        return;
      }
      await ipc.vaultStartOver();
      await useProviders.getState().load();
    });

  const row = "flex items-start gap-4";
  const label = "w-[12.5rem] shrink-0 text-muted-foreground";

  return (
    <SectionCard icon={LockKeyhole} title={t("vault.title")}>
      <div className="flex flex-col gap-3 px-3 py-3">
        <p className="text-xs text-muted-foreground">{t("vault.intro")}</p>
        {error && <p className="text-destructive select-text">{error}</p>}
        {status?.error && (
          <div className="flex flex-col items-start gap-2">
            <p className="text-destructive select-text">{translateMessage(status.error)}</p>
            {status.lost ? (
              <>
                <p className="text-xs text-muted-foreground">{t("vault.lostHint")}</p>
                <Button size="sm" variant="destructive" disabled={busy} onClick={() => setQuestion({ kind: "startOver" })}>
                  {t("vault.startOver")}
                </Button>
              </>
            ) : (
              <Button size="sm" variant="outline" disabled={busy} onClick={() => run(async () => {})}>
                {t("vault.retry")}
              </Button>
            )}
          </div>
        )}
        {status && !status.error && (
          <>
            <div className={row}>
              <span className={label}>{t("vault.key")}</span>
              <div className="flex min-w-0 flex-1 flex-col items-start gap-1.5">
                <span>{t(`vault.place.${status.keyPlace ?? "none"}`)}</span>
                {status.unfinished && <span className="text-xs text-warn">{t("vault.unfinished")}</span>}
                {status.keyPlace === "file" && <span className="text-xs text-warn">{t("vault.fileHint")}</span>}
                {status.keychain && status.keyPlace && (
                  <div className="flex gap-2">
                    {(status.keyPlace === "file" || status.unfinished) && (
                      <Button size="sm" variant="outline" disabled={busy} onClick={() => run(() => ipc.vaultMoveKey("keychain"))}>
                        {t("vault.toKeychain")}
                      </Button>
                    )}
                    {(status.keyPlace === "keychain" || status.unfinished) && (
                      <Button size="sm" variant="outline" disabled={busy} onClick={() => setQuestion({ kind: "file" })}>
                        {t("vault.toFile")}
                      </Button>
                    )}
                  </div>
                )}
              </div>
            </div>
            <div className={row}>
              <span className={label}>{t("vault.items")}</span>
              {status.items.length === 0 ? (
                <span className="text-muted-foreground">{t("vault.empty")}</span>
              ) : (
                <ul className="flex min-w-0 flex-1 flex-col gap-1.5">
                  {status.items.map((i) => (
                    <li key={i.reference} className="flex items-center gap-2">
                      <div className="min-w-0 flex-1">
                        <div className="truncate" title={usedBy(i)}>{usedBy(i)}</div>
                        <div className="truncate text-xs text-muted-foreground">
                          {i.to ? t("vault.onlyFor", { to: i.to }) : t("vault.local")} ·{" "}
                          {formatDateTime(new Date(i.savedAt * 1000).toISOString())}
                        </div>
                      </div>
                      {!i.usedBy && (
                        <Button
                          size="sm"
                          variant="ghost"
                          disabled={busy}
                          title={t("common.delete")}
                          onClick={() => setQuestion({ kind: "remove", reference: i.reference })}
                        >
                          <Trash2 />
                        </Button>
                      )}
                    </li>
                  ))}
                </ul>
              )}
            </div>
          </>
        )}
      </div>

      <AlertDialog open={question !== null} onOpenChange={(open) => !open && setQuestion(null)}>
        {question && (
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>{t(`vault.ask.${question.kind}.title`)}</AlertDialogTitle>
              <AlertDialogDescription>{t(`vault.ask.${question.kind}.text`)}</AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
              <AlertDialogAction variant={question.kind === "file" ? "default" : "destructive"} onClick={() => void answer(question)}>
                {t(`vault.ask.${question.kind}.action`)}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        )}
      </AlertDialog>
    </SectionCard>
  );
}
