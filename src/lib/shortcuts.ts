import { useEffect } from "react";
import { t } from "@/i18n";
import type { View } from "@/stores/ui";

export type ShortcutAction = { type: "toggleSidebar" } | { type: "go"; view: View };

export interface Shortcut {
  /** Display label, e.g. "Ctrl+B". */
  keys: string;
  action: ShortcutAction;
  match(e: KeyboardEvent): boolean;
}

const ctrl = (key: string) => (e: KeyboardEvent) =>
  e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && e.key.toLowerCase() === key;

/** Single source of truth: used by the handler and listed in Settings. */
export const SHORTCUTS: Shortcut[] = [
  {
    keys: "Ctrl+B",
    action: { type: "toggleSidebar" },
    match: ctrl("b"),
  },
  {
    keys: "Ctrl+1",
    action: { type: "go", view: "dashboard" },
    match: ctrl("1"),
  },
  {
    keys: "Ctrl+2",
    action: { type: "go", view: "projects" },
    match: ctrl("2"),
  },
  {
    keys: "Ctrl+3",
    action: { type: "go", view: "sessions" },
    match: ctrl("3"),
  },
  {
    keys: "Ctrl+4",
    action: { type: "go", view: "providers" },
    match: ctrl("4"),
  },
  {
    keys: "Ctrl+,",
    action: { type: "go", view: "settings" },
    match: ctrl(","),
  },
];

export const describeShortcut = (a: ShortcutAction) => (a.type === "go" ? t(`nav.${a.view}`) : t("sidebar.toggle"));

export function useShortcuts(run: (a: ShortcutAction) => void) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = SHORTCUTS.find((sc) => sc.match(e));
      if (!s) return;
      e.preventDefault();
      run(s.action);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [run]);
}
