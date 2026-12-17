import { useEffect } from "react";
import { t } from "@/i18n";
import type { View } from "@/stores/ui";

export type ShortcutAction = { type: "toggleSidebar" } | { type: "toggleTerminal" } | { type: "go"; view: View };

export interface Shortcut {
  /** Display label, e.g. "Ctrl+B". */
  keys: string;
  action: ShortcutAction;
  match(e: KeyboardEvent): boolean;
}

const ctrl = (key: string) => (e: KeyboardEvent) =>
  e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && e.key.toLowerCase() === key;

/** Digit of the main row, whatever the keyboard writes with it ("&" for 1 on a French one), or of the keypad. */
const ctrlDigit = (digit: string) => (e: KeyboardEvent) =>
  e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && (e.code === `Digit${digit}` || e.key === digit);

/** The key left of "1", whatever the keyboard writes with it ("²" on a French one). */
export const TOGGLE_TERMINAL: Shortcut = {
  keys: "Ctrl+` (Ctrl+²)",
  action: { type: "toggleTerminal" },
  match: (e) => e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey && e.code === "Backquote",
};

/** Single source of truth: used by the handler and listed in Settings. */
export const SHORTCUTS: Shortcut[] = [
  TOGGLE_TERMINAL,
  {
    keys: "Ctrl+B",
    action: { type: "toggleSidebar" },
    match: ctrl("b"),
  },
  {
    keys: "Ctrl+1",
    action: { type: "go", view: "dashboard" },
    match: ctrlDigit("1"),
  },
  {
    keys: "Ctrl+2",
    action: { type: "go", view: "projects" },
    match: ctrlDigit("2"),
  },
  {
    keys: "Ctrl+3",
    action: { type: "go", view: "sessions" },
    match: ctrlDigit("3"),
  },
  {
    keys: "Ctrl+4",
    action: { type: "go", view: "git" },
    match: ctrlDigit("4"),
  },
  {
    keys: "Ctrl+5",
    action: { type: "go", view: "agents" },
    match: ctrlDigit("5"),
  },
  {
    keys: "Ctrl+6",
    action: { type: "go", view: "providers" },
    match: ctrlDigit("6"),
  },
  {
    keys: "Ctrl+7",
    action: { type: "go", view: "plans" },
    match: ctrlDigit("7"),
  },
  {
    keys: "Ctrl+8",
    action: { type: "go", view: "mcp" },
    match: ctrlDigit("8"),
  },
  {
    keys: "Ctrl+9",
    action: { type: "go", view: "monitoring" },
    match: ctrlDigit("9"),
  },
  {
    keys: "Ctrl+0",
    action: { type: "go", view: "logs" },
    match: ctrlDigit("0"),
  },
  {
    keys: "Ctrl+,",
    action: { type: "go", view: "settings" },
    match: ctrl(","),
  },
];

export const describeShortcut = (a: ShortcutAction) =>
  a.type === "go" ? t(`nav.${a.view}`) : a.type === "toggleTerminal" ? t("terminals.toggle") : t("sidebar.toggle");

export function useShortcuts(run: (a: ShortcutAction) => void) {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const s = SHORTCUTS.find((sc) => sc.match(e));
      if (!s) return;
      // In a terminal the other keys are for the shell (Ctrl+B, Ctrl+1…).
      const typing = e.target instanceof Element && e.target.closest(".xterm") !== null;
      if (typing && s !== TOGGLE_TERMINAL) return;
      e.preventDefault();
      run(s.action);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [run]);
}
