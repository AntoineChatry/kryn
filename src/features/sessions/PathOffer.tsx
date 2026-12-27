import { Paperclip, X } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import { visibleText } from "@/lib/tool-calls";

/** Under a path that was pasted: attaches the file. Nothing is read before. */
export function PathOffer({ paths, onAttach, onClose }: { paths: string[]; onAttach: () => Promise<void>; onClose: () => void }) {
  // A server that is off takes a while to say so.
  const [busy, setBusy] = useState(false);
  const name = visibleText(paths[0].slice(paths[0].lastIndexOf("\\") + 1));
  // The click makes Windows introduce itself to them.
  const servers = [...new Set(paths.map((p) => /^\\\\[^\\]+/.exec(p)?.[0]).filter((s) => s !== undefined))];
  return (
    <div className="flex items-center gap-2 px-3 pt-2 text-xs text-muted-foreground" title={paths.map(visibleText).join("\n")}>
      <span className="min-w-0 truncate">{paths.length === 1 ? t("chat.pastedFile", { name }) : t("chat.pastedFiles", { n: paths.length })}</span>
      {servers.length > 0 && <span className="shrink-0 font-mono text-[0.6875rem]">{servers.map(visibleText).join(", ")}</span>}
      <Button
        type="button"
        size="sm"
        variant="secondary"
        disabled={busy}
        onClick={() => {
          setBusy(true);
          void onAttach().finally(() => setBusy(false));
        }}
      >
        <Paperclip /> {t("chat.attach")}
      </Button>
      <Button type="button" size="icon-sm" variant="ghost" title={t("common.close")} aria-label={t("common.close")} onClick={onClose}>
        <X />
      </Button>
    </div>
  );
}
