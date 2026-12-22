import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { ipc, type Templates } from "@/lib/ipc";
import { allCommands, expand, matching, typedName, type SlashCommand } from "@/lib/slash";
import { cn } from "@/lib/utils";

/** Those of Kryn, in the language of the interface. `check` is an action. */
function builtIn(): SlashCommand[] {
  const text = (name: "explain" | "review" | "tests") => ({ name, description: t(`slash.${name}`), text: t(`slash.${name}Text`), fromProject: false });
  return [
    { name: "check", description: t("slash.check"), text: null, fromProject: false },
    text("explain"),
    text("review"),
    text("tests"),
  ];
}

/**
 * The commands proposed while `/name` is written at the start of the box. `run`: what an
 * action does. The templates of the project are read again each time the list opens.
 */
export function useSlashCommands(
  box: RefObject<HTMLTextAreaElement | null>,
  text: string,
  setText: (text: string) => void,
  project: number,
  run: (command: SlashCommand) => void,
) {
  const [caret, setCaret] = useState<number | null>(null);
  const [index, setIndex] = useState(0);
  const [templates, setTemplates] = useState<Templates>({ templates: [], skipped: [] });
  const id = useId();
  const chosen = useRef<HTMLLIElement>(null);
  const name = caret === null ? null : typedName(text, caret);
  const open = name !== null;
  const commands = useMemo(() => allCommands(builtIn(), templates.templates), [templates]);
  const found = open ? matching(name, commands) : [];
  const current = Math.min(index, Math.max(found.length - 1, 0));

  useEffect(() => {
    if (!open) return;
    let live = true;
    ipc.promptsList(project).then(
      (t) => live && setTemplates(t),
      () => {},
    );
    return () => void (live = false);
  }, [open, project]);
  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const close = () => setCaret(null);
  const choose = (c: SlashCommand) => {
    const el = box.current;
    close();
    if (c.text === null) {
      setText("");
      run(c);
      return;
    }
    const { text: filled, caret: at } = expand(c.text, "");
    setText(filled);
    el?.focus();
    requestAnimationFrame(() => el?.setSelectionRange(at, at));
  };

  return {
    /** Those that `/name arguments` may name when sent. */
    commands,
    close,
    moved: (el: HTMLTextAreaElement) => {
      setCaret(el.selectionStart);
      setIndex(0);
    },
    /** Whether the key was for the list. */
    key(e: KeyboardEvent<HTMLTextAreaElement>): boolean {
      if (found.length === 0 || e.nativeEvent.isComposing) return false;
      const n = found.length;
      if (e.key === "ArrowDown") setIndex((current + 1) % n);
      else if (e.key === "ArrowUp") setIndex((current + n - 1) % n);
      else if ((e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.shiftKey)) choose(found[current]);
      else if (e.key === "Escape") close();
      else return false;
      e.preventDefault();
      e.stopPropagation();
      return true;
    },
    aria:
      found.length > 0
        ? { "aria-controls": id, "aria-activedescendant": `${id}-${found[current].name}` }
        : {},
    list: found.length > 0 && (
      <div className="absolute bottom-full left-0 z-20 mb-1 w-96 max-w-full rounded-md border border-border bg-popover p-1 text-xs shadow-md">
        <ul id={id} role="listbox" aria-label={t("slash.title")} className="max-h-60 overflow-auto">
          {found.map((c, i) => (
            <li
              key={c.name}
              id={`${id}-${c.name}`}
              ref={i === current ? chosen : undefined}
              role="option"
              aria-selected={i === current}
              // The box keeps the focus.
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => choose(c)}
              className={cn("flex cursor-default items-baseline gap-2 rounded px-2 py-1 hover:bg-accent", i === current && "bg-accent")}
            >
              <span className="shrink-0 font-mono font-medium">/{c.name}</span>
              <span className="min-w-0 truncate text-muted-foreground">{c.description}</span>
              <span className="ml-auto shrink-0 text-[10px] text-muted-foreground">
                {c.text === null ? t("slash.action") : c.fromProject ? t("slash.project") : "Kryn"}
              </span>
            </li>
          ))}
        </ul>
        <p className="border-t border-border px-2 pt-1 pb-0.5 text-[10px] text-muted-foreground">{t("slash.hint")}</p>
        {templates.skipped.map((s) => (
          <p key={s} className="px-2 pb-0.5 text-[10px] text-warn">
            {t("slash.skipped", { reason: translateMessage(s) })}
          </p>
        ))}
      </div>
    ),
  };
}
