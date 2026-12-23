import { ChevronDown, ChevronUp, X } from "lucide-react";
import { useEffect, useRef } from "react";
import { useStore } from "zustand";
import { t } from "@/i18n";
import { describeFound } from "./search";
import type { Terminal } from "./terminal";

const button = "rounded p-1 text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50";

/** Search in a terminal of the user, over its top right corner. */
export function SearchBar({ terminal }: { terminal: Terminal }) {
  const { search } = terminal;
  const { open, asked, text, found } = useStore(search.state);
  const field = useRef<HTMLInputElement>(null);
  const answered = useRef(asked);
  useEffect(() => {
    // A tab shown again with its search open leaves the keyboard to the terminal.
    if (asked === answered.current) return;
    answered.current = asked;
    field.current?.focus();
    field.current?.select();
  }, [asked]);
  if (!open) return null;

  return (
    <div
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
        e.preventDefault();
        terminal.closeSearch();
      }}
      className="absolute top-1 right-5 flex items-center gap-0.5 rounded-md border border-border bg-popover p-1 text-xs shadow-md"
    >
      <input
        ref={field}
        value={text}
        spellCheck={false}
        placeholder={t("terminals.search")}
        aria-label={t("terminals.search")}
        onChange={(e) => search.find(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.nativeEvent.isComposing) return;
          e.preventDefault();
          search.step(e.shiftKey ? "down" : "up");
        }}
        className="w-44 bg-transparent px-1 outline-none placeholder:text-muted-foreground"
      />
      <span className="min-w-16 px-1 text-right whitespace-nowrap text-muted-foreground tabular-nums">
        {text !== "" && describeFound(found)}
      </span>
      <button type="button" title={t("terminals.above")} disabled={text === ""} onClick={() => search.step("up")} className={button}>
        <ChevronUp className="size-3.5" />
      </button>
      <button type="button" title={t("terminals.below")} disabled={text === ""} onClick={() => search.step("down")} className={button}>
        <ChevronDown className="size-3.5" />
      </button>
      <button type="button" title={t("terminals.closeSearch")} onClick={() => terminal.closeSearch()} className={button}>
        <X className="size-3.5" />
      </button>
    </div>
  );
}
