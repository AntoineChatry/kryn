import { LockKeyhole, X } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { t } from "@/i18n";
import { errorMessage, ipc, type AttachmentMeta } from "@/lib/ipc";
import { visibleText } from "@/lib/tool-calls";

/** For a document that needs a password: opens it and attaches its text. The password is kept nowhere. */
export function PasswordOffer({ path, focus, onOpened, onClose }: { path: string; focus: boolean; onOpened: (file: AttachmentMeta) => void; onClose: () => void }) {
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const name = visibleText(path.slice(path.lastIndexOf("\\") + 1));
  const open = async () => {
    setBusy(true);
    try {
      onOpened(await ipc.attachmentsUnlock(path, password));
    } catch (e) {
      setError(errorMessage(e));
      setBusy(false);
    }
  };
  return (
    <form
      className="flex flex-wrap items-center gap-2 px-3 pt-2 text-xs text-muted-foreground"
      title={visibleText(path)}
      onSubmit={(e) => {
        e.preventDefault();
        if (password && !busy) void open();
      }}
    >
      <LockKeyhole className="size-3.5 shrink-0" />
      <span className="min-w-0 truncate">{t("chat.locked", { name })}</span>
      <Input
        type="password"
        autoComplete="off"
        // Not in the middle of a sentence: its end would go there.
        autoFocus={focus}
        value={password}
        aria-label={t("chat.password")}
        placeholder={t("chat.password")}
        onChange={(e) => setPassword(e.target.value)}
        className="h-7 w-40 select-text"
      />
      <Button type="submit" size="sm" variant="secondary" disabled={busy || !password}>
        {t(busy ? "chat.reading" : "chat.unlock")}
      </Button>
      <Button type="button" size="icon-sm" variant="ghost" title={t("common.close")} aria-label={t("common.close")} disabled={busy} onClick={onClose}>
        <X />
      </Button>
      {error && <p className="w-full text-destructive">{error}</p>}
    </form>
  );
}
