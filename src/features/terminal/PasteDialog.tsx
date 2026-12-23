import { useStore } from "zustand";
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
import { t } from "@/i18n";
import { visibleLines } from "@/lib/tool-calls";
import type { Terminal } from "./terminal";

const MAX_SHOWN = 20_000;

/** Question before several lines are pasted in a terminal, which may run them at once. */
export function PasteDialog({ terminal }: { terminal: Terminal }) {
  const text = useStore(terminal.pasting);
  if (text === null) return null;
  const all = text.replace(/\r\n?/g, "\n").replace(/\n+$/, "");
  return (
    <AlertDialog open onOpenChange={(open) => !open && terminal.answerPaste(false)}>
      <AlertDialogContent className="data-[size=default]:sm:max-w-lg" onCloseAutoFocus={(e) => (e.preventDefault(), terminal.focus())}>
        <AlertDialogHeader>
          <AlertDialogTitle>{t("terminals.pasteTitle", { lines: all.split("\n").length })}</AlertDialogTitle>
          <AlertDialogDescription>{t("terminals.pasteText")}</AlertDialogDescription>
        </AlertDialogHeader>
        <pre className="max-h-60 min-w-0 overflow-auto rounded-md border border-border bg-background p-2 font-mono text-xs select-text">{visibleLines(all.slice(0, MAX_SHOWN))}</pre>
        {all.length > MAX_SHOWN && <p className="text-xs text-warn">{t("terminals.pasteCut")}</p>}
        <AlertDialogFooter>
          <AlertDialogCancel>{t("common.cancel")}</AlertDialogCancel>
          <AlertDialogAction onClick={() => terminal.answerPaste(true)}>{t("terminals.paste")}</AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
