import { Dialog } from "radix-ui";
import { Markdown } from "@/components/Markdown";
import { Button } from "@/components/ui/button";
import { formatPercent, t } from "@/i18n";
import { formatBytes } from "@/lib/format";
import { useUi } from "@/stores/ui";
import { useUpdates } from "@/stores/updates";

export function UpdateDialog() {
  const { open, setOpen, found, installing, progress, error, install } = useUpdates();
  const version = useUi((s) => s.status?.version);
  if (!found) return null;
  return (
    <Dialog.Root open={open} onOpenChange={(o) => !installing && setOpen(o)}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/30" />
        <Dialog.Content className="fixed top-1/2 left-1/2 z-50 flex max-h-[70vh] w-[560px] max-w-[90vw] -translate-x-1/2 -translate-y-1/2 flex-col gap-3 rounded-xl bg-popover p-4 text-popover-foreground ring-1 ring-foreground/10 outline-none">
          <Dialog.Title className="font-medium">{t("updates.title", { version: found.version })}</Dialog.Title>
          <Dialog.Description className="text-xs text-muted-foreground">{t("updates.text", { version })}</Dialog.Description>
          {found.notes.trim() && (
            <div className="min-h-0 overflow-y-auto rounded-md border border-border px-3 py-2 text-xs">
              <Markdown text={found.notes} />
            </div>
          )}
          {error && <p className="text-xs text-destructive select-text">{error}</p>}
          <div className="flex items-center gap-2">
            <Button size="sm" disabled={installing} onClick={() => void install()}>
              {t("updates.install")}
            </Button>
            <Button size="sm" variant="ghost" disabled={installing} onClick={() => setOpen(false)}>
              {t("updates.later")}
            </Button>
            {installing && (
              <span className="text-xs text-muted-foreground" role="status">
                {t("updates.downloading")}
                {progress && ` ${progress.total ? formatPercent((progress.received / progress.total) * 100) : formatBytes(progress.received)}`}
              </span>
            )}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
