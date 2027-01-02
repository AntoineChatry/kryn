import { Check, Copy } from "lucide-react";
import { useState } from "react";
import { t } from "@/i18n";

/** Copies `text` as it is: Markdown stays Markdown. */
export function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className="flex shrink-0 items-center gap-1 hover:text-foreground"
      onClick={() => {
        void navigator.clipboard.writeText(text).then(() => {
          setCopied(true);
          setTimeout(() => setCopied(false), 1500);
        });
      }}
    >
      {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
      {copied ? t("markdown.copied") : t("markdown.copy")}
    </button>
  );
}
