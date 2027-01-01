import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { t } from "@/i18n";
import { translateMessage } from "@/i18n/messages";
import { ipc, type SkillInfo, type Templates } from "@/lib/ipc";
import { afterName, allCommands, ARGUMENTS, expand, matching, typedName, type SlashCommand } from "@/lib/slash";
import { cn } from "@/lib/utils";

/** An action, also without a project. */
const compact = (): SlashCommand => ({ name: "compact", description: t("slash.compact"), text: null, from: "kryn" });

/** Those of Kryn, in the language of the interface. `check` and `compact` are actions. */
function builtIn(agy: boolean): SlashCommand[] {
  const text = (name: "explain" | "review" | "tests") => ({ name, description: t(`slash.${name}`), text: t(`slash.${name}Text`), from: "kryn" as const });
  return [
    { name: "check", description: t("slash.check"), text: null, from: "kryn" },
    // Antigravity holds its own history.
    ...(agy ? [] : [compact()]),
    text("explain"),
    text("review"),
    text("tests"),
  ];
}

/**
 * The commands proposed while `/name` is written at the start of the box. `run`: what an
 * action does. The templates of the project and the skills are read again each time the list
 * opens. `withSkills`: whether the agent can use them. Without a project, only `/compact` and
 * the skills of the user: the others are about its files.
 */
export function useSlashCommands(
  box: RefObject<HTMLTextAreaElement | null>,
  text: string,
  setText: (text: string) => void,
  project: number | null,
  withSkills: boolean,
  agy: boolean,
  run: (command: SlashCommand) => void,
) {
  const [caret, setCaret] = useState<number | null>(null);
  const [index, setIndex] = useState(0);
  const [templates, setTemplates] = useState<Templates>({ templates: [], skipped: [] });
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const id = useId();
  const chosen = useRef<HTMLLIElement>(null);
  const name = caret === null ? null : typedName(text, caret);
  const open = name !== null;
  const commands = useMemo(() => {
    const text = (s: SkillInfo) => t("slash.useSkill", { name: s.name });
    const named = skills.map((s) => ({ name: s.name, description: s.description, text: text(s), from: "skill" as const }));
    return project === null ? allCommands([compact()], [], named) : allCommands(builtIn(agy), templates.templates, named);
  }, [project, templates, skills, agy]);
  const found = open ? matching(name, commands) : [];
  const current = Math.min(index, Math.max(found.length - 1, 0));

  useEffect(() => {
    if (!open) return;
    let live = true;
    if (project !== null) {
      ipc.promptsList(project).then(
        (t) => live && setTemplates(t),
        () => {},
      );
    }
    if (withSkills) {
      ipc.skillsList(project).then(
        (s) => live && setSkills([...s.own, ...s.project].filter((k) => k.on && !k.replaced)),
        () => {},
      );
    }
    return () => void (live = false);
  }, [open, project, withSkills]);
  useEffect(() => {
    chosen.current?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const close = () => setCaret(null);
  /** `complete`: an action is only written. */
  const choose = (c: SlashCommand, complete = false) => {
    const el = box.current;
    close();
    // Written after the name: not lost, nor run without being seen.
    const after = afterName(text, caret ?? text.length, c.name);
    if (c.text === null && !after && !complete) {
      setText("");
      run(c);
      return;
    }
    const { text: filled, caret: at } = c.text === null ? expand(`/${c.name} ${ARGUMENTS}`, after) : expand(c.text, after);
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
      else if ((e.key === "Enter" && !e.shiftKey) || (e.key === "Tab" && !e.shiftKey)) choose(found[current], e.key === "Tab");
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
        <ul id={id} role="listbox" aria-label={t("slash.title")} className="max-h-[clamp(3.5rem,65cqh-10.5rem,15rem)] overflow-auto">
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
              <span className="ml-auto shrink-0 text-[0.625rem] text-muted-foreground">
                {c.text === null ? t("slash.action") : c.from === "project" ? t("slash.project") : c.from === "skill" ? t("slash.skill") : "Kryn"}
              </span>
            </li>
          ))}
        </ul>
        {project !== null && <p className="border-t border-border px-2 pt-1 pb-0.5 text-[0.625rem] text-muted-foreground">{t("slash.hint")}</p>}
        {templates.skipped.map((s) => (
          <p key={s} className="px-2 pb-0.5 text-[0.625rem] text-warn">
            {t("slash.skipped", { reason: translateMessage(s) })}
          </p>
        ))}
      </div>
    ),
  };
}
